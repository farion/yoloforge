#[test]
fn opencode_long_factory_prompt_keeps_manual_scroll_position() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let root = snapshot.commands[0].id;
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.commands[0].agent_spec.as_mut().unwrap().role = "reviewer".into();
    snapshot.tickets[0].execution_command = Some(root);
    let ticket = snapshot.tickets[0].id;
    app.view_intent_run(ticket, Some(root));
    let prompt = format!(
        "You are the YoloForge Reviewer.\n{}\nEvidence:\n{}",
        "Review the current intent against the supplied report and snapshot.\n".repeat(90),
        serde_json::to_string_pretty(&json!({"latest_implementer_report": {
            "text": "Implemented the current intent.\n".repeat(220),
            "snapshot_diff": "diff --git a/file.rs b/file.rs\n+fn example() {}\n".repeat(80)
        }}))
        .unwrap()
    );
    app.tabs[0].archives.insert(
        root,
        vec![
            Arc::new(ArchivedMessage {
                sequence: 1,
                sample_revision: 1,
                captured_unix_ms: 1,
                message: json!({"id":agent_message_id(root),"type":"user","text":prompt}),
            }),
            Arc::new(ArchivedMessage {
                sequence: 2,
                sample_revision: 1,
                captured_unix_ms: 2,
                message: json!({"id":"review-answer","type":"assistant","text":"Approved"}),
            }),
        ],
    );
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1000.0, 700.0), events);
    for _ in 0..5 {
        let _ = draw(&mut app, vec![]);
    }
    let header = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-native-factory-prompt")))
        .unwrap();
    let _ = draw(&mut app, click_events(header.center()));
    for _ in 0..40 {
        let _ = draw(&mut app, vec![]);
    }
    let (id, pane) = ctx
        .data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll")))
        .unwrap();
    assert!(
        !app.tabs[0].follow,
        "opening a prompt must stop following the transcript tail"
    );
    let opened_offset = egui::scroll_area::State::load(&ctx, id).unwrap().offset.y;
    for _ in 0..5 {
        let _ = draw(&mut app, vec![]);
        assert!(
            (egui::scroll_area::State::load(&ctx, id).unwrap().offset.y - opened_offset).abs()
                < 1.0,
            "opening the prompt must not alternate between the transcript start and end"
        );
    }
    let _ = draw(
        &mut app,
        vec![
            egui::Event::PointerMoved(pane.center()),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -900.0),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    for _ in 0..40 {
        let _ = draw(&mut app, vec![]);
    }
    let offset = egui::scroll_area::State::load(&ctx, id).unwrap().offset.y;
    assert!(offset > 500.0, "long prompt must scroll down, got {offset}");
    for _ in 0..20 {
        let _ = draw(&mut app, vec![]);
        let current = egui::scroll_area::State::load(&ctx, id).unwrap().offset.y;
        assert!(
            (current - offset).abs() < 1.0,
            "reading position jumped: {offset} -> {current}"
        );
    }
    // Read through the entire prompt in both directions, crossing virtual rows.
    for direction in [1.0, -1.0] {
        for _ in 0..12 {
            let before = egui::scroll_area::State::load(&ctx, id).unwrap().offset.y;
            let _ = draw(
                &mut app,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, direction * 300.0),
                    modifiers: egui::Modifiers::NONE,
                }],
            );
            for _ in 0..40 {
                let _ = draw(&mut app, vec![]);
            }
            let after = egui::scroll_area::State::load(&ctx, id).unwrap().offset.y;
            assert!(
                (before - after) * direction >= -1.0,
                "scroll reversed: {before} -> {after}"
            );
        }
    }
}

