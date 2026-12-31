#[test]
fn stateless_directs_navigation_attention() {
    use DirectsAttention::*;
    let running = DirectTurn {
        state: Some("accepted".into()),
        phase: Some("running".into()),
        online: true,
        ..Default::default()
    };
    let question = DirectTurn {
        needs_input: true,
        ..Default::default()
    };
    let empty = DirectTurn {
        no_turn: true,
        ..Default::default()
    };
    let finished = DirectTurn {
        state: Some("succeeded".into()),
        ..Default::default()
    };
    assert_eq!(DirectsAttention::summarize([]), Idle);
    assert_eq!(DirectsAttention::summarize([running.attention()]), Working);
    assert_eq!(empty.attention(), Idle);
    assert_eq!(finished.attention(), Idle);
    for turn in [
        question,
        DirectTurn {
            phase: Some("waiting_input".into()),
            ..running
        },
    ] {
        assert_eq!(
            DirectsAttention::summarize([Working, turn.attention()]),
            WorkingNeedsInput
        );
    }
    assert_eq!(
        DirectTurn {
            phase: Some("waiting_input".into()),
            ..Default::default()
        }
        .attention(),
        Idle
    );
    assert_eq!(DirectsAttention::summarize([Working, Idle]), Working);
    assert_eq!(
        DirectTurn {
            state: Some("accepted".into()),
            ..Default::default()
        }
        .attention(),
        Idle
    );
    assert_eq!(
        DirectTurn {
            no_turn: true,
            blocked: true,
            ..Default::default()
        }
        .attention(),
        Idle
    );
}
