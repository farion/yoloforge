#[test]
fn stateless_result_delivery_does_not_reenter_deleted_chat_lifecycle() {
    let sql = lifecycle_direct_by_stream_sql(false);
    assert_eq!(
        sql.split(" FROM directs d ").nth(1),
        Some("WHERE d.stream_id=$1 AND NOT d.deleted")
    );
    assert_eq!(
        lifecycle_direct_by_stream_sql(true),
        format!("{sql} FOR NO KEY UPDATE OF d")
    );
}
