//! Ephemeral, project-scoped display output. Never changes Git's captured bytes.
use std::{
    cell::RefCell,
    fs::File,
    io,
    marker::PhantomData,
    process::{Command, ExitStatus},
    rc::Rc,
    sync::OnceLock,
};
use tokio::sync::broadcast;

const LINE_BYTES: usize = 4096;
const COMMAND_LINES: usize = 512;
const COMMAND_BYTES: usize = 128 * 1024;

fn channel() -> &'static broadcast::Sender<(String, String)> {
    static CHANNEL: OnceLock<broadcast::Sender<(String, String)>> = OnceLock::new();
    CHANNEL.get_or_init(|| broadcast::channel(1024).0)
}

pub fn subscribe() -> broadcast::Receiver<(String, String)> {
    channel().subscribe()
}

/// Each event contains exactly one safe display line; slow readers never block Git.
pub fn emit(project: &str, line: &str) {
    if project.is_empty() || project.len() > 256 {
        return;
    }
    if line.len() > LINE_BYTES {
        let _ = channel().send((project.into(), "[Ausgabezeile zu lang]".into()));
        return;
    }
    for line in line.split(['\n', '\r']).filter(|line| !line.is_empty()) {
        let line = if line.chars().any(|c| c.is_control() && c != '\t') {
            "[Binäre oder Steuerzeichen-Ausgabe ausgelassen]".into()
        } else {
            redact(line)
        };
        let _ = channel().send((project.into(), line));
    }
}

/// Shared conservative diagnostic policy, also used by Runner diagnostics.
pub fn redact(text: &str) -> String {
    factory_core::redact_git_output(text)
}

fn display_command(command: &Command) -> String {
    let directory = command
        .get_current_dir()
        .map(|path| path.to_path_buf())
        .or_else(|| std::env::current_dir().ok());
    let directory = directory
        .map(|path| redact(&path.to_string_lossy()))
        .unwrap_or_else(|| "[Arbeitsverzeichnis nicht verfügbar]".into());
    let mut display = format!("Start: [{directory:?}] git");
    if display.len() > LINE_BYTES / 2 {
        display = "Start: [Arbeitsverzeichnis zu lang] git".into();
    }
    let mut mask_next = false;
    for arg in command.get_args() {
        let text = arg.to_string_lossy();
        let filtered = if text.len() > LINE_BYTES / 2 {
            "[Argument zu lang]".into()
        } else {
            redact(&text)
        };
        let value = if mask_next
            || filtered != text
            || text.starts_with("--message=")
            || text.starts_with("--author=")
        {
            "[REDACTED]".into()
        } else {
            filtered
        };
        mask_next = matches!(
            text.as_ref(),
            "-m" | "--message" | "--password" | "--token" | "--secret" | "--author"
        );
        // Debug quoting keeps argument boundaries and escapes control characters.
        let quoted = format!("{value:?}");
        if display.len() + quoted.len() > LINE_BYTES - 64 {
            display.push_str(" [weitere Argumente ausgelassen]");
            break;
        }
        display.push(' ');
        display.push_str(&quoted);
    }
    display
}

thread_local! {
    static PROJECT: RefCell<Option<String>> = const { RefCell::new(None) };
}
tokio::task_local! {
    static ASYNC_PROJECT: String;
}

/// Synchronous scope must be created on the blocking worker, never across await.
pub struct ProjectScope(Option<String>, PhantomData<Rc<()>>);

impl ProjectScope {
    pub fn new(project: impl ToString) -> Self {
        Self(PROJECT.replace(Some(project.to_string())), PhantomData)
    }
}

impl Drop for ProjectScope {
    fn drop(&mut self) {
        PROJECT.set(self.0.take());
    }
}

pub async fn scope<T>(project: impl ToString, work: impl std::future::Future<Output = T>) -> T {
    ASYNC_PROJECT.scope(project.to_string(), work).await
}

pub fn current_project() -> Option<String> {
    PROJECT
        .with_borrow(Clone::clone)
        .or_else(|| ASYNC_PROJECT.try_with(Clone::clone).ok())
}

#[derive(Default)]
struct Stream {
    offset: u64,
    pending: Vec<u8>,
    discard: bool,
    disabled: bool,
}

/// File-backed incremental observation avoids pipe deadlocks and preserves all
/// output for the caller. Positional reads never move Git's shared file offset.
pub struct CommandLog {
    project: String,
    started: std::time::Instant,
    stdout: Stream,
    stderr: Stream,
    lines: usize,
    bytes: usize,
    limited: bool,
    finished: bool,
}

