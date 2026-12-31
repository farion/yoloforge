#[test]
fn activity_spinner_keeps_the_small_format_in_wider_header_slots() {
    for pixels_per_point in [1.0, 1.5, 2.0] {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(pixels_per_point);
        let mut cells = Vec::new();
        let mut small_side = 0.0;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let glyph = activity_glyph_width(ui, &FontId::monospace(CLI_FONT_SIZE));
                let height = line_height(ui);
                small_side = (glyph / 2.0).min(height / 3.0) * 0.72;
                for width in [glyph, 16.0, 18.0] {
                    let (cell, _) =
                        ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
                    paint_activity_spinner(ui, ui.painter(), cell.min, width, height);
                    cells.push(egui::Rect::from_min_size(
                        cell.min,
                        egui::vec2(width, height),
                    ));
                }
            });
        });
        let squares = output
            .shapes
            .into_iter()
            .filter_map(|shape| match shape.shape {
                egui::Shape::Rect(rect) if design::WORK_INDICATOR_COLORS.contains(&rect.fill) => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(squares.len(), 18);
        let small = &squares[..6];
        assert!((small[0].width() - small_side).abs() < 0.001);
        for (index, group) in squares.chunks_exact(6).enumerate() {
            for (actual, expected) in group.iter().zip(small) {
                assert!(
                    (actual.size() - expected.size()).length() < 0.001,
                    "Header slots must not enlarge the icon"
                );
                let actual_offset = actual.center() - cells[index].center();
                let expected_offset = expected.center() - cells[0].center();
                assert!((actual_offset - expected_offset).length() < 0.001);
                assert!(cells[index].contains_rect(*actual));
            }
        }
    }
}

