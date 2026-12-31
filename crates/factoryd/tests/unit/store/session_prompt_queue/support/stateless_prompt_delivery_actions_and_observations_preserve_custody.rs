#[test]
fn stateless_prompt_delivery_actions_and_observations_preserve_custody() {
    let mut state = PromptDeliveryState {
        sequence: 7,
        prompt: "same input".into(),
        attachments: vec![],
        command_id: CommandId::new(),
        prompt_request_id: RequestId::new(),
        operation_id: RequestId::new(),
        requested: PromptDelivery::Queue,
        actual: "queue".into(),
        pending: false,
        error: None,
        interrupt_dispatched: false,
    };
    assert!(state.can_change());
    state.actual = "preparing".into();
    state.pending = true;
    state.operation_id = state.prompt_request_id;
    assert!(
        state.can_change(),
        "An admitted prompt can be withdrawn before native inbox admission"
    );
    state.operation_id = RequestId::new();
    assert!(!state.can_change(), "Do not overwrite an in-flight action");
    state.actual = "queue".into();
    state.pending = false;
    state.pending = true;
    assert!(!state.can_change());
    state.pending = false;
    for terminal in ["delivered", "cancelled"] {
        state.actual = terminal.into();
        assert!(!state.can_change());
        let mut next = state.clone();
        next.actual = "queue".into();
        assert!(
            !observation_can_advance(&state, &next, 7),
            "Delayed observations cannot resurrect terminal input"
        );
    }
    state.actual = "steer".into();
    assert!(state.can_change());
    let mut next = state.clone();
    next.actual = "delivered".into();
    assert!(observation_can_advance(&state, &next, 7));
    assert!(
        !observation_can_advance(&state, &next, 6),
        "Cannot act before native admission"
    );
    next.pending = true;
    assert!(!observation_can_advance(&state, &next, 7));
    next.pending = false;
    next.operation_id = RequestId::new();
    assert!(
        !observation_can_advance(&state, &next, 7),
        "A stale action acknowledgement cannot settle a newer action"
    );
    assert_eq!(
        queued_prompt_message_id(state.prompt_request_id),
        queued_prompt_message_id(state.clone().prompt_request_id)
    );
}
