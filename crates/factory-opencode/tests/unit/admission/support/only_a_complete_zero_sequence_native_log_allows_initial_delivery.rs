#[test]
fn only_a_complete_zero_sequence_native_log_allows_initial_delivery() {
    assert!(empty_log(
        "ses_test",
        b"data: {\"type\":\"log.synced\",\"aggregateID\":\"ses_test\",\"seq\":0}\n\n"
    )
    .unwrap());
    assert!(!empty_log(
        "ses_test",
        b"data: {\"type\":\"log.synced\",\"aggregateID\":\"ses_test\",\"seq\":1}\n\n"
    )
    .unwrap());
    assert!(!empty_log(
        "ses_test",
        b"data: {\"type\":\"session.prompt\",\"seq\":1}\n\n"
    )
    .unwrap());
    for input in [
        "",
        "data: broken\n\n",
        "data: {\"type\":\"log.synced\",\"aggregateID\":\"ses_other\",\"seq\":0}\n\n",
        "data: {\"type\":\"log.synced\",\"aggregateID\":\"ses_test\"}\n\n",
    ] {
        assert!(empty_log("ses_test", input.as_bytes()).is_err());
    }
}
