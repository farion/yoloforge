#[test]
fn newly_created_native_session_is_not_a_previous_prompt_execution() {
    let created = serde_json::json!({
        "id":"evt_created","created":1797887455569_u64,"type":"session.created",
        "durable":{"aggregateID":"ses_test","seq":0,"version":1},
        "data":{"sessionID":"ses_test","projectID":"project","agent":"build",
            "location":{"directory":"/prepared"},"version":"2.4.1"}
    });
    let sync = "data: {\"type\":\"log.synced\",\"aggregateID\":\"ses_test\",\"seq\":0}\n\n";
    let log = format!("data: {created}\n\n{sync}");
    assert!(empty_log("ses_test", log.as_bytes()).unwrap());
    assert!(empty_log("ses_other", log.as_bytes()).is_err());
    assert!(empty_log("ses_test", format!("data: {created}\n\n").as_bytes()).is_err());
    assert!(empty_log(
        "ses_test",
        format!("data: {created}\n\ndata: {created}\n\n{sync}").as_bytes()
    )
    .is_err());
    assert!(empty_log("ses_test", format!("{sync}data: {created}\n\n").as_bytes()).is_err());
    for (field, value) in [
        ("/durable/seq", serde_json::json!(1)),
        ("/durable/version", serde_json::json!(2)),
        ("/data/sessionID", serde_json::json!("ses_other")),
    ] {
        let mut changed = created.clone();
        *changed.pointer_mut(field).unwrap() = value;
        assert!(
            !empty_log("ses_test", format!("data: {changed}\n\n{sync}").as_bytes())
                .unwrap_or(false),
            "{field}"
        );
    }
    for kind in [
        "session.prompt",
        "message.created",
        "session.updated",
        "unknown.event",
    ] {
        let log = format!("data: {created}\n\ndata: {{\"type\":\"{kind}\"}}\n\n{sync}");
        assert!(!empty_log("ses_test", log.as_bytes()).unwrap(), "{kind}");
    }
}
