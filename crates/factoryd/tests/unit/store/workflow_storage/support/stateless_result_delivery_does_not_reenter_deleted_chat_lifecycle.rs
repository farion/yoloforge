#[test]
fn stateless_result_delivery_does_not_reenter_deleted_chat_lifecycle() {
    let sql = lifecycle_direct_by_stream_sql();
    assert_eq!(sql.split(" FROM directs d ").nth(1),
        Some("WHERE d.stream_id=$1 AND NOT d.deleted"));
    // Both initial completion and receipt replay use the same active-only
    // lookup. Neither may turn a retained tombstone into a visible chat.
    for (source, marker) in [
        (include_str!("../../../../../src/store/directs.rs"), "pub(super) fn completed("),
        (include_str!("../../../../../src/store/work.rs"), "pub fn complete("),
    ] {
        let completion = source.split(marker).nth(1).expect("completion handler");
        assert!(completion.contains("workflow_storage::direct_by_stream("));
    }
}
