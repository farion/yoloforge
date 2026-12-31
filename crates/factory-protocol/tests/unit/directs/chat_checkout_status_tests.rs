use super::*;

#[test]
fn local_availability_requires_integration_and_every_registered_copy_receipt() {
    for (integrated, targets, delivered) in
        [(false, 1, 1), (true, 0, 0), (true, 2, 1), (true, 1, 0)]
    {
        assert_eq!(
            ChatCheckoutStatus::from_receipts(integrated, targets, delivered, None).state,
            ChatCheckoutPhase::Running
        );
    }
    let available =
        ChatCheckoutStatus::from_receipts(true, 2, 2, Some("Unrelated later cache error".into()));
    assert_eq!(available.state, ChatCheckoutPhase::Available);
    assert!(available.error.is_none());
    let failed = ChatCheckoutStatus::from_receipts(false, 2, 0, Some("Git: disk full".into()));
    assert_eq!(failed.state, ChatCheckoutPhase::Failed);
    assert_eq!(failed.error.as_deref(), Some("Git: disk full"));
    let retry = ChatCheckoutStatus::from_receipts(false, 2, 0, None);
    assert_eq!(retry.state, ChatCheckoutPhase::Running);
}
