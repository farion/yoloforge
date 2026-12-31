use super::*;

#[test]
fn file_output_does_not_deadlock_and_preserves_exit_status() {
    let directory = tempfile::tempdir().unwrap();
    let mut command = crate::background_command("git");
    let result = output(
        command.current_dir(directory.path()).args(["--version"]),
        Duration::from_secs(5),
    )
    .unwrap();
    assert!(result.status.success());
    assert!(result.stdout.starts_with(b"git version "));
}

#[cfg(unix)]
#[test]
fn blocked_process_and_helper_are_terminated_at_the_deadline() {
    let mut command = Command::new("sh");
    command.args(["-c", "sleep 60 & wait"]);
    let started = Instant::now();
    let error = output(&mut command, Duration::from_millis(30)).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[cfg(unix)]
#[tokio::test]
async fn cancelling_async_git_terminates_and_reaps_its_synchronous_waiter() {
    let directory = tempfile::tempdir().unwrap();
    let pidfile = directory.path().join("pid");
    let mut command = Command::new("sh");
    command
        .args(["-c", "echo $$ > \"$1\"; sleep 60 & wait", "sh"])
        .arg(&pidfile)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let job = tokio::spawn(status(command, Duration::from_secs(60)));
    let pid = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&pidfile) {
                if let Ok(pid) = text.trim().parse::<i32>() {
                    break pid;
                }
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    job.abort();
    let _ = job.await;
    tokio::time::timeout(Duration::from_secs(2), async {
        while unsafe { libc::kill(pid, 0) } == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}
