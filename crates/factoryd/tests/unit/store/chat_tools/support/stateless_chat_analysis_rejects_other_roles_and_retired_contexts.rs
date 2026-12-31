#[test]
fn stateless_chat_analysis_rejects_other_roles_and_retired_contexts() {
    assert!(chat_access("direct", false));
    for role in ["merger", "implementer", "release-agent", "reviewer", ""] {
        assert!(!chat_access(role, false));
    }
    assert!(!chat_access("direct", true));
    let grant = factory_protocol::settings_values::RunGrant {
        token: "scoped-token".into(),
        session_root: CommandId::new(),
        publish: false,
        analysis: true,
    };
    let value = serde_json::to_value(grant).unwrap();
    assert_eq!(value["analysis"], true);
    assert_eq!(value["publish"], false);
}
