#[test]
fn stateless_runner_can_return_its_complete_active_inbox_as_known_commands() {
    for count in [0,16,17,64,256] {
        let ids=(0..count).map(|_|CommandId::new().to_string()).collect::<Vec<_>>();
        assert_eq!(known_commands(&ids.join(",")).unwrap().len(),count);
    }
    let id=CommandId::new();
    assert_eq!(known_commands(&format!("{id},{id}")).unwrap().len(),1);
    assert!(known_commands("invalid-command-id").is_none());
    let source=include_str!("../../../../src/work_routes.rs");
    let handler=source.split("\npub(super) async fn pending_commands(").nth(1).unwrap()
        .split("let deadline").next().unwrap();
    assert!(!handler.contains("known.len()"));
    assert!(handler.contains("query.wait_seconds > 20"));
}