#[test]
fn activity_spinner_rotates_six_squares_and_stops_when_the_tool_finishes() {
    use serde_json::json;
    let ctx = egui::Context::default();
    let command = CommandId::new();
    let render = |status, time| {
        let rows = [TranscriptRow::Message(
            command,
            Arc::new(ArchivedMessage {
                sequence: 1,
                sample_revision: 1,
                captured_unix_ms: 0,
                message: json!({"id":"tools","type":"assistant","content":[
                    {"type":"tool","name":"bash","state":{"status":status,"input":{"command":"test"}}}
                ]}),
            }),
        )];
        let display = display_rows(&rows, false);
        let DisplayRow::Activity(items) = &display[0] else {
            panic!("expected a collapsed activity group");
        };
        let output = ctx.run(
            egui::RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    activity_group(ui, items);
                });
            },
        );
        output
            .shapes
            .into_iter()
            .filter_map(|shape| match shape.shape {
                egui::Shape::Rect(rect) if design::WORK_INDICATOR_COLORS.contains(&rect.fill) => {
                    Some(rect)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let start = render("running", 0.01);
    let next = render("streaming", 0.11);
    assert_eq!(start.len(), 6);
    assert_eq!(next.len(), 6);
    for (index, rect) in start.iter().enumerate() {
        assert!((rect.rect.width() - rect.rect.height()).abs() < 0.001);
        assert_eq!(
            rect.fill,
            design::WORK_INDICATOR_COLORS[activity_trail_age(0, index)]
        );
        assert_eq!(next[index].rect, rect.rect);
        assert_eq!(
            next[index].fill,
            design::WORK_INDICATOR_COLORS[activity_trail_age(1, index)]
        );
    }
    assert!(start[1].rect.center().x > start[0].rect.center().x);
    assert!(start[2].rect.center().y > start[1].rect.center().y);
    assert!(start[3].rect.center().y > start[2].rect.center().y);
    assert!(start[4].rect.center().x < start[3].rect.center().x);
    assert_eq!(render("running", 0.61)[0].fill, start[0].fill);
    for (i, status) in ["pending", "completed", "error"].into_iter().enumerate() {
        assert!(render(status, 1.0 + i as f64).is_empty());
    }
}

#[test]
fn transcript_answered_question_uses_one_square_block_with_inline_status() {
    let app = crate::tests::fixture();
    let mut entry = app.snapshot.as_ref().unwrap().questions[0].clone();
    entry.state = QuestionState::Answered;
    entry.answer = Some(json!({"app":"cargo run --locked"}));
    entry.external.payload = json!({
        "title":"Getestete App",
        "description":"Wie hast du die GUI gestartet, in der Enter noch eine neue Zeile macht?",
        "fields":[{"key":"app","title":"Getestete App","type":"string"}]
    });
    fn inspect<'a>(
        shape: &'a egui::Shape,
        text: &mut Vec<&'a egui::epaint::TextShape>,
        panels: &mut Vec<&'a egui::epaint::RectShape>,
    ) {
        match shape {
            egui::Shape::Text(s) => text.push(s),
            egui::Shape::Rect(s) if s.fill != Color32::TRANSPARENT => panels.push(s),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    inspect(shape, text, panels);
                }
            }
            _ => {}
        }
    }
    for width in [360.0, 1000.0] {
        let ctx = egui::Context::default();
        let mut available = egui::Rect::NOTHING;
        let output = ctx.run(
            crate::tests::frame_input(egui::vec2(width, 300.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    available = ui.available_rect_before_wrap();
                    question(ui, &entry, None);
                });
            },
        );
        let (mut text, mut panels) = (vec![], vec![]);
        for shape in &output.shapes {
            inspect(&shape.shape, &mut text, &mut panels);
        }
        let find = |needle: &str, color| {
            let mut matches = text.iter().filter(|s| s.galley.job.text == needle);
            let shape = matches.next().unwrap_or_else(|| panic!("Missing {needle}"));
            assert!(matches.next().is_none(), "Duplicate {needle}");
            assert!(
                shape.galley.job.sections.iter().all(|section| {
                    let actual = section.format.color;
                    if actual == Color32::PLACEHOLDER {
                        shape.fallback_color == color
                    } else {
                        actual == color
                    }
                }),
                "Wrong color for {needle}"
            );
            shape.galley.mesh_bounds.translate(shape.pos.to_vec2())
        };
        let heading = find(crate::tr!("Frage"), MUTED);
        let status = find(crate::tr!("Beantwortet"), MUTED);
        let title = find("Getestete App", MUTED);
        let description = find(
            "Wie hast du die GUI gestartet, in der Enter noch eine neue Zeile macht?",
            MUTED,
        );
        let answer = find("cargo run --locked", Color32::WHITE);
        assert!(
            heading.right() < status.left() && heading.y_range().intersects(status.y_range()),
            "Status should be next to the heading: {heading:?}, {status:?}"
        );
        assert!(status.bottom() < title.top() && title.bottom() <= description.top());
        assert!(description.bottom() <= answer.top());
        assert!(!text
            .iter()
            .any(|s| s.galley.job.text == crate::tr!("Antwort")));

        let block = panels
            .iter()
            .find(|s| s.fill == QUESTION_BACKGROUND)
            .unwrap();
        assert_eq!(block.corner_radius, egui::CornerRadius::ZERO);
        assert_eq!(block.rect.left(), available.left());
        assert_eq!(block.rect.right(), available.right());
        assert!([heading, status, title, description, answer]
            .iter()
            .all(|r| block.rect.contains_rect(*r)));
        let inner_panels: Vec<_> = panels
            .iter()
            .filter(|s| block.rect.contains_rect(s.rect))
            .collect();
        assert_eq!(
            inner_panels.len(),
            2,
            "Only the block and its left stripe should be filled"
        );
        let marker = inner_panels
            .iter()
            .find(|s| s.fill == QUESTION_MARKER)
            .unwrap();
        assert_eq!(marker.corner_radius, egui::CornerRadius::ZERO);
        assert_eq!(
            marker.rect,
            egui::Rect::from_min_size(
                block.rect.left_top(),
                egui::vec2(QUESTION_MARKER_WIDTH, block.rect.height())
            )
        );
    }
}

#[test]
fn publication_result_is_a_separate_notice_without_a_date() {
    let mut app = crate::tests::fixture();
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    let at = 1_760_000_000_000;
    let ctx = app.backend.context().clone();
    for (outcome, expected) in [
        (
            PublicationOutcome::Local,
            crate::tr!("In den Projektordner übernommen"),
        ),
        (
            PublicationOutcome::Managed,
            crate::tr!("Auf dem Factory-Basisbranch veröffentlicht"),
        ),
        (
            PublicationOutcome::Blocked,
            crate::tr!("Übernahme blockiert · Details im Log"),
        ),
    ] {
        let entry = ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: at,
            message: json!({"id":format!("factory_publication_{command}"),"type":PUBLICATION_ARCHIVE_TYPE,
                "publication":PublicationNotice {unix_ms: at, outcome},"text":"Not assistant text"}),
        };
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                message(ui, &mut app, command, &entry, false);
            });
        });
        let text = crate::tests::frame_text(&output);
        assert!(text.iter().any(|line| line == expected), "{text:?}");
        assert!(!text.contains(&timestamp(at)), "{text:?}");
        assert!(!text.iter().any(|line| line == "Not assistant text"));
    }
}

