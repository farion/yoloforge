use super::*;

#[test]
fn child_job_helper() {
    if std::env::var_os("YOLOFORGE_CHILD_JOB_TEST").is_some() {
        println!("CHILD_READY");
        std::io::Write::flush(&mut std::io::stdout()).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(30));
    }
}

fn child(marker: &str) -> std::process::Child {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "child_job::tests::child_job_helper",
            "--nocapture",
        ])
        .args(["--skip", marker])
        .env("YOLOFORGE_CHILD_JOB_TEST", "1")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::BufRead;
    let output = std::io::BufReader::new(child.stdout.take().unwrap());
    assert!(output.lines().any(|line| line.unwrap() == "CHILD_READY"));
    child
}

#[test]
fn closing_job_kills_only_its_assigned_child() {
    let mut owned = child("job-owned");
    let mut unrelated = child("job-unrelated");
    let job = ChildJob::new().unwrap();
    let handle = job
        .assign(owned.id(), &std::env::current_exe().unwrap())
        .unwrap();
    assert!(owned.try_wait().unwrap().is_none());
    drop(job);
    assert_eq!(
        unsafe { WaitForSingleObject(handle.as_raw_handle(), 5000) },
        WAIT_OBJECT_0
    );
    owned.wait().unwrap();
    assert!(unrelated.try_wait().unwrap().is_none());
    unrelated.kill().unwrap();
    unrelated.wait().unwrap();
}

#[test]
fn orphan_recovery_requires_the_exact_service_arguments() {
    let mut owned = child("orphan-owned");
    let executable = std::env::current_exe().unwrap();
    assert!(!stop_orphan(&executable, &["serve", "--port", "12345"]).unwrap());
    assert!(owned.try_wait().unwrap().is_none());
    assert!(stop_orphan(
        &executable,
        &[
            "--exact",
            "child_job::tests::child_job_helper",
            "--nocapture",
            "--skip",
            "orphan-owned"
        ]
    )
    .unwrap());
    owned.wait().unwrap();
}
