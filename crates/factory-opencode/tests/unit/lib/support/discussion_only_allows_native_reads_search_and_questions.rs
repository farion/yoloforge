#[test]
fn discussion_only_allows_native_reads_search_and_questions() {
    let rules = discussion_permissions();
    let rules = rules.as_array().unwrap();
    assert_eq!(
        rules[0],
        serde_json::json!({"action":"*","resource":"*","effect":"deny"})
    );
    let allowed: Vec<_> = rules[1..]
        .iter()
        .map(|rule| {
            assert_eq!(rule["effect"], "allow");
            rule["action"].as_str().unwrap()
        })
        .collect();
    assert_eq!(
        allowed,
        ["read", "glob", "grep", "question", "factory_turn_signal"]
    );
}
