#[test]
fn stateless_order_query_separates_identity_update_cursor_and_native_position() {
    let source=include_str!("../../../../../src/store/conversation_order.rs");
    let headers=source.split("pub(super) fn headers").nth(1).unwrap().split("impl Store").next().unwrap();
    assert!(headers.contains("o.native_position"));
    assert!(headers.contains("anchor.sequence=$3"));
    assert!(headers.contains("event_sequence"));
    assert!(!headers.contains("time_created"));
}
