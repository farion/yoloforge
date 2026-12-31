#[cfg(test)]
#[test]
fn cleanup_rejects_an_unowned_or_mismatched_session() {
    let session = serde_json::json!({"id":"ses_owner","metadata":{"factory_command":"owner"}});
    assert!(matches_factory_session(&session, "ses_owner", "owner"));
    assert!(!matches_factory_session(&session, "ses_other", "owner"));
    assert!(!matches_factory_session(&session, "ses_owner", "other"));
    assert!(!matches_factory_session(
        &serde_json::json!({"id":"ses_owner"}),
        "ses_owner",
        "owner"
    ));
}
