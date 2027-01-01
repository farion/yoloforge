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
        let snapshot = app.fixture_snapshot_mut();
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

#[test]
fn rework_prompt_shows_the_change_and_user_answers_before_the_full_original() {
    let archived = concat!(
        "Continue the latest goal agreed in this OpenCode conversation, even if it differs from the original intent.\n",
        "Chronologische Nutzervorgaben (spätere Korrekturen haben Vorrang):\n",
        r#"[{"user":"Retain current behavior","followup_prompts":["Use the shared control"],"answered_questions":[{"question":{"questions":[{"question":"Which control?"}]},"answer":[["The existing one"]]}],"extra":{"future":"Custom data"}}]"#,
        " Address only the remaining work identified by the text review; do not repeat completed work or external side effects.\n\n",
        "Bind the action to the exact run.\nKeep the rest unchanged."
    );
    let profile = ExecutionProfile {
        test_command: "run project checks".into(),
        ..Default::default()
    };
    let wrapped = factory_core::prompts::implementer_prompt(
        archived,
        &profile,
        embedded_prompt!("implementer/worktree-tag-policy.md"),
    );
    let original = format!(
        "{wrapped}\n{}",
        factory_core::prompts::implementer_handoff(false)
    );
    let mut app = crate::tests::fixture();
    let command = &mut app.fixture_snapshot_mut().commands[0];
    let id = command.id;
    let spec = command.agent_spec.as_mut().unwrap();
    spec.role = "implementer".into();
    spec.manual_turn = false;
    spec.user_prompt = Some(String::new());
    spec.profile = profile;
    let entry = ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":agent_message_id(id), "type":"user",
            "content":[{"type":"text","text":original}]}),
    };
    let ctx = app.backend.context().clone();
    let mut frame = |events| {
        crate::tests::frame_text(&ctx.run(
            crate::tests::frame_input(egui::vec2(1400., 1300.), events),
            |ctx| {
                egui::CentralPanel::default()
                    .show(ctx, |ui| {
                        message(ui, &mut app, id, &entry, false);
                    })
                    .inner
            },
        ))
    };
    let text = frame(vec![]).join("\n");
    for expected in [
        "Bind the action to the exact run.",
        "Keep the rest unchanged.",
        "Retain current behavior",
        "Use the shared control",
        "Which control?",
        "The existing one",
        "Custom data",
    ] {
        assert_eq!(text.matches(expected).count(), 1, "{text}");
    }
    assert!(text.find("Bind the action").unwrap() < text.find("Retain current").unwrap());
    assert!(!text.contains("Continue the latest goal"));
    assert!(!text.contains("Factory workflow handoff:"));
    assert!(!text.contains("run project checks"));
    assert!(!text.contains("Arbeite ausschließlich"));
    assert!(!text.contains(r#""answered_questions""#));
    let disclosure = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-native-factory-prompt")))
        .unwrap();
    frame(crate::tests::click_events(disclosure.center()));
    assert!(frame(vec![]).join("\n").contains(&original));
}