#[test]
fn opencode_live_growth_above_the_reader_preserves_the_visible_message() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let root = snapshot.commands[0].id;
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.tickets[0].execution_command = Some(root);
    let ticket = snapshot.tickets[0].id;
    app.view_intent_run(ticket, Some(root));
    app.tabs[0].archives.insert(
        root,
        (1..=35)
            .map(|sequence| {
                Arc::new(ArchivedMessage {
                    sequence,
                    sample_revision: 1,
                    captured_unix_ms: sequence,
                    message: json!({"id":format!("m{sequence}"),"type":"assistant",
            "text":format!("message {sequence}\n{}", "body\n".repeat(4))}),
                })
            })
            .collect(),
    );
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1000.0, 700.0), events);
    for _ in 0..6 {
        draw(&mut app, vec![]);
    }
    let (_, viewport) = ctx
        .data(|data| data.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll")))
        .unwrap();
    draw(
        &mut app,
        vec![
            egui::Event::PointerMoved(viewport.center()),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 650.0),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    for _ in 0..40 {
        draw(&mut app, vec![]);
    }
    assert!(!app.tabs[0].follow);
    let positions = || {
        ctx.data(|data| {
            data.get_temp::<Vec<(String, f32)>>(egui::Id::new("test-opencode-row-positions"))
        })
        .unwrap()
    };
    let (text, y) = positions().into_iter().next().expect("visible message");
    let entries = app.tabs[0].archives.get_mut(&root).unwrap();
    let first = Arc::make_mut(&mut entries[0]);
    first.sample_revision += 1;
    first.message["text"] = json!(format!(
        "message 1\n{}",
        "new text above the reader\n".repeat(30)
    ));
    for _ in 0..4 {
        draw(&mut app, vec![]);
    }
    let after = positions()
        .into_iter()
        .find(|(candidate, _)| candidate == &text)
        .expect("same message remains visible")
        .1;
    assert!(
        (after - y).abs() <= 1.0,
        "Live content above moved the visible message: {y} -> {after}"
    );
}

#[test]
fn opencode_transcript_wraps_long_lines_inside_the_intent_tab() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let root = snapshot.commands[0].id;
    snapshot.manual_sessions.push(root);
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.tickets[0].execution_command = Some(root);
    let ticket = snapshot.tickets[0].id;
    app.view_intent_run(ticket, Some(root));
    let token = format!("START{}END", "x".repeat(180));
    let prose = format!("Prose {token}");
    let code = format!(
        "thread 'tests::wraps_long_lines' panicked at {token}\nnote: run with `RUST_BACKTRACE=1`"
    );
    let quoted_code = code.replace('\n', "\n> ");
    let tool = format!("test result: {token}\n{} 261/316", ".".repeat(130));
    let table = format!("| Name | Wert |\n| --- | --- |\n| Entry | {token} |");
    app.tabs[0].follow = false;
    app.tabs[0].show_versions = true;
    app.tabs[0].archives.insert(
        root,
        vec![Arc::new(ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message: json!({"id":"long-lines","type":"assistant","parts":[
                {"type":"text","text":format!("{prose}\n\n> ```text\n> {quoted_code}\n> ```")},
                {"type":"text","text":table},
                {"type":"tool","tool":"bash","input":{"command":"cargo test"},"output":tool},
            ]}),
        })],
    );
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(1360.0, 1080.0), egui::vec2(820.0, 900.0)] {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let render = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.draw_shell(ctx);
                    app.draw_dialog(ctx);
                },
            )
        };
        let _ = render(&mut app, vec![]);
        let (id, pane) = ctx
            .data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll")))
            .unwrap();
        let mut state = egui::scroll_area::State::load(&ctx, id).unwrap();
        state.offset.x = 100.0;
        state.store(&ctx, id);
        let _ = render(
            &mut app,
            vec![
                egui::Event::PointerMoved(pane.center()),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(-100.0, 0.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert_eq!(
            egui::scroll_area::State::load(&ctx, id).unwrap().offset.x,
            0.0
        );
        // The native scroll area clamps the deliberately injected invalid
        // offset after measuring the content; inspect the settled frame.
        let output = render(&mut app, vec![]);
        let (_, pane) = ctx
            .data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll")))
            .unwrap();
        let submit = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", root))))
            .unwrap();
        let background = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if rect.fill.r() == 0
                        && rect.fill.g() == 0
                        && rect.fill.b() == 0
                        && rect.fill.a() > 0
                        && (rect.rect.min - pane.min).length() <= 1.0
                        && rect.rect.expand(1.0).contains_rect(pane) =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("Black transcript background");
        assert!(
            background.expand(1.0).contains_rect(submit),
            "Transcript and prompt actions should share a surface: {background:?}, {submit:?}"
        );
        assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.job.text == tool)));
        for expected in [&prose, &code, &token] {
            let (text, clip) = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if &text.galley.job.text == expected => {
                        Some((text, shape.clip_rect))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Missing text: {expected}"));
            assert!(text.galley.rows.len() > 1, "Expected line wrap: {expected}");
            let rect = text.galley.rect.translate(text.pos.to_vec2());
            assert!(
                rect.left() >= pane.left().max(clip.left()) - 1.0
                    && rect.right() <= pane.right().min(clip.right()) + 1.0,
                "Text {rect:?} outside pane {pane:?} / clip {clip:?}: {expected}"
            );
        }
    }
}

