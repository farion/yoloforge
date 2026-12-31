#[test]
fn stateless_working_directs_are_selected_individually_even_when_others_need_input() {
    let running = DirectTurn {
        state: Some("accepted".into()),
        phase: Some("running".into()),
        online: true,
        ..Default::default()
    };
    let make = |turn: DirectTurn| {
        (
            DirectAssignment {
                id: CommandId::new(),
                root: None,
                reference: None,
                title: None,
            },
            turn.attention(),
        )
    };
    let turns = [
        make(running),
        make(DirectTurn {
            state: Some("pending".into()),
            preparing: true,
            online: true,
            ..Default::default()
        }),
        make(DirectTurn {
            state: Some("succeeded".into()),
            ..Default::default()
        }),
        make(DirectTurn {
            phase: Some("waiting_input".into()),
            needs_input: true,
            ..Default::default()
        }),
        make(DirectTurn {
            state: Some("accepted".into()),
            blocked: true,
            online: true,
            ..Default::default()
        }),
        make(DirectTurn {
            state: Some("accepted".into()),
            online: false,
            ..Default::default()
        }),
    ];
    assert_eq!(
        working_directs(&turns).map(|d| d.id).collect::<Vec<_>>(),
        [turns[0].0.id, turns[1].0.id]
    );
    assert_eq!(
        DirectsAttention::summarize(turns.iter().map(|(_, attention)| *attention)),
        DirectsAttention::WorkingNeedsInput
    );
}
