#[test]
fn stateless_order_query_separates_identity_update_cursor_and_native_position() {
    for complete in [true, false] {
        let (forward, after) = header_query(Some(21), None, complete);
        let (backward, before) = header_query(None, Some(99), complete);
        assert_eq!((after, before), (21, 99));
        assert_eq!(header_query(None, None, complete).1, i64::MAX as u64);
        assert!(forward.contains("changed_sequence>$3"));
        assert!(forward.contains("ORDER BY page.event_sequence"));
        assert!(backward.contains("anchor.sequence=$3"));
        assert!(backward.contains("ORDER BY page.position DESC,page.message_id DESC"));
        for query in [forward, backward] {
            assert!(query.contains("h.content_sequence"));
            assert!(query.contains("MIN(h.identity_sequence)"));
            assert!(query.contains("o.native_position"));
            assert_eq!(query.contains("LIMIT 33"), !complete);
            assert_eq!(
                query.contains("a.command_id,a.fingerprint,a.message_id"),
                complete
            );
            assert!(!query
                .split_once("), current AS")
                .unwrap()
                .0
                .contains("JOIN archive_messages"));
        }
    }
}