#[test]
fn opencode_shows_the_last_answer_without_a_completion_status() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let command = &mut snapshot.commands[0];
    command.state = CommandState::Succeeded;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    let root = command.id;
    snapshot.manual_sessions.push(root);
    app.open_session(app.settings.project.unwrap(), root);
    app.tabs[0].archives.insert(root, (1..=30).map(|sequence| Arc::new(ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: sequence,
        message: json!({"id":format!("answer-{sequence}"),"type":"assistant","finish":"stop","text":format!("Antwort {sequence}")}),
    })).collect());
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let frame = |app: &mut App| shell_frame(app, egui::vec2(1100.0, 650.0), vec![]);
    for _ in 0..4 {
        let _ = frame(&mut app);
    }
    let output = frame(&mut app);
    let panel = ctx
        .data(|data| {
            data.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-panel", root)))
        })
        .unwrap();
    let (status_bottom, line_height, clip_bottom) = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text)
                if text.galley.job.text == "Antwort 30" && text.pos.x >= panel.left() =>
            {
                let height = text.galley.size().y;
                Some((text.pos.y + height, height, shape.clip_rect.bottom()))
            }
            _ => None,
        })
        .expect("Last answer should be visible at the bottom of the transcript");
    assert!(
        (clip_bottom - panel.top()).abs() <= 1.0,
        "Transcript clip: {clip_bottom}, prompt panel: {panel:?}"
    );
    let gap = panel.top() - status_bottom;
    assert!(
        gap >= line_height + 6.0,
        "Expected room above the prompt, got {gap} pt"
    );
    assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Text(text) if text.galley.job.text == crate::tr!("Abgeschlossen"))));
}

#[test]
fn native_session_archive_renders_tools_revisions_and_long_text_without_execution_controls() {
    let mut app = fixture();
    let s = app.snapshot.clone().unwrap();
    let command = &s.commands[0];
    app.open_session(app.settings.project.unwrap(), command.session_root());
    let message = ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":"msg_test","type":"assistant","text":"Grüße 界\n".repeat(10000),"parts":[{"type":"tool","tool":"read","input":{"path":"README.md"},"output":"Vollständige Ausgabe"}],"error":{"message":"Beispiel"}}),
    };
    app.tabs[0]
        .archives
        .insert(command.id, vec![Arc::new(message)]);
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let output = shell_frame(&mut app, size, vec![]);
        assert!(!output.shapes.is_empty());
    }
    assert!(app.settings.pending.is_empty());
    assert!(app.in_flight.is_empty());
}

#[test]
fn dialog_has_outer_clearance_and_top_right_close_keeps_the_draft() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let mut dialog = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None);
    let id = match &mut dialog {
        Dialog::Task(task) => {
            task.draft.prompt = "Nicht verwerfen".into();
            task.id
        }
        _ => unreachable!(),
    };
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0));
    let mut output = None;
    for _ in 0..4 {
        output = Some(ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                assert!(!dialog.show(ctx, &mut app));
            },
        ));
    }
    let rect = ctx
        .memory(|m| m.area_rect(egui::Id::new(("factory-task", id))))
        .unwrap();
    assert!(rect.left() >= 30.0 && rect.top() >= 30.0, "{rect:?}");
    assert!(
        rect.right() <= screen.right() - 30.0 && rect.bottom() <= screen.bottom() - 30.0,
        "{rect:?}"
    );
    let close_rect = ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-dialog-close-rect")))
        .unwrap();
    assert!(
        rect.contains_rect(close_rect),
        "dialog {rect:?}, close {close_rect:?}"
    );
    assert_dialog_header_ink_alignment(&output.unwrap(), rect, crate::tr!("Neue Aufgabe"));
    let position = close_rect.center();
    let mut closed = false;
    for pressed in [true, false] {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(position),
                    egui::Event::PointerButton {
                        pos: position,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                closed |= dialog.show(ctx, &mut app);
            },
        );
    }
    assert!(closed, "The top-right Phosphor X must close the dialog");
    assert_eq!(app.settings.task_drafts[0].prompt, "Nicht verwerfen");
    assert!(app.settings.pending.is_empty());
}

