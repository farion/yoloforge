#[test]
fn stateless_order_query_separates_identity_update_cursor_and_native_position() {
    let source=include_str!("../../../../../src/store/conversation_order.rs");
    let headers=source.split("pub(super) fn headers").nth(1).unwrap().split("impl Store").next().unwrap();
    assert!(headers.contains("o.native_position"));
    assert!(headers.contains("anchor.sequence=$3"));
    assert!(headers.contains("event_sequence"));
    assert!(!headers.contains("time_created"));
    let versions=headers.split("let base=").nth(1).unwrap().split("let latest_order").next().unwrap();
    assert!(versions.contains("h.content_sequence"));
    assert!(versions.contains("MIN(h.identity_sequence)"));
    assert!(!versions.contains("JOIN archive_messages"),
        "Version selection must not scan archive metadata for the whole conversation");
    assert!(headers.contains("let limit=if complete {\"\"}else{\"LIMIT 33\"}"),
        "Complete Intent reads must not truncate historical messages; ordinary windows remain bounded");
    assert_eq!(headers.matches("{limit}) page").count(),2,
        "Both query directions must use the selected complete/windowed read policy");
    assert_eq!(headers.matches("JOIN archive_messages a ON a.sequence=page.sequence").count(),2);
}
