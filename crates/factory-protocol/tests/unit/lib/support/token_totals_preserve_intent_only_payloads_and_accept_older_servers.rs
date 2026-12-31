#[test]
fn token_totals_preserve_intent_only_payloads_and_accept_older_servers() {
    let ticket = TicketId::new();
    let mut totals = ObservedTokenTotals::default();
    assert!(totals.is_empty());
    totals.by_intent.insert(ticket, 123);
    assert!(!totals.is_empty());
    let encoded = serde_json::to_string(&totals).unwrap();
    assert_eq!(
        serde_json::from_str::<ObservedTokenTotals>(&encoded)
            .unwrap()
            .by_intent[&ticket],
        123
    );
    assert!(
        serde_json::from_str::<ObservedTokenTotals>(r#"{"by_session":{},"by_execution":{}}"#)
            .unwrap()
            .by_intent
            .is_empty()
    );
}
