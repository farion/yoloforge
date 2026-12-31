#[test]
fn claude_offline_runner_keeps_its_catalog_visible() {
    let runner = ClaudeRunner {
        id: RunnerId::new(),
        name: "Arbeit".into(),
        online: false,
        catalog_ready: false,
        models: vec!["opus".into()],
    };
    assert_eq!(claude_runner_state(&runner), crate::tr!("Runner offline"));
    assert_eq!(runner.models.join(", "), "opus");
}
