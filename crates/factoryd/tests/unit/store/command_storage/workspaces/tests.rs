use super::*;

#[test]
fn stateless_command_setup_distinguishes_native_config_and_empty_harness_without_hidden_json() {
    assert_eq!(harness_mode(&None).unwrap(), false);
    assert_eq!(harness_mode(&Some(serde_json::json!({}))).unwrap(), true);
    assert!(harness_mode(&Some(serde_json::json!({"native":"unmodeled"}))).is_err());
    assert_eq!(COLUMNS.split(',').count(), 21);
}
