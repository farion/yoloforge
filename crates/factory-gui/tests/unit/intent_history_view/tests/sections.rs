#[test]
fn late_role_completion_stays_after_the_next_roles_start_without_reordering_native_messages() {
    let (app, _, root) = setup();
    let mut orchestrator = app.tabs[0].intent_history.commands[&root].clone();
    orchestrator.created_unix_ms = 100;
    orchestrator.agent_spec.as_mut().unwrap().role = "orchestrator".into();
    let mut implementer = orchestrator.clone();
    implementer.id = CommandId::new();
    implementer.created_unix_ms = 200;
    implementer.agent_spec.as_mut().unwrap().role.clear();
    let rows = merge_rows(
        vec![
            native(root, "routing", 110),
            native(implementer.id, "implementing", 210),
            native(implementer.id, "answer", 300),
        ],
        vec![
            Row::Section(orchestrator, 0),
            Row::Section(implementer.clone(), 0),
            event(1, 250, root),
        ],
    );
    assert_eq!(
        labels(&rows),
        vec![
            format!("section/{root}"),
            "routing".into(),
            format!("section/{}", implementer.id),
            "implementing".into(),
            "event/1".into(),
            "answer".into()
        ]
    );
}

#[test]
fn run_numbers_include_unopened_sections_and_restart_only_for_a_different_role() {
    let (app, _, root) = setup();
    let mut first = app.tabs[0].intent_history.commands[&root].clone();
    first.created_unix_ms = 100;
    first.agent_spec.as_mut().unwrap().role.clear();
    let mut review = first.clone();
    review.id = CommandId::new();
    review.created_unix_ms = 200;
    review.agent_spec.as_mut().unwrap().role = "reviewer".into();
    let mut second = first.clone();
    second.id = CommandId::new();
    second.created_unix_ms = 300;
    let rows = merge_rows(
        vec![],
        vec![
            Row::Section(second, 0),
            Row::Section(review, 0),
            Row::Section(first, 0),
        ],
    );
    assert!(matches!(&rows[0], Row::Section(_, 1)));
    assert!(matches!(&rows[1], Row::Section(_, 1)));
    assert!(matches!(&rows[2], Row::Section(_, 2)));
}

#[test]
fn section_headers_are_neutral_full_width_dividers_with_wrapping_and_stable_start_times() {
    let (app, _, root) = setup();
    let mut command = app.tabs[0].intent_history.commands[&root].clone();
    command.agent_spec.as_mut().unwrap().role.clear();
    command.state = CommandState::Succeeded;
    let title = sections::label(&command, 2);
    assert!(title.starts_with("Implementer · "));
    assert_eq!(title, format!("Implementer · {} 2", crate::tr!("Lauf")));
    assert!(!title.contains(&timestamp(command.created_unix_ms)));
    command.state = CommandState::Accepted;
    assert_eq!(title, sections::label(&command, 2));
    for width in [180.0, 1360.0] {
        let ctx = egui::Context::default();
        let mut bounds = egui::Rect::NOTHING;
        let mut label = egui::Rect::NOTHING;
        let output = ctx.run(
            crate::tests::frame_input(egui::vec2(width, 500.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    bounds = ui.available_rect_before_wrap();
                    label = sections::show(ui, &command, 2).rect;
                });
            },
        );
        let lines = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::LineSegment { points, stroke }
                    if stroke.color == design::SEPARATOR_COLOR =>
                {
                    Some(*points)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let heading = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(text) if text.galley.job.text.starts_with("Implementer · ") => {
                    Some(text.galley.rect.translate(text.pos.to_vec2()))
                }
                _ => None,
            })
            .expect("visible role heading");
        assert_eq!(lines.len(), 2, "lines on both sides of the role");
        assert_eq!(lines[0][0].x, bounds.left());
        assert_eq!(lines[1][1].x, bounds.right());
        assert!(lines[0][1].x < heading.left());
        assert!(lines[1][0].x > heading.right());
        assert!((lines[0][0].y - heading.center().y).abs() < 1.0);
        assert!(label.right() <= bounds.right() + 1.0);
        if width < 200.0 {
            assert!(label.height() > conversation::CLI_FONT_SIZE * 1.5);
        }
    }
}

#[test]
fn older_roles_keep_visible_boundaries_without_opening_their_native_archives() {
    let (mut app, _, root) = setup();
    let mut newest = app.tabs[0].intent_history.commands[&root].clone();
    newest.created_unix_ms = 400;
    newest.agent_spec.as_mut().unwrap().role = "reviewer".into();
    let mut orchestrator = newest.clone();
    orchestrator.id = CommandId::new();
    orchestrator.created_unix_ms = 100;
    orchestrator.agent_spec.as_mut().unwrap().role = "orchestrator".into();
    let mut implementer = newest.clone();
    implementer.id = CommandId::new();
    implementer.created_unix_ms = 200;
    implementer.agent_spec.as_mut().unwrap().role.clear();
    app.tabs[0].phase_commands.clear();
    app.tabs[0].intent_history.commands = BTreeMap::from([
        (root, newest),
        (orchestrator.id, orchestrator.clone()),
        (implementer.id, implementer.clone()),
    ]);
    app.tabs[0].follow = false;
    let text = draw(&mut app, vec![]);
    let layout = &app.tabs[0].intent_history.layout;
    for command in [&orchestrator, &implementer] {
        assert!(
            layout.contains(&egui::Id::new(("intent-section", command.id))),
            "older metadata must create a boundary even before the archive is loaded"
        );
        assert!(
            !app.tabs[0].loading.contains_key(&command.id),
            "headers must not trigger archive preloading"
        );
    }
    assert!(
        text.iter()
            .any(|text| text == &format!("Implementer · {} 1", crate::tr!("Lauf"))),
        "{text:?}"
    );
    assert!(
        !text
            .iter()
            .any(|text| matches!(text.as_str(), "Abschnitt öffnen" | "Open section")),
        "section boundaries must remain passive, regardless of archive readiness"
    );
}

#[test]
fn implementer_status_events_keep_their_role_when_another_role_has_started() {
    let (app, _, root) = setup();
    let mut command = app.tabs[0].intent_history.commands[&root].clone();
    command.agent_spec.as_mut().unwrap().role.clear();
    let commands = BTreeMap::from([(root, command)]);
    let Row::Event(mut entry) = event(1, 250, root) else {
        unreachable!()
    };
    entry.message = "Bearbeitung abgeschlossen".into();
    assert_eq!(
        sections::event_message(&entry, &commands),
        "Implementer · Bearbeitung abgeschlossen"
    );
    assert_eq!(entry.message, "Bearbeitung abgeschlossen");
    entry.command_id = None;
    assert_eq!(sections::event_message(&entry, &commands), entry.message);
}
