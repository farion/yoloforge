#[test]
fn stateless_title_inference_accepts_only_offered_ids() {
    let choices = BTreeMap::from([("blender".into(), "Blender".into())]);
    for (response, expected) in [
        (
            serde_json::json!(["blender", "unknown", "blender"]),
            Some(BTreeSet::from(["blender".into()])),
        ),
        (serde_json::json!([]), Some(BTreeSet::new())),
        (serde_json::json!([42]), None),
        (serde_json::Value::Null, None),
    ] {
        assert_eq!(inferred_mcps(&response, &choices), expected);
    }
}