impl CommandLog {
    pub fn new(project: &str, command: &Command) -> Self {
        emit(project, &display_command(command));
        let binary = command.get_args().any(|arg| {
            matches!(
                arg.to_str(),
                Some(
                    "-z" | "--binary"
                        | "cat-file"
                        | "show"
                        | "diff"
                        | "archive"
                        | "bundle"
                        | "pack-objects"
                        | "upload-pack"
                        | "receive-pack"
                )
            )
        });
        Self {
            project: project.into(),
            started: std::time::Instant::now(),
            stdout: Stream {
                disabled: binary,
                ..Stream::default()
            },
            stderr: Stream::default(),
            lines: 0,
            bytes: 0,
            limited: false,
            finished: false,
        }
    }

    pub fn poll(&mut self, stdout: &File, stderr: &File) {
        for (file, stream) in [(stdout, &mut self.stdout), (stderr, &mut self.stderr)] {
            if stream.disabled || self.limited {
                continue;
            }
            let mut buffer = [0; 8192];
            // Bound observation work per wait tick, even for an unbounded producer.
            for _ in 0..4 {
                let count = match read_at(file, &mut buffer, stream.offset) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => count,
                };
                stream.offset += count as u64;
                for &byte in &buffer[..count] {
                    if byte == 0 {
                        stream.pending.clear();
                        stream.disabled = true;
                        emit(&self.project, "[Binäre Ausgabe ausgelassen]");
                        break;
                    }
                    if matches!(byte, b'\n' | b'\r') {
                        if !stream.pending.is_empty() || stream.discard {
                            let text = if stream.discard {
                                "[Ausgabezeile zu lang]"
                            } else {
                                std::str::from_utf8(&stream.pending)
                                    .unwrap_or("[Binäre Ausgabe ausgelassen]")
                            };
                            emit(&self.project, text);
                            self.lines += 1;
                            stream.pending.clear();
                            stream.discard = false;
                        }
                    } else if stream.pending.len() < LINE_BYTES && !stream.discard {
                        stream.pending.push(byte);
                    } else {
                        stream.pending.clear();
                        stream.discard = true;
                    }
                    self.bytes += 1;
                    if self.lines >= COMMAND_LINES || self.bytes >= COMMAND_BYTES {
                        self.limited = true;
                        emit(&self.project, "[Weitere Ausgabe begrenzt]");
                        break;
                    }
                }
                if stream.disabled || self.limited {
                    break;
                }
            }
        }
    }

    pub fn finish(&mut self, result: &io::Result<ExitStatus>, stdout: &File, stderr: &File) {
        // A fast child can exit between ticks. Drain to the display budget,
        // rather than losing its last buffered output.
        while !self.limited {
            let before = self.bytes;
            self.poll(stdout, stderr);
            if self.bytes == before {
                break;
            }
        }
        for stream in [&mut self.stdout, &mut self.stderr] {
            if !self.limited && !stream.disabled && (!stream.pending.is_empty() || stream.discard) {
                emit(
                    &self.project,
                    if stream.discard {
                        "[Ausgabezeile zu lang]"
                    } else {
                        std::str::from_utf8(&stream.pending)
                            .unwrap_or("[Binäre Ausgabe ausgelassen]")
                    },
                );
            }
        }
        // Exit 1 can be an ordinary result (e.g. merge-base --is-ancestor).
        // Only the Git caller knows whether this is a synchronization failure.
        let line = match result {
            Ok(status) => match status.code() {
                Some(code) => format!("Exit {code}"),
                None => status.to_string(),
            },
            Err(error) => format!("Fehler: Git-Prozess ({:?})", error.kind()),
        };
        emit(
            &self.project,
            &format!("{line} · {} ms", self.started.elapsed().as_millis()),
        );
        self.finished = true;
    }
}

impl Drop for CommandLog {
    fn drop(&mut self) {
        if !self.finished {
            emit(&self.project, "Fehler: git Prozess abgebrochen");
        }
    }
}

fn read_at(file: &File, buffer: &mut [u8], offset: u64) -> io::Result<usize> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        file.read_at(buffer, offset)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        file.seek_read(buffer, offset)
    }
}

#[cfg(test)]
#[path = "../tests/unit/sync_cli.rs"]
mod tests;