#[test]
fn implementer_notice_shows_the_confirmed_merger_target_in_monospace() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut merger = snapshot.commands[0].clone();
    let command = merger.id;
    merger.id = CommandId::new();
    merger.state = CommandState::Succeeded;
    let spec = merger.agent_spec.as_mut().unwrap();
    spec.role = MERGER_ROLE.into();
    spec.prompt = format!("{DIRECT_MERGE_PREFIX}{command}");
    merger.workspace_spec = Some(
        serde_json::from_value(json!({
            "project_id": snapshot.projects[0].id, "branch": "factory/test", "base_branch": "main"
        }))
        .unwrap(),
    );
    let mut agent = merger.agent_progress.clone().unwrap();
    agent.summary = PUBLICATION_CONFIRMED_PREFIX.into();
    merger.result = Some(CommandOutput::Agent { agent });
    snapshot.commands.push(merger);
    let at = 1_760_000_000_000;
    let entry = json!({"id":format!("factory_publication_{command}"),
        "publication":PublicationNotice {unix_ms: at, outcome: PublicationOutcome::NotPublished}});
    let ctx = app.backend.context().clone();
    let output = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            publication_notice(ui, &app, command, &entry);
        });
    });
    assert!(output
        .shapes
        .iter()
        .any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
        if text.galley.job.text == "In `main` gemergt"
            && text.galley.job.sections[0].format.font_id.family == FontFamily::Monospace)));
    let text = crate::tests::frame_text(&output);
    assert!(!text.contains(&timestamp(at)));
}

#[test]
fn successful_result_does_not_repeat_an_archived_answer_with_delayed_finish() {
    let app = crate::tests::fixture();
    let mut command = app.snapshot.as_ref().unwrap().commands[0].clone();
    command.state = CommandState::Succeeded;
    command.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: command.session_id(),
            message_id: agent_message_id(command.id),
            phase: AgentPhase::Succeeded,
            summary: "Hallo, ich bin da.".into(),
        },
    });
    assert!(execution_outcome(&command, &[], false).is_some());
    let mut answer = Arc::new(ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":"reply","type":"assistant","model":{"id":"gpt-6.1-sol"},
            "time":{"created":1000},"content":[{"type":"text","text":"Hallo, ich bin da."}]}),
    });
    assert!(execution_outcome(&command, &[answer.clone()], false).is_none());
    assert!(response_footer(&answer.message, &parts(&answer.message)).is_none());
    Arc::make_mut(&mut answer).message["time"]["completed"] = json!(2000);
    assert_eq!(
        response_footer(&answer.message, &parts(&answer.message)).as_deref(),
        Some("gpt-6.1-sol · 1.0s")
    );
    let idle = Arc::new(ArchivedMessage {
        sequence: 2,
        sample_revision: 2,
        captured_unix_ms: 2,
        message: json!({"id":"idle","type":"idle","time":{"created":2000},"outcome":"succeeded"}),
    });
    let mut entries = vec![(command.id, answer), (command.id, idle)];
    fold_turn_outcomes(&mut entries);
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].1.message["_factory_turn_marker"]["outcome"],
        "succeeded"
    );
}

#[test]
fn response_footer_uses_model_wall_duration_and_generation_rate() {
    let mut message = json!({
        "type":"assistant", "finish":"stop", "model":{"name":"GPT-6.2 Sol Fast","id":"gpt-6.2-sol-fast"},
        "time":{"created":1000,"firstToken":1300,"completed":21300},
        "content":[{"type":"text","text":"Done"}], "tokens":{"output":3566}
    });
    assert_eq!(
        response_footer(&message, &parts(&message)).as_deref(),
        Some("GPT-6.2 Sol Fast · 20.3s · 178.3 tok/s")
    );
    message["time"]["firstToken"] = Value::Null;
    message["time"]["streamed"] = json!(21000);
    assert_eq!(
        response_footer(&message, &parts(&message)).as_deref(),
        Some("GPT-6.2 Sol Fast · 20.3s · 178.3 tok/s")
    );
    message["time"]["streamed"] = json!(22000);
    assert_eq!(
        response_footer(&message, &parts(&message)).as_deref(),
        Some("GPT-6.2 Sol Fast · 20.3s")
    );
    message["finish"] = json!("tool-calls");
    assert_eq!(response_footer(&message, &parts(&message)), None);
    message["finish"] = json!("stop");
    message["time"]["completed"] = Value::Null;
    assert_eq!(response_footer(&message, &parts(&message)), None);
}
