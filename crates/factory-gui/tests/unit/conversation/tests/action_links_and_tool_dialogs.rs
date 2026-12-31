#[test]
fn action_lifecycle_keeps_previous_offers_and_archived_receipts() {
    use super::*;
    use factory_protocol::directs::{Direct, DirectState};
    let mut app = crate::tests::fixture();
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        reference: None,
        release_agent: false,
        id: CommandId::new(),
        project_id: app.settings.project.unwrap(),
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: None,
        selection: None,
        root_command_id: Some(command),
        current_command_id: Some(command),
        preparation_failed: false,
    };
    let current = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0];
    current.state = CommandState::Accepted;
    current.agent_progress = Some(AgentProgress {
        session_id: current.session_id(),
        message_id: agent_message_id(command),
        phase: AgentPhase::Finalizing,
        summary: "Snapshot wird gespeichert".into(),
    });
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .questions
        .clear();
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .directs
        .push(direct.clone());
    assert!(
        crate::directs::status(app.snapshot.as_ref().unwrap(), &direct, true, false, false).working
    );
    app.open_direct(&direct);
    let entry = Arc::new(ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: serde_json::json!({"id":"answer","type":"assistant","finish":"stop",
            "model":{"name":"test-model"},"time":{"created":1000,"completed":2000},
            "text":"Briefing bleibt sichtbar.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)"}),
    });
    let index = app.active_tab - 1;
    app.tabs[index]
        .archives
        .insert(command, vec![entry.clone()]);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                message_content(ui, app, command, &entry, false, None, true, false);
            });
        })
    };
    let texts = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let output = draw(&mut app);
    assert!(texts(&output).contains(crate::tr!("Folge-Intent erstellen …")));
    let text_rect = |needle: &str| {
        output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().contains(needle) => {
                    Some(egui::Rect::from_min_size(t.pos, t.galley.size()))
                }
                _ => None,
            })
            .unwrap()
    };
    let footer = text_rect("test-model");
    let link = text_rect(crate::tr!("Folge-Intent erstellen …"));
    assert!(
        (link.top() - footer.bottom() - footer.height()).abs() < 1.0,
        "exactly one monospace blank line before the action: {footer:?} {link:?}"
    );
    app.tabs[index]
        .archives
        .get_mut(&command)
        .unwrap()
        .push(Arc::new(ArchivedMessage {
            sequence: 2,
            sample_revision: 1,
            captured_unix_ms: 2,
            message: serde_json::json!({"id":"next","type":"user","text":"Weiter"}),
        }));
    let output = draw(&mut app);
    assert!(texts(&output).contains("Briefing bleibt sichtbar."));
    assert!(texts(&output).contains(crate::tr!("Folge-Intent erstellen …")));
    let ticket = factory_core::TicketId::new();
    let key = (app.server.clone(), direct.id, "answer".to_owned());
    crate::directs::confirmed_follow_up(
        &mut app,
        &key,
        &serde_json::json!({"id":ticket,"title":"Fix A"}),
    );
    let restored: Direct = serde_json::from_value(
        serde_json::to_value(&app.snapshot.as_ref().unwrap().directs[0]).unwrap(),
    )
    .unwrap();
    assert_eq!(restored.follow_ups["answer"].ticket_id, ticket);
    assert!(!restored.follow_ups.contains_key("next"));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0] = restored;
    for state in [DirectState::Open, DirectState::Archived] {
        Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0].state = state;
        let output = texts(&draw(&mut app));
        assert!(output.contains(egui_phosphor::regular::CHECK));
        assert!(output.contains(crate::tr!("Folge-Intent erstellt ·")));
        assert!(output.contains("Fix A"));
        assert!(!output.contains(crate::tr!("Folge-Intent erstellen …")));
    }
    Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0]
        .follow_ups
        .clear();
    app.tabs[index].archives.get_mut(&command).unwrap().pop();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0].state = DirectState::Archived;
    let output = draw(&mut app);
    assert!(texts(&output).contains("Briefing bleibt sichtbar."));
    assert!(!texts(&output).contains("Folge-Intent"));
    let mut loaded = app.snapshot.as_ref().unwrap().tickets[0].clone();
    loaded.id = ticket;
    loaded.project_id = direct.project_id;
    loaded.draft = false;
    loaded.execution_command = None;
    app.opening_archived_intent = Some((
        42,
        ticket,
        direct.project_id,
        crate::app::IntentOrigin::Chat(direct.id),
    ));
    app.backend
        .emit_for_test(crate::backend::Event::OpenArchivedIntent(42, Ok(loaded)));
    app.receive();
    assert_eq!(app.tabs[app.active_tab - 1].intent, Some(ticket));
}

