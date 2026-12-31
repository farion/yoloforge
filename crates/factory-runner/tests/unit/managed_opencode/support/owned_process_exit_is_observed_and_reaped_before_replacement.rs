#[cfg(unix)]
#[tokio::test]
async fn owned_process_exit_is_observed_and_reaped_before_replacement() {
    let child = tokio::process::Command::new("/bin/sh")
        .args(["-c", "exit 17"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut managed = ManagedChild {
        child: Some(child),
        #[cfg(target_os = "linux")]
        adopted: None,
    };
    let status = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(status) = managed.try_wait().unwrap() {
                break status;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(status.contains("17"));
    assert_eq!(
        managed.try_wait().unwrap(),
        Some(status),
        "The reaped owner cannot become alive again"
    );
}
