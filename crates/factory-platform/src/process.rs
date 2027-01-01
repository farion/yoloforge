//! Shared bounded child execution, using the Runner's file-backed output pattern.
use std::{
    fs::File,
    io::{self, Read, Seek},
    process::{Child, Command, ExitStatus, Output, Stdio},
    time::{Duration, Instant},
};

/// Bind child output before launch. Windows seek_read changes the handle's
/// position, so its reader must not share a file pointer with the child.
pub fn capture(command: &mut Command) -> io::Result<(File, File)> {
    fn stream() -> io::Result<(File, File)> {
        #[cfg(windows)]
        {
            let file = tempfile::NamedTempFile::new()?;
            let reader = file.reopen()?;
            Ok((file.into_file(), reader))
        }
        #[cfg(unix)]
        {
            let file = tempfile::tempfile()?;
            Ok((file.try_clone()?, file))
        }
    }
    let (writer_out, out) = stream()?;
    let (writer_err, err) = stream()?;
    command.stdout(writer_out).stderr(writer_err);
    Ok((out, err))
}

pub fn kill_tree(child: &mut Child) {
    #[cfg(unix)]
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    #[cfg(windows)]
    let _ = crate::background_command("taskkill")
        .args(["/PID", &child.id().to_string(), "/T", "/F"])
        .status();
    let _ = child.kill();
    let _ = child.wait();
}

pub fn isolate(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = command;
}

/// Linux ties PDEATHSIG to the spawning *thread*. Only a synchronous waiter
/// may use it: an async runtime worker can retire while its child is still busy.
pub fn parent_lifetime(command: &mut Command) {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        use std::os::unix::process::CommandExt;
        unsafe {
            let parent = libc::getpid();
            command.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::getppid() != parent {
                    libc::raise(libc::SIGKILL);
                }
                Ok(())
            });
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let _ = command;
}

/// Keep the spawning thread alive until Git exits, while cancellation owns a
/// process-group guard. Cancellation before spawn also kills/reaps the child.
pub async fn status(command: Command, timeout: Duration) -> io::Result<ExitStatus> {
    status_inner(command, timeout, None).await
}

/// Observe already file-backed output without changing the caller's capture.
pub async fn status_observed(
    command: Command,
    timeout: Duration,
    project: &str,
    stdout: std::fs::File,
    stderr: std::fs::File,
) -> io::Result<ExitStatus> {
    status_inner(command, timeout, Some((project.into(), stdout, stderr))).await
}

async fn status_inner(
    mut command: Command,
    timeout: Duration,
    observation: Option<(String, std::fs::File, std::fs::File)>,
) -> io::Result<ExitStatus> {
    let (send, receive) = tokio::sync::oneshot::channel();
    let job = tokio::task::spawn_blocking(move || {
        let mut log = observation
            .as_ref()
            .map(|(project, _, _)| crate::sync_cli::CommandLog::new(project, &command));
        isolate(&mut command);
        parent_lifetime(&mut command);
        let result = (|| {
            let mut child = command.spawn()?;
            if send.send(Group::new(Some(child.id()))).is_err() {
                kill_tree(&mut child);
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Git operation cancelled",
                ));
            }
            wait_poll(&mut child, timeout, || {
                if let (Some(log), Some((_, stdout, stderr))) = (&mut log, &observation) {
                    log.poll(stdout, stderr);
                }
            })
        })();
        if let (Some(log), Some((_, stdout, stderr))) = (&mut log, &observation) {
            log.finish(&result, stdout, stderr);
        }
        result
    });
    let mut group = receive.await.ok();
    let result = job.await.map_err(io::Error::other)?;
    if result.as_ref().is_ok_and(ExitStatus::success) {
        if let Some(group) = group.as_mut() {
            group.finished();
        }
    }
    result
}

/// Retain this guard for async children too: kill_on_drop alone only stops Git,
/// not its HTTPS/pack/filter helpers.
pub struct Group(Option<u32>);

impl Group {
    pub fn new(pid: Option<u32>) -> Self {
        Self(pid)
    }
    pub fn finished(&mut self) {
        self.0 = None;
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        if let Some(pid) = self.0 {
            #[cfg(unix)]
            unsafe {
                libc::kill(-(pid as i32), libc::SIGKILL);
            }
            #[cfg(windows)]
            let _ = crate::background_command("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .status();
        }
    }
}

pub fn wait(child: &mut Child, timeout: Duration) -> io::Result<ExitStatus> {
    wait_poll(child, timeout, || {})
}

fn wait_poll(
    child: &mut Child,
    timeout: Duration,
    mut poll: impl FnMut(),
) -> io::Result<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        poll();
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                kill_tree(child);
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Git command deadline reached; automatic retry follows",
                ));
            }
            Err(error) => {
                kill_tree(child);
                return Err(error);
            }
        }
    }
}

pub fn output(command: &mut Command, timeout: Duration) -> io::Result<Output> {
    output_observed(
        command,
        timeout,
        crate::sync_cli::current_project().as_deref(),
    )
}

pub fn output_observed(
    command: &mut Command,
    timeout: Duration,
    project: Option<&str>,
) -> io::Result<Output> {
    let (mut stdout, mut stderr) = capture(command)?;
    let mut log = project.map(|project| crate::sync_cli::CommandLog::new(project, command));
    isolate(command);
    parent_lifetime(command);
    let result = (|| {
        let mut child = command.stdin(Stdio::null()).spawn()?;
        wait_poll(&mut child, timeout, || {
            if let Some(log) = &mut log {
                log.poll(&stdout, &stderr);
            }
        })
    })();
    if let Some(log) = &mut log {
        log.finish(&result, &stdout, &stderr);
    }
    let status = result?;
    stdout.rewind()?;
    stderr.rewind()?;
    let mut output = Output {
        status,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    stdout.read_to_end(&mut output.stdout)?;
    stderr.read_to_end(&mut output.stderr)?;
    Ok(output)
}

#[cfg(test)]
#[path = "../tests/unit/process.rs"]
mod tests;
