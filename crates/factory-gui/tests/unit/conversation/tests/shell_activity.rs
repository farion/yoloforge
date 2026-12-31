#[test]
fn shell_tool_line_follows_reported_input_and_status() {
    let ctx = egui::Context::default();
    let render = |tool: &Value| {
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| tool_row(ui, tool));
        });
        frame
            .shapes
            .into_iter()
            .filter_map(|shape| match shape.shape {
                egui::Shape::Text(text) => Some(text.galley.job.text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    for alias in ["shell", "bash"] {
        let mut tool = json!({"type":"tool","id":"call","name":alias,
            "state":{"status":"streaming","input":"{\"command\":\"cargo"}});
        let texts = render(&tool);
        assert!(
            texts
                .iter()
                .any(|text| text == "$ Shell · Befehl wird geschrieben …"),
            "{texts:?}"
        );
        assert!(
            texts.iter().any(|text| text == "{\"command\":\"cargo"),
            "{texts:?}"
        );

        tool["state"] =
            json!({"status":"running","input":{"description":"Check build","command":" "}});
        let texts = render(&tool);
        assert!(
            texts
                .iter()
                .any(|text| text == "$ Shell · läuft – kein Befehl übermittelt"),
            "{texts:?}"
        );
        assert!(
            texts.iter().any(|text| text == "description: Check build"),
            "{texts:?}"
        );
        assert!(!texts.iter().any(|text| text == "$ · läuft"));

        tool["state"]["input"]["command"] = json!("cargo check");
        let texts = render(&tool);
        assert!(
            texts
                .iter()
                .any(|text| text == "$ Shell · cargo check · läuft"),
            "{texts:?}"
        );
        assert!(!texts
            .iter()
            .any(|text| text.contains("kein Befehl") || text.contains("wird geschrieben")));
    }
    for (status, label) in [
        ("running", "läuft"),
        ("completed", "abgeschlossen"),
        ("paused", "paused"),
    ] {
        let tool = json!({"type":"tool","name":" ","state":{"status":status,"input":{"command":"cargo check"}}});
        let texts = render(&tool);
        let expected = format!("$ Tool-Aufruf ohne Namen · {label}");
        assert!(texts.contains(&expected), "{texts:?}");
    }
}

#[test]
fn background_shell_lifetime_merges_results_and_keeps_animation_across_agent_turns() {
    let command = CommandId::new();
    let other = CommandId::new();
    let row = |command, sequence, message| {
        TranscriptRow::Message(
            command,
            Arc::new(ArchivedMessage {
                sequence,
                sample_revision: 1,
                captured_unix_ms: sequence,
                message,
            }),
        )
    };
    let launch = |id| {
        json!({"id":id,"type":"assistant","content":[
        {"type":"tool","callId":id,"name":"shell","state":{"status":"completed",
            "input":{"command":"cargo check","background":true},
            "output":"Command moved to the background (shell ID: sh_test).\nPID: 123\nOutput is streaming to: task.out"}}]})
    };
    let result = |id, state| {
        json!({"id":id,"type":"synthetic","text":format!(
        "<background-result kind=\"shell\" state=\"{state}\" command=\"cargo check\">\nFinal background output\n</background-result>")})
    };
    let mut rows = vec![
        row(command, 1, launch("launch")),
        row(command, 2, json!({"type":"idle","outcome":"succeeded"})),
        row(other, 3, result("unrelated", "completed")),
    ];
    let original = match &rows[0] {
        TranscriptRow::Message(_, entry) => entry.message.clone(),
        _ => unreachable!(),
    };
    let display = display_rows(&rows, false);
    let DisplayRow::Activity(items) = &display[0] else {
        panic!("launch");
    };
    assert!(
        items[0].running(),
        "A background process outlives its assistant turn"
    );
    let ctx = egui::Context::default();
    ctx.data_mut(|data| data.insert_temp(items[0].expansion_key(), true));
    let frame = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            activity_group(ui, items);
        });
    });
    assert!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Rect(rect) if design::WORK_INDICATOR_COLORS.contains(&rect.fill))));
    assert!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Text(text) if text.galley.text() == egui_phosphor::regular::STACK)));
    rows.push(row(command, 4, result("result", "failed")));
    let display = display_rows(&rows, false);
    let all: Vec<_> = display
        .iter()
        .filter_map(|row| match row {
            DisplayRow::Activity(items) => Some(items.iter()),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(
        all.len(),
        2,
        "one launch/result row, plus the unrelated execution's result"
    );
    assert!(!all[0].running());
    assert_eq!(tool_status(all[0].background_result.unwrap()), "failed");
    let DisplayRow::Activity(items) = &display[0] else {
        panic!("launch");
    };
    assert_eq!(activity_summary(items), crate::tr!("1 Befehl"));
    let TranscriptRow::Message(_, entry) = &rows[0] else {
        unreachable!()
    };
    assert_eq!(
        entry.message, original,
        "projection preserves all native data"
    );
    let boundaries = BTreeSet::from([1, 2, 3]);
    let separated = display_rows_with_execution_boundaries(&rows, false, None, &boundaries);
    let DisplayRow::Activity(items) = &separated[0] else {
        panic!("launch survives external document facts")
    };
    assert!(!items[0].running());
    assert_eq!(
        tool_status(items[0].background_result.unwrap()),
        "failed",
        "Factory boundaries must not reset shared background-shell matching"
    );
}

#[test]
fn escape_closes_tool_dialog_without_interrupting_the_underlying_chat() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.commands[0].state = factory_core::CommandState::Accepted;
    let command = snapshot.commands[0].id;
    app.open_session(app.settings.project.unwrap(), command);
    let entry = Arc::new(ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":"tool","type":"assistant","content":[{
            "type":"tool","callId":"call","name":"shell","state":{"status":"running",
                "input":{"command":"check"},"output":"live output"}}]}),
    });
    let selection = ToolSelection::new(
        command,
        &entry,
        Some(0),
        archived_tool(&entry, 0).unwrap(),
        false,
    );
    let rows = vec![TranscriptRow::Message(command, entry)];
    let ctx = egui::Context::default();
    let editor = egui::Id::new("underlying-composer");
    crate::session_interrupt::register_editor(
        &ctx,
        command,
        editor,
        egui::LayerId::background(),
        ctx.content_rect(),
    );
    ctx.memory_mut(|m| m.request_focus(editor));
    ctx.data_mut(|d| d.insert_temp(tool_dialog_id(), selection));
    let draw = |app: &mut App, events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(1000.0, 900.0), events),
            |ctx| {
                crate::session_interrupt::input(ctx, app);
                show_tool_dialog(ctx, &rows, true);
            },
        )
    };
    draw(&mut app, vec![]);
    assert!(ctx
        .data(|d| d.get_temp::<ToolSelection>(tool_dialog_id()))
        .is_some());
    draw(
        &mut app,
        crate::native::enter_key_events(
            sdl3::keyboard::Keycode::Escape,
            sdl3::keyboard::Mod::NOMOD,
            false,
        ),
    );
    assert!(ctx
        .data(|d| d.get_temp::<ToolSelection>(tool_dialog_id()))
        .is_none());
    assert!(!crate::session_interrupt::hint(&ctx));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn background_shell_dialog_contains_launch_task_and_result_in_one_selection() {
    let command = CommandId::new();
    let entry = Arc::new(ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":"launch","type":"assistant","content":[{
            "type":"tool","callId":"bg","name":"shell","state":{"status":"completed",
                "input":{"command":"check"},
                "output":"Command moved to the background (shell ID: sh_dialog).\nPID: 123"}}]}),
    });
    let selection = ToolSelection::new(
        command,
        &entry,
        Some(0),
        archived_tool(&entry, 0).unwrap(),
        false,
    );
    let mut rows = vec![TranscriptRow::Message(command, entry)];
    let ctx = egui::Context::default();
    ctx.data_mut(|data| data.insert_temp(tool_dialog_id(), selection));
    let draw = |rows: &[TranscriptRow]| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(1000.0, 900.0), vec![]),
            |ctx| show_tool_dialog(ctx, rows, true),
        )
    };
    draw(&rows);
    rows.push(TranscriptRow::Message(command, Arc::new(ArchivedMessage {
        sequence: 2, sample_revision: 1, captured_unix_ms: 2,
        message: json!({"type":"synthetic","text":"<background-result kind=\"shell\" command=\"check\">\nTask finished successfully\n</background-result>"}),
    })));
    let frame = draw(&rows);
    let text = crate::tests::frame_text(&frame);
    let text = text.join("\n");
    assert!(text.contains("sh_dialog"), "{text}");
    assert!(text.contains("Task finished successfully"), "{text}");
    assert!(text.contains(crate::tr!("Background-Task")), "{text}");
    assert_eq!(display_rows(&rows, false).len(), 1);
}

