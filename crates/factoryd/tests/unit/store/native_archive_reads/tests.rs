use super::*;

#[test]
fn stateless_purge_bounds_the_native_page_before_attachment_inspection() {
    let sql = purge_page_query();
    let (page, projection) = sql.split_once("LIMIT 32)").unwrap();
    assert!(page.contains("purge_page AS MATERIALIZED"));
    assert!(page.contains("command_id=$1 AND sequence>$2 ORDER BY sequence"));
    assert!(!page.contains("has_inline_attachment"));
    assert!(!page.contains("base64"));
    assert!(projection.contains("FROM bounded_page h JOIN archive_native"));
    assert!(projection.contains("bytes<=524288 OR sequence=(SELECT min(sequence)"));
    assert!(projection.contains("WHEN has_inline_attachment THEN sequence ELSE -sequence"));
    assert!(projection.contains("AS has_inline_attachment"));
}

#[test]
fn stateless_usage_headers_read_all_native_number_slots_without_rounding() {
    let sql = query("SELECT tokens_input,created_ms FROM archive_messages a");
    for name in [
        "tokens_input",
        "tokens_output",
        "tokens_reasoning",
        "tokens_cache_read",
        "tokens_cache_write",
        "time_created",
    ] {
        let expression = integer(name);
        assert!(sql.contains(&expression));
        assert!(expression.contains(&format!("n.{name}_real=trunc(n.{name}_real)")));
        assert!(expression.contains(&format!("trunc(n.{name}_real::numeric,0)")));
    }
    assert!(sql.contains("BETWEEN 0 AND 18446744073709551615"));
    assert!(
        sql.contains("JOIN archive_native n ON n.sequence=COALESCE(h.body_sequence,h.sequence)")
    );
    assert!(
        sql.contains("SELECT h.sequence,h.command_id,h.message_id"),
        "A shared body must not change its turn's cursor"
    );
}