fn assert_dialog_header_ink_alignment(output: &egui::FullOutput, dialog: egui::Rect, title: &str) {
    let text_shape = |expected: &str| {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text) if text.galley.job.text == expected => Some(text),
                _ => None,
            })
            .unwrap()
    };
    let icon = text_shape(egui_phosphor::regular::X);
    let icon_ink = icon.galley.mesh_bounds.translate(icon.pos.to_vec2());
    let heading = text_shape(title);
    let first_line = &heading.galley.rows[0];
    let baseline = first_line
        .glyphs
        .iter()
        .find(|glyph| !glyph.chr.is_whitespace())
        .unwrap()
        .pos
        .y;
    let title_center =
        heading.pos.y + first_line.pos.y + (first_line.visuals.mesh_bounds.top() + baseline) / 2.0;
    let top = icon_ink.top() - dialog.top();
    let right = dialog.right() - icon_ink.right();
    assert!(
        (top - right).abs() <= 1.0,
        "X padding differs: top {top}, right {right}"
    );
    assert!(
        (right - (crate::design::DIALOG_PADDING as f32 + 1.0)).abs() <= 1.0,
        "The visible X must align with the dialog's content edge: {right}"
    );
    assert!(
        (icon_ink.center().y - title_center).abs() <= 1.0,
        "X must be centered on the first line above the baseline: {icon_ink:?} vs {title_center}"
    );
}

#[test]
fn long_dialogs_keep_their_header_and_outer_margin_inside_a_small_window() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let mut fields = serde_json::Map::new();
    for n in 0..50 {
        fields.insert(
            format!("Feld {n}"),
            json!("Ausführliche Beschreibung\n".repeat(10)),
        );
    }
    let title = "Langer Dialogtitel mit gut erreichbarem Schließen ".repeat(3);
    let mut dialog = Dialog::form(
        &title,
        "Sehr viele Felder müssen innerhalb des Dialogs scrollen.",
        "POST",
        "/v1/projects/setup".into(),
        serde_json::Value::Object(fields),
    );
    let id = if let Dialog::Form(form) = &dialog {
        form.id
    } else {
        unreachable!()
    };
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0));
    let mut output = None;
    for _ in 0..4 {
        output = Some(ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                dialog.show(ctx, &mut app);
            },
        ));
    }
    let rect = ctx
        .memory(|m| m.area_rect(egui::Id::new(("factory-form", id))))
        .unwrap();
    let close = ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-dialog-close-rect")))
        .unwrap();
    assert!(
        rect.left() >= 30.0
            && rect.top() >= 30.0
            && rect.right() <= 790.0
            && rect.bottom() <= 530.0,
        "{rect:?}"
    );
    assert!(rect.contains_rect(close));
    assert_dialog_header_ink_alignment(&output.unwrap(), rect, &title);
    assert!(app.settings.pending.is_empty());
}

#[test]
fn task_dialog_does_not_scroll_when_the_default_form_fits() {
    for size in [
        egui::vec2(938.0, 470.0),
        egui::vec2(820.0, 560.0),
        egui::vec2(1360.0, 900.0),
    ] {
        let mut app = fixture();
        let ctx = app.backend.context().clone();
        let mut dialog = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None);
        let id = if let Dialog::Task(task) = &dialog {
            task.id
        } else {
            unreachable!()
        };
        for _ in 0..6 {
            let output = ctx.run(frame_input(size, vec![]), |ctx| {
                dialog.show(ctx, &mut app);
            });
            assert!(
                !output.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Text(text) if text.galley.job.text == crate::tr!("Verlauf")
                )),
                "New intents have no history section"
            );
        }
        let (viewport, content) = ctx
            .data_mut(|d| {
                d.get_temp::<(egui::Rect, egui::Vec2)>(
                    egui::Id::new(("factory-task", id)).with("test-body-scroll"),
                )
            })
            .unwrap();
        assert!(
            content.y <= viewport.height() + 1.0,
            "Default task form must fit at {size:?}: content {content:?}, viewport {viewport:?}"
        );
        assert!(app.settings.pending.is_empty());
    }
}

#[test]
fn long_task_prompt_uses_the_dialog_scroll_instead_of_a_nested_editor_scroll() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let mut dialog = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None);
    let id = if let Dialog::Task(task) = &mut dialog {
        task.draft.prompt = "Eine weitere Promptzeile\n".repeat(100);
        task.id
    } else {
        unreachable!()
    };
    for _ in 0..4 {
        let _ = ctx.run(frame_input(egui::vec2(820.0, 560.0), vec![]), |ctx| {
            dialog.show(ctx, &mut app);
        });
    }
    let (viewport, content) = ctx
        .data_mut(|d| {
            d.get_temp::<(egui::Rect, egui::Vec2)>(
                egui::Id::new(("factory-task", id)).with("test-body-scroll"),
            )
        })
        .unwrap();
    assert!(
        content.y > viewport.height() * 2.0,
        "The editor must grow into the dialog's single scroll area"
    );
    assert!(app.settings.pending.is_empty());
}