#[test]
fn background_shell_repeated_commands_settle_one_process_at_a_time() {
    let command = CommandId::new();
    let row = |sequence, message| {
        TranscriptRow::Message(
            command,
            Arc::new(ArchivedMessage {
                sequence,
                sample_revision: 1,
                captured_unix_ms: sequence,
                message,
            }),
        )
    };
    let launch = |id| {
        json!({"id":id,"type":"assistant","content":[{"type":"tool","name":"shell",
        "state":{"status":"completed","input":{"command":"test"},
            "output":"Command moved to the background (shell ID: sh_test)."}}]})
    };
    let rows = [
        row(1, launch("one")),
        row(2, launch("two")),
        row(
            3,
            json!({"type":"synthetic","text":"<background-result kind=\"shell\" command=\"test\">\nDone\n</background-result>"}),
        ),
    ];
    let display = display_rows(&rows, false);
    let DisplayRow::Activity(items) = &display[0] else {
        panic!("activity");
    };
    assert_eq!(items.len(), 2);
    assert!(!items[0].running());
    assert!(items[1].running());
    assert_eq!(
        tool_status(items[0].background_result.unwrap()),
        "completed"
    );
    assert!(!background_shell_started(
        &json!({"name":"read","output":"Command moved to the background (shell ID: sh_test)."})
    ));
}

