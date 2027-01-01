use super::*;

fn page(cursor: u64, source: &str, text: &str) -> CliPage {
    CliPage {
        cursor,
        lines: vec![Line {
            source: source.into(),
            text: text.into(),
            at_ms: 123,
        }],
        truncated: false,
    }
}

fn copied(source: &str, text: &str) -> String {
    let timestamp = crate::model::timestamp(123);
    text.split('\n')
        .map(|line| format!("{timestamp} [{source}] {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn preview_shows_last_three_nonempty_lines_and_copy_keeps_original_output() {
    let mut state = State::default();
    state.append(page(7, "Desktop", "first\n\nsecond\n  \nthird\nfourth"));
    assert_eq!(state.cursor, 7);
    assert_eq!(
        state
            .preview()
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>(),
        vec!["second", "third", "fourth"]
    );
    assert_eq!(
        state.copy_text(),
        copied("Desktop", "first\n\nsecond\n  \nthird\nfourth")
    );
    state.append(page(9, "Linux", "git fetch"));
    state.source = Some("Linux".into());
    assert_eq!(state.preview().len(), 1);
    assert_eq!(state.copy_text(), copied("Linux", "git fetch"));
    state.source = Some("Desktop".into());
    assert_eq!(state.preview()[2].text, "fourth");
    assert_eq!(state.cursor, 9);
}

#[test]
fn large_outputs_keep_bounded_recent_history_and_visible_truncation() {
    let mut state = State::default();
    for cursor in 1..=MAX_LINES + 1 {
        state.append(page(cursor as u64, "Linux", &cursor.to_string()));
    }
    assert_eq!(state.lines.len(), MAX_LINES);
    assert_eq!(state.lines.front().unwrap().text, "2");
    assert!(state.truncated);
    state.append(page(9000, "Desktop", &"x".repeat(MAX_BYTES)));
    assert!(state.bytes <= MAX_BYTES);
    state.append(page(9001, "Desktop", "newest output"));
    assert_eq!(state.preview()[0].text, "newest output");
}

#[test]
fn closing_cli_preserves_cursor_and_filter_without_status_requests() {
    let (mut app, project) = crate::tests::project_fixture();
    app.settings.page = crate::model::Page::Synchronization;
    poll(&mut app);
    app.sync_cli.append(page(71, "Linux", "running"));
    app.sync_cli.source = Some("Linux".into());
    app.settings.sync_live_cli = true;
    poll(&mut app);
    app.settings.sync_live_cli = false;
    poll(&mut app);
    assert!(app.sync_cli.reader.is_none());
    assert_eq!(app.sync_cli.cursor, 71);
    assert_eq!(app.sync_cli.source.as_deref(), Some("Linux"));
    assert_eq!(
        app.sync_cli.scope.as_ref().map(|(_, id)| *id),
        Some(project)
    );
    app.settings.project = Some(ProjectId::new());
    poll(&mut app);
    assert_eq!(app.sync_cli.cursor, 0);
    assert!(app.sync_cli.lines.is_empty());
}

#[test]
fn live_cli_preference_roundtrips_locally_and_defaults_off() {
    let mut settings = crate::persistence::Settings::default();
    assert!(!settings.sync_live_cli);
    settings.sync_live_cli = true;
    let restored: crate::persistence::Settings =
        serde_json::from_value(serde_json::to_value(settings).unwrap()).unwrap();
    assert!(restored.sync_live_cli);
}

#[test]
fn temporary_disconnect_resumes_cursor_but_new_server_boot_restarts_journal() {
    let (mut app, _) = crate::tests::project_fixture();
    poll(&mut app);
    app.sync_cli.append(page(71, "Linux", "last output"));
    let snapshot = app.snapshot.take();
    app.online = false;
    poll(&mut app);
    assert_eq!(app.sync_cli.cursor, 71);
    app.snapshot = snapshot;
    app.online = true;
    app.backend.generation += 1;
    poll(&mut app);
    assert_eq!(app.sync_cli.cursor, 71);
    app.fixture_snapshot_mut().boot_id = BootId::new();
    poll(&mut app);
    assert_eq!(app.sync_cli.cursor, 0);
}

fn render(app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
    let ctx = app.backend.context().clone();
    let mut input = crate::tests::frame_input(egui::vec2(900.0, 700.0), events);
    input.time = Some(ctx.input(|input| input.time) + 0.1);
    ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    header_toggle(ui, app);
                });
            });
            show(ui, app);
        });
    })
}

