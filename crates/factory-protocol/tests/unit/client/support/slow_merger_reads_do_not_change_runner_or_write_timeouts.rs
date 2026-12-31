#[test]
fn slow_merger_reads_do_not_change_runner_or_write_timeouts() {
    assert_eq!(
        management_timeout("POST", "/v1/projects/p/merger/open"),
        Some(Duration::from_secs(30))
    );
    assert_eq!(
        management_timeout("POST", "/v1/projects/p/merger/prompt"),
        None
    );
    assert_eq!(management_timeout("POST", "/v1/runners/r/heartbeat"), None);
    assert_eq!(
        management_timeout("POST", "/v1/projects/p/releases"),
        Some(Duration::from_secs(20))
    );
    assert_eq!(management_timeout("GET", "/v1/projects/p/releases"), None);
    assert_eq!(
        management_timeout("PUT", "/v1/projects/p/mirror"),
        Some(Duration::from_secs(25))
    );
    assert_eq!(
        management_timeout(
            "POST",
            "/v1/model-settings/accesses/a/openai/oauth/complete"
        ),
        Some(Duration::from_secs(310))
    );
}