#[test]
fn background_shell_task_ids_match_out_of_order_results_and_content_arrays() {
    let command = CommandId::new();
    let row = |sequence, message| {
        TranscriptRow::Message(
            command,
            Arc::new(ArchivedMessage {
                sequence,
                sample_revision: 1,
                captured_unix_ms: sequence,
                message,
            }),
        )
    };
    let launch = |id| {
        json!({"id":id,"type":"assistant","content":[{"type":"tool","name":"shell",
        "state":{"status":"running","input":{"command":"test"}, "content":[{"type":"text",
            "text":format!("Command moved to the background (shell ID: {id}).")} ]}}]})
    };
    let result = |id, state| {
        json!({"type":"synthetic","text":format!(
        "<background-result kind=\"shell\" id=\"{id}\" state=\"{state}\" command=\"test\">\nOutput\n</background-result>")})
    };
    let rows = [
        row(1, launch("one")),
        row(2, launch("two")),
        row(3, result("unrelated", "completed")),
        row(4, result("two", "failed")),
    ];
    let display = display_rows(&rows, false);
    let DisplayRow::Activity(items) = &display[0] else {
        panic!("activity");
    };
    assert_eq!(items.len(), 3, "the unmatched result stays accessible");
    assert!(items[0].running());
    assert!(!items[1].running());
    assert_eq!(tool_status(items[1].background_result.unwrap()), "failed");
    assert_eq!(tool_status(items[2].value), "completed");
}

#[test]
fn activity_execution_state_settles_missing_history_markers_without_rewriting_native_tools() {
    let command = CommandId::new();
    let rows = [TranscriptRow::Message(
        command,
        Arc::new(ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 0,
            message: json!({"id":"partial-tools","type":"assistant","finish":"tool-calls",
            "content":[{"type":"tool","name":"read","state":{"status":"running","input":{"path":"test"}}}]}),
        }),
    )];
    let mut snapshot: factory_protocol::Snapshot = serde_json::from_value(json!({
        "protocol_version":factory_protocol::PROTOCOL_VERSION,"server_version":"test","boot_id":factory_core::BootId::new(),
        "revision":0,"runners":[],"commands":[{
            "id":command,"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
        }]
    })).unwrap();
    let original = match &rows[0] {
        TranscriptRow::Message(_, entry) => entry.message.clone(),
        _ => unreachable!(),
    };
    for state in [
        CommandState::Accepted,
        CommandState::Succeeded,
        CommandState::Failed,
    ] {
        snapshot.commands[0].state = state;
        let display = display_rows_with_execution(&rows, false, Some(&snapshot));
        let DisplayRow::Activity(items) = &display[0] else {
            panic!("Native tool remains visible");
        };
        assert_eq!(items[0].running(), state == CommandState::Accepted);
        let ctx = egui::Context::default();
        ctx.data_mut(|data| data.insert_temp(items[0].expansion_key(), true));
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                activity_group(ui, items);
            });
        });
        let animated = frame.shapes.iter().any(|shape| {
            matches!(&shape.shape,
            egui::Shape::Rect(rect) if design::WORK_INDICATOR_COLORS.contains(&rect.fill))
        });
        assert_eq!(
            animated,
            state == CommandState::Accepted,
            "Expanded tools use the same execution state"
        );
    }
    let TranscriptRow::Message(_, entry) = &rows[0] else {
        unreachable!()
    };
    assert_eq!(entry.message, original);
}

