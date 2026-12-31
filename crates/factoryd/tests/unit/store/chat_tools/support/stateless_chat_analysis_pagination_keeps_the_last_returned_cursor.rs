#[test]
fn stateless_chat_analysis_pagination_keeps_the_last_returned_cursor() {
    let rows = (1..=26).rev().map(|id| (id, json!({"id":id}))).collect();
    let result = page(rows, 25, "sessions");
    assert_eq!(result["sessions"].as_array().unwrap().len(), 25);
    assert_eq!(result["sessions"][24]["id"], 2);
    assert_eq!(result["next_before"], 2);
    assert!(page(vec![], 25, "sessions")["next_before"].is_null());
    assert!(page(vec![(1, json!({"id":1}))], 25, "sessions")["next_before"].is_null());
}