#[test]
fn latest_action_message_excludes_previous_turns_and_partial_replies() {
    use super::*;
    let answer = serde_json::json!({"id":"answer","type":"assistant","finish":"stop",
        "text":"Weiter.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)"});
    let user = serde_json::json!({"type":"user","text":"Weiter"});
    let idle = serde_json::json!({"type":"idle"});
    let partial = serde_json::json!({"type":"assistant","text":"Arbeite"});
    assert_eq!(
        latest_action_message([&answer, &idle].into_iter()),
        Some(&answer)
    );
    assert!(latest_action_message([&answer, &user, &idle].into_iter()).is_none());
    assert!(latest_action_message([&answer, &partial].into_iter()).is_none());
    assert_eq!(
        latest_action_message([&user, &answer, &idle].into_iter()),
        Some(&answer)
    );
}

#[test]
fn internal_action_links_never_open_a_browser() {
    use super::*;
    let ctx = egui::Context::default();
    let mut cache = CommonMarkCache::default();
    let mut targets = Vec::new();
    let mut draw = |events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(820.0, 720.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_markdown_links(
                        ui,
                        &mut cache,
                        "[Veraltet](yoloforge://direct/follow-up)",
                        false,
                        &mut |target, _| targets.push(target.to_owned()),
                    );
                });
            },
        )
    };
    let frame = draw(vec![]);
    let pos = frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Veraltet" => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            _ => None,
        })
        .expect("rendered internal link");
    let click = |pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    draw(vec![egui::Event::PointerMoved(pos), click(true)]);
    let clicked = draw(vec![click(false)]);
    assert!(targets.is_empty());
    assert!(!clicked
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::OpenUrl(_))));
}

#[test]
fn worktree_file_link_calls_preview_instead_of_opening_a_browser() {
    use super::*;
    let ctx = egui::Context::default();
    let mut cache = CommonMarkCache::default();
    let mut targets = Vec::new();
    let target = format!("docs/{}/direct-start-latency.md#L4", "nested/".repeat(60));
    let source = format!("[Latenzbericht]({target}) und [Website](https://example.com)");
    let mut draw = |events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(820.0, 720.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    transcript_style(ui);
                    render_markdown_links(ui, &mut cache, &source, false, &mut |target, _| {
                        targets.push(target.to_owned())
                    });
                });
            },
        )
    };
    let frame = draw(vec![]);
    let pos = frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Latenzbericht" => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            _ => None,
        })
        .expect("rendered project link");
    let click = |pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    draw(vec![egui::Event::PointerMoved(pos), click(true)]);
    let clicked = draw(vec![click(false)]);
    assert_eq!(targets, [target]);
    assert!(!clicked
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::OpenUrl(_))));
}

