//! Shared bounded child execution, using the Runner's file-backed output pattern.
use std::{
    io::{self, Read, Seek},
    process::{Child, Command, ExitStatus, Output, Stdio},
    time::{Duration, Instant},
};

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
pub async fn status(mut command: Command, timeout: Duration) -> io::Result<ExitStatus> {
    let (send, receive) = tokio::sync::oneshot::channel();
    let job = tokio::task::spawn_blocking(move || {
        isolate(&mut command);
        parent_lifetime(&mut command);
        let mut child = command.spawn()?;
        if send.send(Group::new(Some(child.id()))).is_err() {
            kill_tree(&mut child);
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Git operation cancelled",
            ));
        }
        wait(&mut child, timeout)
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
    let deadline = Instant::now() + timeout;
    loop {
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
    let mut stdout = tempfile::tempfile()?;
    let mut stderr = tempfile::tempfile()?;
    isolate(command);
    parent_lifetime(command);
    let mut child = command
        .stdin(Stdio::null())
        .stdout(stdout.try_clone()?)
        .stderr(stderr.try_clone()?)
        .spawn()?;
    let status = wait(&mut child, timeout)?;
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
