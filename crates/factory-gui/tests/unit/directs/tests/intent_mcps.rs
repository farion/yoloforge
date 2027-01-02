#[test]
fn intent_mcp_dialog_loads_changes_and_reopens_in_every_state_without_a_session() {
    let mut app = crate::tests::fixture();
    let mut ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
    ticket.execution_command = None;
    ticket.requested_session = None;
    ticket.requested_runner = None;
    for &state in TicketState::ALL {
        ticket.status = state;
        let original = serde_json::to_value(&ticket).unwrap();
        let mut dialog = OptionsDialog::open_intent_options(&mut app, &ticket, OptionKind::Mcps);
        assert!(dialog.read.is_some());
        assert!(app.settings.pending.is_empty());
        assert_eq!(dialog.path(), format!("/v1/tasks/{}/mcps", ticket.id));
        dialog
            .receive_options(json!({"revision":42,"optional_mcps":["local","remote"]}))
            .unwrap();
        assert!(dialog.mcp_editable);
        assert!(dialog.model.is_none(), "MCP editing must not need a model");
        assert_eq!(dialog.mcps.as_ref().unwrap(), &["local", "remote"]);
        dialog.mcps = Some(vec!["remote".into()]);
        let body = dialog.intent_body().unwrap();
        let request: factory_protocol::mcp::SetIntentMcps =
            serde_json::from_value(body.clone()).unwrap();
        assert_eq!(request.expected_revision, Revision(42));
        assert_eq!(request.optional_mcps, ["remote"]);
        assert_eq!(body.as_object().unwrap().len(), 3);
        let saved = json!(factory_protocol::mcp::IntentMcps {
            revision: Revision(43),
            optional_mcps: request.optional_mcps,
        });
        let mut reopened = OptionsDialog::open_intent_options(&mut app, &ticket, OptionKind::Mcps);
        reopened.receive_options(saved).unwrap();
        assert_eq!(reopened.mcps.unwrap(), ["remote"]);
        assert_eq!(reopened.intent.unwrap().1, Revision(43));
        assert_eq!(serde_json::to_value(&ticket).unwrap(), original);
    }
}

#[test]
fn intent_mcp_save_sends_the_intent_put_after_grant_refresh_and_reopens_saved_selection() {
    let mut app = crate::tests::fixture();
    let mut ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
    ticket.status = TicketState::Backlog;
    ticket.depends_on = vec![TicketId::new()];
    ticket.execution_command = None;
    ticket.requested_session = None;
    let mut dialog = OptionsDialog::open_intent_options(&mut app, &ticket, OptionKind::Mcps);
    app.responses.insert(
        dialog.read.unwrap(),
        Ok(json!({"revision":42,"optional_mcps":["local","remote"]})),
    );
    let ctx = app.backend.context().clone();
    let draw = |dialog: &mut OptionsDialog, app: &mut App, events| {
        let mut closed = false;
        let frame = ctx.run(
            crate::tests::frame_input(egui::vec2(1000.0, 720.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    closed = dialog.show(ui, app, 600.0);
                });
            },
        );
        (frame, closed)
    };
    let (frame, closed) = draw(&mut dialog, &mut app, vec![]);
    assert!(!closed);
    assert!(dialog.loaded);
    dialog.mcps = Some(vec!["remote".into()]);
    let pos = frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == crate::tr!("Speichern") => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            _ => None,
        })
        .expect("Save button");
    let click = |pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    draw(
        &mut dialog,
        &mut app,
        vec![egui::Event::PointerMoved(pos), click(true)],
    );
    draw(&mut dialog, &mut app, vec![click(false)]);
    assert!(dialog.write.is_none());
    app.responses.insert(
        dialog.mcp_check.unwrap(),
        Ok(json!({
            "revision":1,"required":[],"optional":["local","remote"]
        })),
    );
    draw(&mut dialog, &mut app, vec![]);
    let saved = app
        .settings
        .pending
        .iter()
        .find(|request| request.path == format!("/v1/tasks/{}/mcps", ticket.id))
        .expect("durable MCP selection write");
    assert_eq!(saved.method, "PUT");
    assert_eq!(saved.body["expected_revision"], 42);
    assert_eq!(saved.body["optional_mcps"], json!(["remote"]));
    let response = json!({"revision":43,"optional_mcps":["remote"]});
    app.responses
        .insert(dialog.write.unwrap(), Ok(response.clone()));
    assert!(draw(&mut dialog, &mut app, vec![]).1);
    let mut reopened = OptionsDialog::open_intent_options(&mut app, &ticket, OptionKind::Mcps);
    app.responses.insert(reopened.read.unwrap(), Ok(response));
    draw(&mut reopened, &mut app, vec![]);
    assert_eq!(reopened.mcps.unwrap(), ["remote"]);
}