#[test]
fn tool_preview_shares_twenty_lines_across_input_and_output_without_splitting_utf8() {
    use super::*;
    let output = (1..=20)
        .map(|n| format!("output {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut budget = ToolPreview::new(true);
    assert_eq!(budget.take("$ tool\nargument"), Some("$ tool\nargument"));
    let shown = budget.take(&output).unwrap();
    assert_eq!(shown.lines().count(), 18);
    assert!(shown.ends_with("output 18"));
    assert!(budget.cut);
    assert_eq!(budget.take("error"), None);

    let mut exact = ToolPreview::new(true);
    assert_eq!(exact.take(&output), Some(output.as_str()));
    assert!(!exact.cut);
    let mut unicode = ToolPreview::new(true);
    let long = format!("{}é", "x".repeat(4095));
    assert_eq!(unicode.take(&long).unwrap().len(), 4095);
    assert!(unicode.cut);
}

#[test]
fn tool_dialog_tracks_the_selected_call_across_live_revisions_and_reordering() {
    use super::*;
    let command = crate::tests::fixture().snapshot.as_ref().unwrap().commands[0].id;
    let entry = |sequence, parts| {
        Arc::new(ArchivedMessage {
            sequence,
            sample_revision: sequence,
            captured_unix_ms: sequence,
            message: serde_json::json!({"id":"m", "type":"assistant", "content":parts}),
        })
    };
    let original = entry(
        1,
        serde_json::json!([
            {"type":"tool","callId":"selected","name":"shell","state":{"status":"running","output":"start"}},
            {"type":"tool","callId":"neighbor","name":"shell","state":{"status":"running","output":"other"}}
        ]),
    );
    let latest = entry(
        2,
        serde_json::json!([
            {"type":"tool","callId":"neighbor","name":"shell","state":{"status":"running","output":"other"}},
            {"type":"tool","callId":"selected","name":"shell","state":{"status":"completed","output":"final live output"}}
        ]),
    );
    let tool = archived_tool(&original, 0).unwrap();
    let live = ToolSelection::new(command, &original, Some(0), tool, false);
    let archived = ToolSelection::new(command, &original, Some(0), tool, true);
    let rows = [
        TranscriptRow::Message(command, original),
        TranscriptRow::Message(command, latest),
    ];
    assert_eq!(
        tool_output(live.resolve(&rows).unwrap()),
        "final live output"
    );
    assert_eq!(tool_status(live.resolve(&rows).unwrap()), "completed");
    assert_eq!(tool_output(archived.resolve(&rows).unwrap()), "start");
}

#[test]
fn tool_dialog_fills_the_available_space_with_a_black_output_viewport() {
    use super::*;
    for size in [egui::vec2(520.0, 360.0), egui::vec2(1440.0, 1000.0)] {
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.0);
        let command = CommandId::new();
        let entry = Arc::new(ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message: json!({"id":"m","type":"assistant","content":[{
                "type":"tool","callId":"call","name":"example",
                "state":{"status":"completed","output":"short output"}
            }]}),
        });
        let selection = ToolSelection::new(
            command,
            &entry,
            Some(0),
            archived_tool(&entry, 0).unwrap(),
            false,
        );
        let rows = [TranscriptRow::Message(command, entry)];
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        ctx.data_mut(|data| data.insert_temp(tool_dialog_id(), selection));

        let viewport = (0..4)
            .find_map(|_| {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| show_tool_dialog(ctx, &rows, true),
                );
                output
                    .shapes
                    .into_iter()
                    .find_map(|shape| match shape.shape {
                        egui::Shape::Rect(rect) if rect.fill == Color32::BLACK => Some(rect.rect),
                        _ => None,
                    })
            })
            .expect("visible black output viewport");
        let dialog = ctx
            .memory(|memory| memory.area_rect(tool_dialog_id()))
            .expect("dialog bounds");
        let edge_gap = design::DIALOG_OUTER_GAP;
        assert!(
            screen.shrink(edge_gap - 2.0).contains_rect(dialog),
            "{screen:?}: {dialog:?}"
        );
        assert!(
            (dialog.size() - (size - egui::Vec2::splat(2.0 * edge_gap)))
                .abs()
                .max_elem()
                <= 2.0,
            "{screen:?}: {dialog:?}"
        );
        assert!(dialog.contains_rect(viewport), "{dialog:?}: {viewport:?}");
        assert!(
            viewport.height() > design::wide_dialog_content_size(size).y - 60.0,
            "{screen:?}: {viewport:?}"
        );
    }
}

#[test]
fn compact_instructions_open_complete_original_content() {
    for (role, title) in [
        ("system", "Instructions updated: core/mcp-guidance"),
        ("skill", "Loaded crates/factory-gui/AGENTS.md"),
        ("synthetic", "Instructions from: /repo/AGENTS.md"),
    ] {
        let ctx = egui::Context::default();
        let command = CommandId::new();
        let original = format!("{title}\n\nOriginal rules\nlast rule");
        let mut message = json!({"id":"instruction","type":role,"text":original});
        if role != "synthetic" {
            message["name"] = json!(title);
        }
        let entry = Arc::new(ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message,
        });
        let rows = [TranscriptRow::Message(command, entry.clone())];
        let draw = |events, preview| {
            ctx.run(
                crate::tests::frame_input(egui::vec2(820.0, 720.0), events),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        transcript_style(ui);
                        if preview {
                            let before = ui.next_widget_position().y;
                            native_activity(
                                ui,
                                &entry.message,
                                Some(ToolSelection::new(
                                    command,
                                    &entry,
                                    None,
                                    &entry.message,
                                    false,
                                )),
                                TOOL_BACKGROUND,
                            );
                            assert!(ui.next_widget_position().y - before <= line_height(ui) + 9.0);
                        }
                    });
                    show_tool_dialog(ctx, &rows, true);
                },
            )
        };
        let frame = draw(vec![], true);
        let call = frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == title => Some(text),
                _ => None,
            })
            .expect("one instruction row");
        assert_eq!(call.galley.rows.len(), 1);
        assert!(!frame.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.text().contains("last rule"))));
        let pos = call.pos + call.galley.size() * 0.5;
        let click = |pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        draw(vec![egui::Event::PointerMoved(pos), click(true)], true);
        draw(vec![click(false)], true);
        let frame = draw(vec![], false);
        let text = crate::tests::frame_text(&frame);
        assert!(text.join("\n").contains("last rule"));
        let selection = ctx
            .data(|data| data.get_temp::<ToolSelection>(tool_dialog_id()))
            .unwrap();
        assert_eq!(selection.resolve(&rows).unwrap()["text"], original);
    }
}

