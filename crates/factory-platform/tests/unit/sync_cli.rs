use super::*;
use std::io::Write;

fn lines(receiver: &mut broadcast::Receiver<(String, String)>, project: &str) -> Vec<String> {
    let mut result = Vec::new();
    loop {
        match receiver.try_recv() {
            Ok((id, line)) if id == project => result.push(line),
            Ok(_) | Err(broadcast::error::TryRecvError::Lagged(_)) => {}
            Err(_) => return result,
        }
    }
}

#[test]
fn display_lines_redact_and_reject_controls_and_oversized_input() {
    let mut receiver = subscribe();
    let project = "display-safety";
    for text in [
        "Authorization: Bearer abc",
        "https://user:pass@example.org/repo",
        "git@example.org:repo",
        "token=abc",
        "-----BEGIN PRIVATE KEY-----",
    ] {
        emit(project, text);
        assert_eq!(lines(&mut receiver, project), vec![redact(text)]);
        assert!(redact(text).contains("REDACTED"));
    }
    emit(project, "safe\rnext\nthird");
    assert_eq!(lines(&mut receiver, project), ["safe", "next", "third"]);
    emit(project, "\x1b[31mred");
    assert_eq!(
        lines(&mut receiver, project),
        ["[Binäre oder Steuerzeichen-Ausgabe ausgelassen]"]
    );
    emit(project, &"x".repeat(LINE_BYTES + 1));
    assert_eq!(lines(&mut receiver, project), ["[Ausgabezeile zu lang]"]);
    // Punctuation must retain its length for downstream retention limits.
    for size in [4096, 4097] {
        let punctuation = "!".repeat(size);
        assert_eq!(redact(&punctuation), punctuation);
    }
}

#[test]
fn streams_handle_progress_partial_utf8_binary_and_preserve_writer_offsets() {
    let mut receiver = subscribe();
    let project = "stream-safety";
    let (mut stdout, observer) = {
        let file = tempfile::NamedTempFile::new().unwrap();
        let observer = file.reopen().unwrap();
        (file.into_file(), observer)
    };
    let stderr = tempfile::tempfile().unwrap();
    let mut log = CommandLog::new(project, Command::new("git").arg("fetch"));
    stdout.write_all(b"first\rsecond\nGr\xc3").unwrap();
    log.poll(&observer, &stderr);
    let events = lines(&mut receiver, project);
    assert!(events[0].starts_with("Start: ["));
    assert!(events[0].ends_with("git \"fetch\""));
    assert_eq!(&events[1..], ["first", "second"]);
    stdout.write_all(b"\xbc\xc3\x9fe\n").unwrap();
    log.poll(&observer, &stderr);
    assert_eq!(lines(&mut receiver, project), ["Grüße"]);
    stdout.write_all(b"\0private binary\n").unwrap();
    log.poll(&observer, &stderr);
    assert_eq!(
        lines(&mut receiver, project),
        ["[Binäre Ausgabe ausgelassen]"]
    );
    // Drop reports cancellation without leaking pending bytes.
    drop(log);
    assert_eq!(
        lines(&mut receiver, project),
        ["Fehler: git Prozess abgebrochen"]
    );
}

#[test]
fn binary_commands_never_publish_their_stdout_and_display_budget_is_bounded() {
    let mut receiver = subscribe();
    let project = "binary-command";
    let mut stdout = tempfile::tempfile().unwrap();
    let mut stderr = tempfile::tempfile().unwrap();
    let mut log = CommandLog::new(project, Command::new("git").args(["diff", "--binary"]));
    stdout.write_all(b"private file contents\n").unwrap();
    for _ in 0..COMMAND_LINES + 20 {
        stderr.write_all(b"progress\n").unwrap();
    }
    for _ in 0..10 {
        log.poll(&stdout, &stderr);
    }
    let output = lines(&mut receiver, project);
    assert_eq!(output.len(), COMMAND_LINES + 2);
    assert_eq!(output.last().unwrap(), "[Weitere Ausgabe begrenzt]");
    assert!(!output.iter().any(|line| line.contains("private")));
}

#[test]
fn nested_project_scopes_restore_without_cross_thread_attribution() {
    let _outer = ProjectScope::new("outer");
    assert_eq!(current_project().as_deref(), Some("outer"));
    {
        let _inner = ProjectScope::new("inner");
        assert_eq!(current_project().as_deref(), Some("inner"));
        assert!(std::thread::spawn(current_project)
            .join()
            .unwrap()
            .is_none());
    }
    assert_eq!(current_project().as_deref(), Some("outer"));
}

