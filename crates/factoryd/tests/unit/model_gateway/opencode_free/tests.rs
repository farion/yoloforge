use super::*;

#[test]
fn native_catalog_accepts_only_enabled_free_chat_models_with_tools() {
    let free = json!({"id":"big-pickle","modelID":"upstream-id","providerID":"opencode",
        "enabled":true,"type":"chat","capabilities":{"tools":true},"cost":[{"input":0,"output":0}]});
    let mut paid = free.clone();
    paid["cost"] = json!([{"input":0,"output":0},{"input":0,"output":1}]);
    let mut disabled = free.clone();
    disabled["enabled"] = false.into();
    let mut other = free.clone();
    other["providerID"] = "opencode-go".into();
    let mut tool_less = free.clone();
    tool_less["capabilities"]["tools"] = false.into();
    let mut unpriced = free.clone();
    unpriced["cost"] = json!([]);
    assert_eq!(
        model_ids(&json!({"data":[paid,disabled,other,tool_less,unpriced,free,free]})),
        ["big-pickle"]
    );
}
