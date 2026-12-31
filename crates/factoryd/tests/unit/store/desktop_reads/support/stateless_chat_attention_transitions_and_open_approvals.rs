#[test]
fn stateless_chat_attention_transitions_and_open_approvals() {
    use DirectsAttention::*;
    let mut turn = DirectTurn {
        state: Some("accepted".into()),
        phase: Some("running".into()),
        online: true,
        ..Default::default()
    };
    assert_eq!(turn.attention(), Working); // Also covers automatic protocol repair.
    turn.phase = Some("waiting_input".into());
    assert_eq!(turn.attention(), NeedsInput); // Explicit signal, no question tool needed.
    turn.phase = Some("running".into());
    assert_eq!(turn.attention(), Working);
    turn.state = Some("succeeded".into());
    turn.phase = Some("succeeded".into());
    assert_eq!(turn.attention(), Idle);
    turn.needs_input = true;
    assert_eq!(turn.attention(), NeedsInput); // An open structured approval wins.
    turn.phase = Some("finalizing".into());
    assert_eq!(turn.attention(), NeedsInput); // Archiving cannot dismiss a decision.
    turn.needs_input = false;
    assert_eq!(turn.attention(), Idle);
}