#[test]
fn command_preserves_cwd_flags_refs_and_oids_but_masks_individual_secrets() {
    let mut receiver = subscribe();
    let project = "safe-command";
    let root = "/workspace/a-very-long-project-directory-name-with-more-than-thirty-two-characters";
    let oid = "0123456789abcdef0123456789abcdef01234567";
    let reference = "refs/factory/commits/0123456789abcdef0123456789abcdef01234567";
    let mut command = Command::new("git");
    command.current_dir(root).args([
        "-c",
        "core.longpaths=true",
        "-c",
        "http.extraHeader=Authorization: Bearer abc",
        "fetch",
        "--atomic",
        "--",
        "https://name:pass@example.org/repo",
        reference,
        oid,
    ]);
    let log = CommandLog::new(project, &command);
    let events = lines(&mut receiver, project);
    let line = &events[0];
    for expected in [
        root,
        oid,
        reference,
        "fetch",
        "--atomic",
        "core.longpaths=true",
    ] {
        assert!(line.contains(expected), "{line}");
    }
    for secret in ["Authorization", "Bearer abc", "name:pass", "https://"] {
        assert!(!line.contains(secret), "{line}");
    }
    assert!(line.contains("REDACTED"));
    assert_eq!(redact(line), *line);
    assert_eq!(redact(root), root);
    assert_eq!(redact(oid), oid);
    assert_eq!(redact(reference), reference);
    let spec = format!("{oid}:{reference}");
    assert_eq!(redact(&spec), spec);
    let relative =
        "./relative/a-very-long-project-directory-name-with-more-than-thirty-two-characters";
    assert_eq!(redact(relative), relative);
    drop(log);
}

#[cfg(unix)]
#[tokio::test]
async fn async_waiter_streams_with_explicit_project_identity() {
    let project = "async-live-child";
    let mut receiver = subscribe();
    let directory = tempfile::tempdir().unwrap();
    let release = directory.path().join("release");
    let stdout = tempfile::tempfile().unwrap();
    let stderr = tempfile::tempfile().unwrap();
    let mut command = Command::new("sh");
    command.args([
        "-c",
        "printf 'async ready\\r' >&2; while [ ! -f \"$1\" ]; do sleep 0.01; done",
        "sh",
    ]);
    command
        .arg(&release)
        .stdout(stdout.try_clone().unwrap())
        .stderr(stderr.try_clone().unwrap());
    let job = tokio::spawn(crate::process::status_observed(
        command,
        std::time::Duration::from_secs(3),
        project,
        stdout,
        stderr,
    ));
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let (id, line) = receiver.recv().await.unwrap();
            if id == project && line == "async ready" {
                break;
            }
        }
    })
    .await
    .unwrap();
    assert!(!job.is_finished());
    std::fs::write(release, []).unwrap();
    assert!(job.await.unwrap().unwrap().success());
    let output = lines(&mut receiver, project);
    let end = output.last().unwrap();
    assert!(end.starts_with("Exit 0 · "));
    assert!(end.ends_with(" ms"));
}

#[tokio::test]
async fn task_project_scopes_survive_yields_without_cross_project_events() {
    let first = tokio::spawn(scope("task-one", async {
        tokio::task::yield_now().await;
        current_project()
    }));
    let second = tokio::spawn(scope("task-two", async {
        tokio::task::yield_now().await;
        current_project()
    }));
    assert_eq!(first.await.unwrap().as_deref(), Some("task-one"));
    assert_eq!(second.await.unwrap().as_deref(), Some("task-two"));
    assert!(current_project().is_none());
}

#[cfg(unix)]
#[test]
fn child_output_arrives_before_exit_and_raw_capture_stays_intact() {
    let project = "live-child";
    let mut receiver = subscribe();
    let directory = tempfile::tempdir().unwrap();
    let release = directory.path().join("release");
    let child_release = release.clone();
    let job = std::thread::spawn(move || {
        let _project = ProjectScope::new(project);
        let mut command = Command::new("sh");
        command.args(["-c", "printf 'ready\\n'; printf 'stderr progress\\r' >&2; while [ ! -f \"$1\" ]; do sleep 0.01; done; printf 'tail' ", "sh"]);
        command.arg(child_release);
        crate::process::output(&mut command, std::time::Duration::from_secs(3)).unwrap()
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut observed = Vec::new();
    while !observed.iter().any(|line| line == "ready") {
        observed.extend(lines(&mut receiver, project));
        assert!(std::time::Instant::now() < deadline, "missing live output");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!job.is_finished());
    std::fs::write(release, []).unwrap();
    let output = job.join().unwrap();
    assert_eq!(output.stdout, b"ready\ntail");
    assert_eq!(output.stderr, b"stderr progress\r");
    observed.extend(lines(&mut receiver, project));
    assert!(observed.iter().any(|line| line == "tail"));
    assert!(observed.last().unwrap().starts_with("Exit 0 · "));
}

#[cfg(unix)]
#[test]
fn spawn_failure_nonzero_exit_and_timeout_produce_terminal_errors() {
    let mut receiver = subscribe();
    let project = "process-failures";
    let _scope = ProjectScope::new(project);
    let result = crate::process::output(
        &mut Command::new("/no-such-sync-cli-executable"),
        std::time::Duration::from_secs(1),
    );
    assert!(result.is_err());
    assert!(lines(&mut receiver, project)
        .last()
        .unwrap()
        .contains("NotFound"));
    let output = crate::process::output(
        Command::new("sh").args(["-c", "printf 'failure\\n' >&2; exit 7"]),
        std::time::Duration::from_secs(1),
    )
    .unwrap();
    assert_eq!(output.status.code(), Some(7));
    let events = lines(&mut receiver, project);
    assert!(events.iter().any(|line| line == "failure"));
    assert!(events.last().unwrap().starts_with("Exit 7 · "));
    let result = crate::process::output(
        Command::new("sh").args(["-c", "sleep 20"]),
        std::time::Duration::from_millis(30),
    );
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
    assert!(lines(&mut receiver, project)
        .last()
        .unwrap()
        .contains("TimedOut"));
}