#[test]
fn task_dialog_backdrop_covers_window_edges() {
    for size in [egui::vec2(800.0, 600.0), egui::vec2(2000.0, 1335.0)] {
        let mut app = fixture();
        let ctx = app.backend.context().clone();
        let mut dialog = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        for frame in 0..3 {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    dialog.show(ctx, &mut app);
                },
            );
            // egui's first Area sizing pass is invisible.
            if frame == 0 {
                continue;
            }
            let backdrop = output
                .shapes
                .iter()
                .find(|shape| {
                    matches!(
                        &shape.shape,
                        egui::epaint::Shape::Rect(rect)
                            if rect.rect == screen && rect.fill.r() == 0 && rect.fill.g() == 0
                                && rect.fill.b() == 0 && rect.fill.a() > 0
                    )
                })
                .expect("The modal must paint a full-window backdrop");
            assert!(
                backdrop.clip_rect.contains_rect(screen),
                "The backdrop must not be clipped at the dialog's outer margin: {:?}",
                backdrop.clip_rect
            );
        }
        assert!(app.settings.pending.is_empty());
    }
}

#[test]
fn task_dialog_grows_before_scrolling_and_keeps_actions_below_the_viewport() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let mut dialog = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None);
    let id = if let Dialog::Task(task) = &dialog {
        task.id
    } else {
        unreachable!()
    };
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0));
    let mut previous_height = 0.0;
    let mut previous_submit_bottom: Option<f32> = None;
    for lines in [0, 12, 100] {
        if let Dialog::Task(task) = &mut dialog {
            task.draft.prompt = "Promptzeile\n".repeat(lines);
        }
        for _ in 0..8 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    dialog.show(ctx, &mut app);
                },
            );
        }
        let modal_id = egui::Id::new(("factory-task", id));
        let rect = ctx.memory(|m| m.area_rect(modal_id)).unwrap();
        let (viewport, content) = ctx
            .data_mut(|d| d.get_temp::<(egui::Rect, egui::Vec2)>(modal_id.with("test-body-scroll")))
            .unwrap();
        assert!(
            rect.height() > previous_height + 20.0,
            "Dialog must grow with content: {lines} lines, {rect:?}"
        );
        previous_height = rect.height();
        assert!(
            rect.top() >= 30.0 && rect.bottom() <= screen.bottom() - 30.0,
            "{rect:?}"
        );
        if lines < 100 {
            assert!(
                content.y <= viewport.height() + 1.0,
                "Must use available space before scrolling: {content:?} {viewport:?}"
            );
        } else {
            assert!(content.y > viewport.height());
        }
        let submit = ctx
            .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-action", id, false))))
            .unwrap();
        let draft = ctx
            .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-as-draft", id))))
            .unwrap();
        if let Some(bottom) = previous_submit_bottom {
            assert!(
                (submit.bottom() - bottom).abs() < 1.0,
                "Growing prompts must not move the action row: {lines} lines, {submit:?}"
            );
        }
        previous_submit_bottom = Some(submit.bottom());
        assert!(
            (rect.bottom() - (screen.bottom() - design::DIALOG_OUTER_GAP)).abs() < 1.0,
            "The composer must grow upwards from the bottom margin: {rect:?}"
        );
        assert!(submit.top()>=viewport.bottom() && draft.top()>=viewport.bottom(),"lines {lines}: submit {submit:?}, draft {draft:?}, viewport {viewport:?}, modal {rect:?}");
        assert!(rect.contains_rect(submit) && rect.contains_rect(draft));
        assert!(
            draft.right() < submit.left() && (submit.right() - (rect.right() - 24.0)).abs() < 2.0
        );
    }
    assert!(app.settings.pending.is_empty());
}
#[test]
fn automatic_progress_resolves_stale_intent_attention_without_reading_the_note() {
    let app = fixture();
    let mut snapshot = (*app.snapshot.unwrap()).clone();
    let ticket = snapshot.tickets[0].id;
    let project = snapshot.tickets[0].project_id;
    let command = snapshot.commands[0].id;
    snapshot.intent_problems = vec![IntentProblem {
        ticket_id: ticket,
        command_id: command,
        reason: "Earlier target checkout blocker".into(),
        solution: None,
        mcp: None,
    }];
    for (state, expected) in [
        (TicketState::TargetMainPending, 0),
        (TicketState::IntegrationQueued, 0),
        (TicketState::SnapshotRetry, 0),
        (TicketState::InProgress, 0),
        (TicketState::RecoveryQueued, 1),
        (TicketState::HandoffBlocked, 1),
    ] {
        snapshot.tickets[0].status = state;
        snapshot.tickets[0].routing_note =
            "An arbitrary explanation must not reopen an alert.".into();
        assert_eq!(
            active_intent_problems(&snapshot, project).count(),
            expected,
            "{state:?}"
        );
    }
}
