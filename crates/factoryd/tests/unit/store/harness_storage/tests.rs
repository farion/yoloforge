use super::*;
use serde_json::json;

#[test]
fn closed_contract_preserves_optional_empty_shapes_and_rejects_unmodeled_values() {
    assert!(parse(None).unwrap().is_none());
    let empty = parse(Some(&json!({}))).unwrap().unwrap();
    assert!(empty.instructions.is_none() && !empty.mcp && !empty.servers);
    let explicit = parse(Some(&json!({"instructions":[],"mcp":{}})))
        .unwrap()
        .unwrap();
    assert_eq!(explicit.instructions, Some(vec![]));
    assert!(explicit.mcp && !explicit.servers);
    let nested = parse(Some(&json!({"mcp":{"servers":{}}})))
        .unwrap()
        .unwrap();
    assert!(nested.mcp && nested.servers);
    for invalid in [
        json!(null),
        json!([]),
        json!({"instructions":null}),
        json!({"instructions":[1]}),
        json!({"instructions":["a"],"future":true}),
        json!({"mcp":null}),
        json!({"mcp":{"servers":null}}),
        json!({"mcp":{"servers":{},"future":true}}),
        json!({"mcp":{"servers":{"x":{}}}}),
    ] {
        assert!(parse(Some(&invalid)).is_err(), "{invalid}");
    }
}
