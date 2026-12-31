#[test]
fn stateless_chat_count_includes_executor_finalization_until_the_command_settles() {
    // Native terminal observations arrive before command_result. They do not
    // erase the Chat while the executor saves/delivers its result.
    for phase in [
        "running",
        "succeeded",
        "failed",
        "interrupted",
        "finalizing",
    ] {
        let mut turn = DirectTurn {
            state: Some("accepted".into()),
            phase: Some(phase.into()),
            online: true,
            ..Default::default()
        };
        assert_eq!(turn.attention(), DirectsAttention::Working, "{phase}");
        turn.state = Some("succeeded".into());
        assert_eq!(turn.attention(), DirectsAttention::Idle, "{phase}");
        turn.state = Some("failed".into());
        assert_eq!(turn.attention(), DirectsAttention::Idle, "{phase}");
    }
}
