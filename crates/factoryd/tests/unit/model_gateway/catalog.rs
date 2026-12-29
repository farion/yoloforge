use super::*;

#[test]
fn stateless_catalog_keeps_fast_identity_and_native_reasoning_choices() {
    let value = json!({"data":[
        {"providerID":"openai","id":"gpt-6.1-sol","modelID":"gpt-6.1-sol","name":"Sol",
            "variants":[{"id":"low"},{"id":"high"}]},
        {"providerID":"openai","id":"gpt-6.1-sol-fast","modelID":"gpt-6.1-sol","name":"Sol Fast",
            "variants":[{"id":"low"}]},
        {"providerID":"openai","id":"disabled","enabled":false},
        {"providerID":"other","id":"foreign"},
        {"providerID":"openai","id":"image","type":"image"}
    ]});
    let models = entries(&value, "openai").unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models["gpt-6.1-sol-fast"].name, "Sol Fast");
    assert_eq!(models["gpt-6.1-sol-fast"].variants, ["low"]);
    assert_eq!(models["gpt-6.1-sol"].variants, ["low", "high"]);
}