#[test]
fn a_new_user_turn_closes_unmarked_historical_activity() {
    let command = CommandId::new();
    let row = |sequence, message| {
        TranscriptRow::Message(
            command,
            Arc::new(ArchivedMessage {
                sequence,
                sample_revision: 1,
                captured_unix_ms: sequence,
                message,
            }),
        )
    };
    let tool = |id| {
        json!({"id":id,"type":"assistant","content":[
        {"type":"tool","name":"read","state":{"status":"running","input":{"path":"test"}}}]})
    };
    let rows = [
        row(1, tool("old")),
        row(2, json!({"id":"next","type":"user","text":"Continue"})),
        row(3, tool("new")),
    ];
    let states = display_rows(&rows, false)
        .iter()
        .filter_map(|row| {
            if let DisplayRow::Activity(items) = row {
                Some(items.iter().any(Activity::running))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(states, [false, true]);
}

#[test]
fn activity_spinner_follows_its_turn_across_groups_and_new_turns() {
    let command = CommandId::new();
    let other = CommandId::new();
    let row = |command, sequence, message| {
        TranscriptRow::Message(
            command,
            Arc::new(ArchivedMessage {
                sequence,
                sample_revision: 1,
                captured_unix_ms: sequence,
                message,
            }),
        )
    };
    let tool = |id, status| {
        json!({"id":id,"type":"assistant","finish":"tool-calls",
        "time":{"created":1,"completed":2},"content":[
            {"type":"tool","name":"read","state":{"status":status,"input":{"path":"test"}}}
        ]})
    };
    for outcome in ["succeeded", "failed", "interrupted"] {
        for folded in [false, true] {
            let marker = json!({"id":"idle","type":"idle","outcome":outcome,"time":{"created":5}});
            let mut rows = vec![
                row(command, 1, tool("first", "running")),
                row(
                    command,
                    2,
                    json!({"id":"prose","type":"assistant","text":"Continuing"}),
                ),
                row(command, 3, tool("second", "streaming")),
            ];
            let states = |rows: &[TranscriptRow]| {
                display_rows(rows, false)
                    .iter()
                    .filter_map(|row| {
                        if let DisplayRow::Activity(items) = row {
                            Some(items.iter().any(Activity::running))
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                states(&rows),
                [true, true],
                "Completed tool-call steps are not completed turns"
            );
            let final_message = if folded {
                json!({"id":"final","type":"assistant","text":"Done","_factory_turn_marker":marker})
            } else {
                marker
            };
            rows.push(row(command, 4, final_message));
            assert_eq!(states(&rows), [false, false]);
            rows.push(row(
                command,
                5,
                json!({"id":"next-user","type":"user","text":"Next"}),
            ));
            rows.push(row(command, 6, tool("next-tool", "running")));
            // A terminal event for another execution must not stop this tool.
            rows.push(row(
                other,
                7,
                json!({"id":"other-idle","type":"idle","outcome":"succeeded"}),
            ));
            assert_eq!(states(&rows), [false, false, true]);
            let ctx = egui::Context::default();
            let display = display_rows(&rows, false);
            let frame = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for item in &display {
                        if let DisplayRow::Activity(items) = item {
                            activity_group(ui, items);
                        }
                    }
                });
            });
            assert_eq!(
                frame
                    .shapes
                    .iter()
                    .filter(|shape| matches!(&shape.shape,
                egui::Shape::Rect(rect) if design::WORK_INDICATOR_COLORS.contains(&rect.fill)))
                    .count(),
                6,
                "Only the new turn paints a spinner"
            );
            let TranscriptRow::Message(_, original) = &rows[0] else {
                unreachable!()
            };
            assert_eq!(original.message["content"][0]["state"]["status"], "running");
        }
    }
}

#[test]
fn activity_turn_completion_requires_a_terminal_marker_or_final_step() {
    assert!(activity_turn_complete(
        &json!({"type":"assistant","text":"Done",
        "time":{"created":1,"completed":2}})
    ));
    for finish in ["stop", "length", "content-filter", "error"] {
        assert!(activity_turn_complete(
            &json!({"type":"assistant","finish":finish,
            "time":{"completed":2}})
        ));
        assert!(!activity_turn_complete(
            &json!({"type":"assistant","finish":finish})
        ));
    }
    for message in [
        json!({"type":"assistant","finish":"tool-calls","time":{"completed":2}}),
        json!({"type":"assistant","time":{"completed":2}}),
        json!({"type":"assistant","retry":{"attempt":1}}),
        json!({"type":"idle","outcome":"future"}),
        json!({"type":"user","finish":"stop","time":{"completed":2}}),
    ] {
        assert!(!activity_turn_complete(&message), "{message}");
    }
}
