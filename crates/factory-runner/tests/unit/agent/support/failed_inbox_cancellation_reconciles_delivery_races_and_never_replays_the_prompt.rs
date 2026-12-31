#[test]
fn failed_inbox_cancellation_reconciles_delivery_races_and_never_replays_the_prompt() {
    assert_eq!(
        failed_inbox_resolution(true, false),
        FailedInboxResolution::Pending
    );
    assert_eq!(
        failed_inbox_resolution(false, false),
        FailedInboxResolution::Cancelled
    );
    for queued in [true, false] {
        assert_eq!(
            failed_inbox_resolution(queued, true),
            FailedInboxResolution::Delivered
        );
    }
    let session = serde_json::json!({"outcome":"failed","time":{"busy":10,"idle":20}});
    assert!(
        failed_prompt_outcome(&session, Some(11.0), false),
        "failure after inbox admission"
    );
    assert!(
        !failed_prompt_outcome(&session, Some(21.0), false),
        "a newer queued prompt must not inherit an older failure"
    );
}
