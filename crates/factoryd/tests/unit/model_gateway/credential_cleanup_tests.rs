#[test]
fn stateless_credential_cleanup_parks_without_work_and_keeps_failed_deletions_retryable() {
    let source=include_str!("../../../src/model_gateway.rs").replace("\r\n","\n");
    let cleanup=source.split("fn start_credential_cleanup(").nth(1).unwrap()
        .split("include!(").next().unwrap();
    assert!(!cleanup.contains("tokio::time::interval"));
    assert!(cleanup.contains("background(\"model-credential-cleanup\")"));
    assert!(cleanup.find("changed.as_mut().enable()").unwrap()
        <cleanup.find("db.model_credentials_to_clean()").unwrap());
    assert!(cleanup.contains("if full && !failed {continue;}"),"Drain all durable pages before parking");
    assert!(cleanup.contains("if retry {\n                let _=tokio::time::timeout(Duration::from_secs(60),changed).await;"));
    assert!(cleanup.contains("} else {\n                changed.await;"));
    assert!(cleanup.contains("Ok(Ok(()))"),"Failed acknowledgement also schedules recovery");
}

#[test]
fn stateless_only_new_credential_cleanup_rows_notify_on_the_existing_commit_transport() {
    let source=include_str!("../../../src/store/models.rs").replace("\r\n","\n");
    assert!(source.contains("SELECT pg_notify('factory_background'"));
    assert!(source.contains("':model-credential-cleanup'"));
    assert!(source.contains("ON CONFLICT DO NOTHING\", [&old])?>0 {notify_credential_cleanup(&tx)?;}"));
    assert!(source.contains("ON CONFLICT DO NOTHING\", [id])?>0 {\n                    notify_credential_cleanup(&tx)?;"));
    let listener=include_str!("../../../src/database/background_notifications.rs");
    assert!(listener.contains("kind == \"model-credential-cleanup\""));
    assert!(listener.contains("wakeups.background_all()"),"DB reconnect recovers missed cleanup notifications");
}