#[test]
fn compact_patch_tool_rows_show_file_paths_without_patch_bodies() {
    let ctx = egui::Context::default();
    let patch = "*** Begin Patch\r\n*** Update File: src/Grüße.rs\r\n@@\r\n-old\r\n+secret body\r\n*** Move to: src/neu.rs\r\n*** Add File: notes.txt\r\n+secret body\r\n*** Delete File: obsolete.txt\r\n*** End Patch";
    for name in ["patch", "apply_patch"] {
        for status in ["pending", "streaming", "running", "completed", "error"] {
            for input in [
                json!({"patchText":patch, "description":"not the file"}),
                json!(patch),
            ] {
                let part = json!({"name":name,"state":{"status":status,"input":input}});
                let entry = ArchivedMessage {
                    sequence: 1,
                    sample_revision: 1,
                    captured_unix_ms: 1,
                    message: json!({"id":"m","type":"assistant","content":[part.clone()]}),
                };
                let frame = ctx.run(
                    crate::tests::frame_input(egui::vec2(1600.0, 300.0), vec![]),
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            transcript_style(ui);
                            archived_tool_row(ui, &part, CommandId::new(), &entry, Some(0), false);
                        });
                    },
                );
                let text = crate::tests::frame_text(&frame);
                let text = text.join("\n");
                assert!(
                    text.contains(&format!(
                        "{name} src/Grüße.rs, src/neu.rs, notes.txt, obsolete.txt"
                    )),
                    "{text}"
                );
                assert!(!text.contains("secret body"));
                assert!(!text.contains("not the file"));
            }
        }
    }
}

#[test]
fn compact_tool_row_opens_running_call_and_dialog_tracks_live_output() {
    let ctx = egui::Context::default();
    let command = CommandId::new();
    let row = |sequence, status, tail| {
        TranscriptRow::Message(
            command,
            Arc::new(ArchivedMessage {
                sequence,
                sample_revision: sequence,
                captured_unix_ms: sequence,
                message: json!({"id":"m","type":"assistant","content":[{"type":"tool","callId":"call","name":"example",
            "state":{"status":status,"input":{"path":"file","flag":true},
                "output":format!("{}\n{tail}",(1..=25).map(|i|format!("line {i}")).collect::<Vec<_>>().join("\n"))}}]}),
            }),
        )
    };
    let draw = |row: &TranscriptRow, events, show_preview| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(820.0, 720.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if show_preview {
                        let TranscriptRow::Message(_, entry) = row else {
                            unreachable!()
                        };
                        transcript_style(ui);
                        archived_tool_row(
                            ui,
                            archived_tool(entry, 0).unwrap(),
                            command,
                            entry,
                            Some(0),
                            false,
                        );
                    }
                });
                show_tool_dialog(ctx, std::slice::from_ref(row), true);
            },
        )
    };
    let painted = |output: &egui::FullOutput| {
        let text = crate::tests::frame_text(&output);
        text.join("\n")
    };
    let initial = row(1, "running", "old tail");
    let frame = draw(&initial, vec![], true);
    assert!(painted(&frame).contains("example file"));
    assert!(!painted(&frame).contains("line 18"));
    assert!(!painted(&frame).contains("line 19"));
    assert!(!painted(&frame).contains("old tail"));
    let link = frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "example file" => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            _ => None,
        })
        .expect("clickable call row");
    let click = |pressed| egui::Event::PointerButton {
        pos: link,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    draw(
        &initial,
        vec![egui::Event::PointerMoved(link), click(true)],
        true,
    );
    draw(&initial, vec![click(false)], true);
    assert!(painted(&draw(&initial, vec![], false)).contains("old tail"));
    let updated = row(2, "completed", "final tail");
    let text = painted(&draw(&updated, vec![], false));
    assert!(text.contains("final tail"));
    assert!(!text.contains("old tail"));
}
