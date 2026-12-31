#[test]
fn intent_facts_refresh_on_events_not_elapsed_time_or_rendering() {
    let (mut app, intent, _) = setup();
    let _ = draw(&mut app, vec![]);
    let _ = draw(&mut app, vec![]);
    assert!(app.tabs[0].intent_history.facts_current);
    assert!(
        !app.tabs[0].intent_history.input_read.is_pending(),
        "Rendering cannot restart periodic history reads"
    );
    let event = factory_protocol::FactoryEvent {
        sequence: 1,
        kind: "ticket.updated".into(),
        aggregate_id: intent.to_string(),
        created_unix_ms: 1,
        payload: json!({}),
    };
    changed(&mut app, Some(&event));
    assert!(!app.tabs[0].intent_history.facts_current);
    let _ = draw(&mut app, vec![]);
    assert!(app.tabs[0].intent_history.facts_current);
    assert!(app.tabs[0].intent_history.input_read.is_pending());
}