fn label_center(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
    output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => {
                Some(text.pos + text.galley.size() * 0.5)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing label: {label}"))
}

#[test]
fn cli_renders_three_lines_then_expands_and_copies_filtered_output() {
    let (mut app, _) = crate::tests::project_fixture();
    poll(&mut app);
    app.settings.sync_live_cli = true;
    app.sync_cli
        .append(page(8, "Linux", "one\ntwo\nthree\nfour"));
    app.sync_cli.append(page(9, "Desktop", "desktop output"));
    app.sync_cli.source = Some("Linux".into());
    let output = render(&mut app, vec![]);
    let text = crate::tests::frame_text(&output);
    for line in ["[Linux] two", "[Linux] three", "[Linux] four"] {
        assert!(text.iter().any(|text| text == line));
    }
    assert!(!text.iter().any(|text| text.contains("one")));
    assert!(!text.iter().any(|text| text.contains("desktop output")));
    let expand = label_center(&output, crate::tr!("Ausgabe aufklappen"));
    render(&mut app, crate::tests::click_events(expand));
    assert!(app.sync_cli.expanded);
    let output = render(&mut app, vec![]);
    assert!(crate::tests::frame_text(&output)
        .iter()
        .any(|text| text == &copied("Linux", "one\ntwo\nthree\nfour")));
    let copy = label_center(&output, crate::tr!("Ausgabe kopieren"));
    let output = render(&mut app, crate::tests::click_events(copy));
    assert!(output.platform_output.commands.iter().any(|command| {
        matches!(command, egui::OutputCommand::CopyText(text)
            if text == &copied("Linux", "one\ntwo\nthree\nfour"))
    }));
    let cursor = app.sync_cli.cursor;
    let toggle = app.backend.context().data(|data| {
        data.get_temp::<egui::Rect>(egui::Id::new("test-sync-cli-toggle"))
            .unwrap()
            .center()
    });
    render(&mut app, crate::tests::click_events(toggle));
    assert!(!app.settings.sync_live_cli);
    assert_eq!(app.sync_cli.cursor, cursor);
    assert!(app.sync_cli.reader.is_none());
}

#[test]
fn scrolling_up_pauses_following_while_new_output_keeps_arriving() {
    let (mut app, _) = crate::tests::project_fixture();
    poll(&mut app);
    app.settings.sync_live_cli = true;
    app.sync_cli.expanded = true;
    let text = (0..100)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    app.sync_cli.append(page(100, "Linux", &text));
    render(&mut app, vec![]);
    let scroll = |app: &App| {
        app.backend.context().data(|data| {
            data.get_temp::<(egui::Rect, egui::Vec2)>(egui::Id::new("test-sync-cli-scroll"))
                .unwrap()
        })
    };
    let (rect, bottom) = scroll(&app);
    assert!(bottom.y > 500.0);
    render(&mut app, vec![egui::Event::PointerMoved(rect.center())]);
    render(
        &mut app,
        vec![
            egui::Event::PointerMoved(rect.center()),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 300.0),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    // Wheel deltas are smoothed over subsequent egui frames.
    for _ in 0..5 {
        render(&mut app, vec![]);
    }
    let (_, paused) = scroll(&app);
    assert!(
        paused.y < bottom.y,
        "bottom={bottom:?}, paused={paused:?}, rect={rect:?}"
    );
    app.sync_cli.append(page(101, "Linux", "new output"));
    render(&mut app, vec![]);
    let (_, next) = scroll(&app);
    assert!(next.y <= paused.y);
    assert_eq!(app.sync_cli.cursor, 101);
}

#[test]
fn device_filter_changes_display_without_restarting_output_cursor() {
    let (mut app, _) = crate::tests::project_fixture();
    poll(&mut app);
    app.settings.sync_live_cli = true;
    app.sync_cli.append(page(8, "Linux", "linux output"));
    app.sync_cli.append(page(9, "Desktop", "desktop output"));
    let output = render(&mut app, vec![]);
    let selector = label_center(&output, crate::tr!("Alle Geräte"));
    render(&mut app, crate::tests::click_events(selector));
    let menu = render(&mut app, vec![]);
    let desktop = label_center(&menu, "Desktop");
    render(&mut app, crate::tests::click_events(desktop));
    let output = render(&mut app, vec![]);
    assert_eq!(app.sync_cli.source.as_deref(), Some("Desktop"));
    assert_eq!(app.sync_cli.cursor, 9);
    let text = crate::tests::frame_text(&output);
    assert!(text.iter().any(|text| text == "[Desktop] desktop output"));
    assert!(!text.iter().any(|text| text == "[Linux] linux output"));
}

#[test]
fn truncated_journal_accepts_cursor_rewind_and_removes_previous_epoch_output() {
    let mut state = State::default();
    state.append(page(100, "Linux", "old journal"));
    let mut reset = page(3, "Linux", "new journal");
    reset.truncated = true;
    state.append(reset);
    assert_eq!(state.cursor, 3);
    assert_eq!(state.copy_text(), copied("Linux", "new journal"));
    assert!(state.truncated);
    state.append(page(4, "Linux", "next output"));
    assert_eq!(state.cursor, 4);
    assert_eq!(state.lines.len(), 2);
}
