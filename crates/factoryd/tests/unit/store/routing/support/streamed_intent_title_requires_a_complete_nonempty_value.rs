#[test]
fn streamed_intent_title_requires_a_complete_nonempty_value() {
    for text in [
        r#"{"action":"new"}"#,
        r#"{"intent_title":"  "}"#,
        r#"{"intent_title":"Partial"#,
        r#"{"intent_title":"Missing delimiter""#,
    ] {
        assert_eq!(streamed_title(text), None, "{text}");
    }
    assert_eq!(
        streamed_title("```json\n{\"intent_title\":\"  Suche   schneller  machen \",").as_deref(),
        Some("Suche schneller machen")
    );
}
