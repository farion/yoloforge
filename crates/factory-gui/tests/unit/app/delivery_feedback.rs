use super::*;

#[test]
fn delivery_feedback_replaces_controls_in_click_frame_without_resizing() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    let command = snapshot.commands[0].id;
    let request = RequestId::new();
    snapshot.prompt_deliveries = vec![PromptDeliveryState {
        command_id: command,
        prompt_request_id: request,
        operation_id: request,
        requested: PromptDelivery::Queue,
        sequence: 1,
        prompt: "Text".into(),
        attachments: vec![],
        pending: false,
        actual: "queue".into(),
        interrupt_dispatched: false,
        error: None,
    }];
    let mut prompt = crate::conversation::SubmittedPrompt::new("Text", std::iter::empty());
    prompt.steering = Some((command, request));
    let render = |app: &mut App, events| {
        let mut rect = egui::Rect::NOTHING;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420., 320.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    rect = prompt.show(ui, app, BLUE).rect;
                });
            },
        );
        let labels = output
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().to_owned(), t.pos + t.galley.size() / 2.))
                }
                _ => None,
            })
            .collect::<BTreeMap<_, _>>();
        (rect, labels)
    };
    let (rect, _) = render(&mut app, vec![]);
    let id = egui::Id::new(("delivery-button", request, PromptDelivery::Interrupt as u8));
    let pos = ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap().center();
    let click = |pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    render(&mut app, vec![egui::Event::PointerMoved(pos)]);
    render(&mut app, vec![click(true)]);
    let (sending, labels) = render(&mut app, vec![click(false)]);
    assert!(labels.contains_key(crate::tr!("Wird sofort gesendet …")));
    assert!(!labels.contains_key(egui_phosphor::regular::STOP));
    assert_eq!(rect, sending);
    let id = app.delivery_actions[&request].id;
    app.receive_request(id, Ok(Value::Bool(true)));
    let (accepted, labels) = render(&mut app, vec![]);
    assert!(labels.contains_key(crate::tr!("Sofortige Zustellung angenommen")));
    assert_eq!(rect, accepted);
}

#[test]
fn delivery_feedback_tracks_receipt_retry_and_snapshot_order() {
    for mode in [
        PromptDelivery::Interrupt,
        PromptDelivery::Queue,
        PromptDelivery::Steer,
    ] {
        let mut app = crate::tests::fixture();
        app.online = true;
        let prompt = RequestId::new();
        let mut state = PromptDeliveryState {
            command_id: app.snapshot.as_ref().unwrap().commands[0].id,
            prompt_request_id: prompt,
            operation_id: prompt,
            requested: PromptDelivery::Queue,
            sequence: 1,
            prompt: "Text".into(),
            attachments: vec![],
            pending: false,
            actual: if mode == PromptDelivery::Queue {
                "steer"
            } else {
                "queue"
            }
            .into(),
            interrupt_dispatched: false,
            error: None,
        };
        app.change_delivery(&state, mode, "test");
        let first = app.delivery_actions[&prompt];
        for _ in 0..5 {
            app.change_delivery(&state, PromptDelivery::Cancel, "duplicate");
            app.observe_delivery(&state);
            assert_eq!(
                app.delivery_phase(app.delivery_actions[&prompt]),
                Phase::Sending
            );
        }
        assert_eq!(app.settings.pending.len(), 1);
        app.receive_request(first.id, Ok(Value::Bool(false)));
        assert_eq!(app.delivery_phase(first), Phase::Failed);
        app.retry_delivery(&state, first);
        assert_eq!(app.delivery_phase(first), Phase::Sending);
        assert_eq!(app.settings.pending[0].id, first.id);
        app.receive_request(
            first.id,
            Err(Failure {
                uncertain: false,
                message: "409".into(),
            }),
        );
        assert_eq!(app.delivery_phase(first), Phase::Failed);
        app.retry_delivery(&state, first);
        let next = app.delivery_actions[&prompt];
        assert_ne!(next.operation, first.operation);
        assert_eq!(next.mode, mode);
        if mode == PromptDelivery::Queue {
            app.receive_request(next.id, Ok(Value::Bool(true)));
            app.observe_delivery(&state);
            assert_eq!(
                app.delivery_phase(app.delivery_actions[&prompt]),
                Phase::Accepted
            );
        }
        state.operation_id = next.operation;
        state.pending = true;
        app.observe_delivery(&state);
        assert_eq!(
            app.delivery_phase(app.delivery_actions[&prompt]),
            Phase::Accepted
        );
        state.pending = false;
        app.observe_delivery(&state);
        if mode != PromptDelivery::Queue {
            app.receive_request(next.id, Ok(Value::Bool(true)));
        }
        assert!(!app.delivery_actions.contains_key(&prompt));
    }
}
