#[test]
fn factory_prompt_describes_the_request_without_claiming_execution_or_success() {
    let conflict = embedded_prompt!(
        "merger/project-integration.md",
        base = "base",
        source = "source"
    );
    for (role, text, expected) in [
        (
            "merger",
            conflict.as_ref(),
            crate::tr!("Merge-Konflikte beheben und Ergebnis prüfen"),
        ),
        (
            "merger",
            "Resolve the Git conflict for this Factory integration in the isolated worktree.",
            crate::tr!("Merge-Konflikte beheben und Ergebnis prüfen"),
        ),
        (
            "merger",
            embedded_prompt!("merger/maintenance.md"),
            crate::tr!("Fehlgeschlagene Projektprüfung reparieren"),
        ),
        (
            "merger",
            "Other integration instructions",
            crate::tr!("Änderungen integrieren und prüfen"),
        ),
        (
            "reviewer",
            "Review",
            crate::tr!("Umsetzung prüfen und Review erstellen"),
        ),
        (
            "custom",
            "\nConcrete original instruction\nMore",
            "Concrete original instruction",
        ),
    ] {
        assert_eq!(factory_prompt::purpose(role, text), expected);
    }
}

#[test]
fn archived_factory_conflict_has_a_concrete_heading_and_keeps_full_prompt_accessible() {
    let prompt = embedded_prompt!(
        "merger/project-integration.md",
        base = "pinned-base",
        source = "submitted-source"
    )
    .to_string();
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut app = crate::tests::fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let command = &mut snapshot.commands[0];
        let id = command.id;
        let spec = command.agent_spec.as_mut().unwrap();
        spec.role = "merger".into();
        spec.manual_turn = false;
        spec.user_prompt = Some(String::new());
        spec.prompt = prompt.clone();
        let entry = ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message: json!({"id":agent_message_id(id), "type":"user", "text":prompt}),
        };
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| {
            ctx.run(crate::tests::frame_input(size, events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    message(ui, app, id, &entry, false);
                });
            })
        };
        let text = |output: &egui::FullOutput| {
            output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => Some(text.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let output = render(&mut app, vec![]);
        let collapsed = text(&output);
        assert!(
            collapsed.contains(crate::tr!("Merge-Konflikte beheben und Ergebnis prüfen")),
            "{collapsed}"
        );
        assert!(
            collapsed.contains(crate::tr!("Vollständiger Factory-Auftrag")),
            "{collapsed}"
        );
        assert!(
            !collapsed.contains(crate::tr!("Factory-Auftrag · Prompt")),
            "{collapsed}"
        );
        assert!(!collapsed.contains("pinned-base"), "{collapsed}");
        let pos = ctx
            .data(|data| data.get_temp::<egui::Rect>(egui::Id::new("test-native-factory-prompt")))
            .unwrap()
            .center();
        render(
            &mut app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ],
        );
        render(
            &mut app,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
        );
        let output = render(&mut app, vec![]);
        assert!(text(&output).contains(&prompt));
        assert_eq!(entry.message["text"], prompt);
    }
}
