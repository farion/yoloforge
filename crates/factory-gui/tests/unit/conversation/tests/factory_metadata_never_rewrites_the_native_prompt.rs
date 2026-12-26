#[test]
fn factory_metadata_never_rewrites_the_native_prompt() {
    let app = crate::tests::fixture();
    let mut spec = app.snapshot.as_ref().unwrap().commands[0].agent_spec.clone().unwrap();
    spec.role = "custom-agent".into();
    spec.user_prompt = Some("Bitte prüfen".into());
    spec.prompt = "Factory-Vorspann\n\nBitte prüfen\n\nFactory-Kontext".into();
    assert_native_prompt_visible(&spec.prompt,&spec);

    spec.prompt = "Factory hat den Auftrag neu formuliert.".into();
    assert_native_prompt_visible(&spec.prompt,&spec);

    spec.user_prompt = Some(String::new());
    assert_native_prompt_visible(&spec.prompt,&spec);
    assert_native_prompt_visible("Unveränderte weitere Nachricht",&spec);
}

#[test]
fn prompt_markdown_requires_actual_markup() {
    for text in ["Bitte prüfen.\n\n  Pfad: src/a_b.rs", "#42 und 2 * 3", r"\*wörtlich\*",
        "    eingerückter Klartext", "## Ziel\n\n<details>\nOriginalinhalt\n</details>"] {
        assert!(!is_prompt_markdown(text), "{text}");
    }
    for text in ["## Ziel", "- Eintrag", "1. Eintrag", "**Fett**", "`src/a_b.rs`",
        "```rust\nlet a = 1;\n```", "| A | B |\n| --- | --- |\n| 1 | 2 |"] {
        assert!(is_prompt_markdown(text), "{text}");
    }
}

#[test]
fn archived_and_submitted_prompt_blocks_render_markdown_and_preserve_plain_text() {
    let source = "Projektauftrag\n\n## Ziel\n\n- **Prüfen** mit `cargo test`";
    let literal = "Zeile eins\n  Zeile zwei: #42";
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let id = app.snapshot.as_ref().unwrap().commands[0].id;
    for archived in [false, true] {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                transcript_style(ui);
                for (i, text) in [source, literal].into_iter().enumerate() {
                    ui.push_id(i, |ui| {
                        if archived {
                            let entry = ArchivedMessage { sequence:i as u64 + 1, sample_revision:1, captured_unix_ms:1,
                                message:json!({"type":"user","parts":[{"type":"text","text":text}]}) };
                            message(ui, &mut app, id, &entry, false);
                        } else {
                            SubmittedPrompt::new(text, std::iter::empty()).show(ui, &mut app, BLUE);
                        }
                    });
                }
            });
        });
        let painted = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text()), _ => None,
        }).collect::<Vec<_>>();
        assert!(painted.contains(&literal), "{painted:?}");
        let text = painted.join("\n");
        for expected in ["Projektauftrag", "Ziel", "Prüfen", "cargo test"] {
            assert!(text.contains(expected), "{text}");
        }
        assert!(!text.contains("## Ziel") && !text.contains("**Prüfen**") && !text.contains("`cargo test`"), "{text}");
    }
}

#[test]
fn submitted_prompt_delivery_row_stays_compact_at_every_viewport_height() {
    for size in [egui::vec2(420.0,320.0),egui::vec2(1040.0,900.0)] {
        for actual in ["preparing","queue","steer","interrupting"] {
            let mut app=crate::tests::fixture();
            let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
            let command=snapshot.commands[0].id;
            let request=RequestId::new();
            snapshot.prompt_deliveries=vec![factory_protocol::PromptDeliveryState {
                sequence:1,prompt:"Kurzer Prompt".into(),attachments:vec![],
                command_id:command,prompt_request_id:request,operation_id:request,
                requested:factory_protocol::PromptDelivery::Queue,actual:actual.into(),
                pending:false,interrupt_dispatched:false,error:None,
            }];
            let mut prompt=SubmittedPrompt::new("Kurzer Prompt",std::iter::empty());
            prompt.steering=Some((command,request));
            let ctx=app.backend.context().clone();
            for _ in 0..2 {
                let mut bounds=egui::Rect::NOTHING;
                let mut height=0.0;
                let output=ctx.run(egui::RawInput {
                    screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                    ..Default::default()
                },|ctx| {
                    egui::CentralPanel::default().show(ctx,|ui| {
                        transcript_style(ui);
                        height=line_height(ui);
                        bounds=prompt.show(ui,&mut app,PENDING_PROMPT_MARKER).rect;
                    });
                });
                assert!(bounds.height()<=3.0*height+24.0,"{actual}: {bounds:?}");
                let label=match actual {
                    "interrupting"=>crate::tr!("Unterbrechung angefordert"),
                    "steer"=>crate::tr!("Beim nächsten Schritt"),
                    _=>crate::tr!("Nach Abschluss"),
                };
                let status=output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text()==label =>
                        Some(egui::Rect::from_min_size(text.pos,text.galley.size())),
                    _=>None,
                }).expect("delivery status stays visible");
                assert!(status.top()>=bounds.top() && status.bottom()<=bounds.bottom(),
                    "{actual}: status {status:?}, block {bounds:?}");
                assert!(bounds.bottom()-status.bottom()<=height+4.0,
                    "{actual}: status {status:?}, block {bounds:?}");
            }
        }
    }
}

#[test]
fn empty_user_rows_are_not_conversation_blocks_but_files_and_failures_remain() {
    for value in [json!({"type":"user","text":""}), json!({"role":"user","parts":[]}),
        json!({"type":"user","text":" \n\t","parts":[{"type":"text","text":"  "}]})] {
        assert!(empty_user(&value));
    }
    for value in [json!({"type":"user","parts":[{"type":"file","name":"spec.md"}]}),
        json!({"type":"user","error":{"message":"failed"}}),
        json!({"type":"user","text":"continue"})] {
        assert!(!empty_user(&value));
    }
    for size in [egui::vec2(820.0,560.0),egui::vec2(1360.0,900.0)] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let id = app.snapshot.as_ref().unwrap().commands[0].id;
        let _ = ctx.run(egui::RawInput { screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
            ..Default::default() }, |ctx| { egui::CentralPanel::default().show(ctx, |ui| {
            let entry = ArchivedMessage { sequence:1,sample_revision:1,captured_unix_ms:1,
                message:json!({"type":"user","text":""}) };
            assert_eq!(message(ui,&mut app,id,&entry,false).rect.height(),0.0);
            assert_eq!(SubmittedPrompt::new("",std::iter::empty()).show(ui,&mut app,BLUE).rect.height(),0.0);
        }); });
    }
}

#[test]
fn metadata_prompt_placeholders_cannot_hide_native_messages() {
    let app = crate::tests::fixture();
    let mut spec = app.snapshot.as_ref().unwrap().commands[0].agent_spec.clone().unwrap();
    spec.prompt.clear();
    spec.user_prompt = None;
    spec.factory_handoff = true;
    let text = "continue\n\nFactory workflow handoff:\nInternal workflow instructions.";
    assert_native_prompt_visible(text,&spec);
    spec.manual_turn = true;
    assert_native_prompt_visible(text,&spec);
}

#[test]
fn archived_handoff_parts_fold_only_factory_text_at_both_window_sizes() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut app = crate::tests::fixture();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        let command = &mut snapshot.commands[0];
        let id = command.id;
        let spec = command.agent_spec.as_mut().unwrap();
        spec.factory_handoff = true;
        spec.prompt = "Bitte prüfen".into();
        spec.user_prompt = Some("Bitte prüfen".into());
        let entry = ArchivedMessage { sequence: 1, sample_revision: 1, captured_unix_ms: 1,
            message: json!({"id":agent_message_id(id), "type":"user",
                "parts":[{"type":"text","text":"Bitte prüfen\nFactory workflow handoff:\nHistorical internal instructions"}]}) };
        let ctx = app.backend.context().clone();
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        }, |ctx| { egui::CentralPanel::default().show(ctx, |ui| {
            message(ui, &mut app, id, &entry, false);
        }); });
        let text = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.job.text.as_str()), _ => None,
        }).collect::<Vec<_>>().join("\n");
        assert!(text.contains("Bitte prüfen"), "{text}");
        assert!(text.contains(crate::tr!("Factory Prompt")),"{text}");
        assert!(!text.contains("Historical internal instructions"), "{text}");
    }
}

#[test]
fn historical_runner_handoff_and_user_quotation_are_preserved() {
    let app = crate::tests::fixture();
    let mut spec = app.snapshot.as_ref().unwrap().commands[0].agent_spec.clone().unwrap();
    spec.factory_handoff = true;
    spec.prompt = "Bitte prüfen".into();
    let historic = "Factory workflow handoff:\nInstructions from an older runner.";
    let text = format!("{}\n{historic}", spec.prompt);
    assert_native_prompt_visible(&text,&spec);
    spec.user_prompt = Some(String::new());
    assert_eq!(SubmittedPrompt::from_agent(&spec).text, "Bitte prüfen");
}

#[test]
fn provider_endpoint_failure_has_a_recovery_instruction_without_raw_response() {
    let error = serde_json::json!({"message":"Provider request failed with HTTP 404: 404 page not found"});
    let text = design_error_line(&error);
    assert!(text.contains("continue"));
    assert!(!text.contains("404 page not found"));
}

#[test]
fn factory_handoff_suffix_is_never_removed_from_native_output() {
    let app = crate::tests::fixture();
    let mut spec = app.snapshot.as_ref().unwrap().commands[0].agent_spec.clone().unwrap();
    spec.factory_handoff = true;
    spec.prompt = "Bitte prüfen".into();
    for manual in [false, true] {
        spec.manual_turn = manual;
        let handoff = factory_core::prompts::implementer_handoff(manual);
        let text = format!("{}\n{handoff}", spec.prompt);
        assert_native_prompt_visible(&text,&spec);
    }
    let other = format!("{}\nEin anderer Zusatz", spec.prompt);
    assert_native_prompt_visible(&other,&spec);
}

#[test]
fn user_and_assistant_transcript_rows_use_the_full_available_width() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    let mut widths = Vec::new();
    let _ = ctx.run(egui::RawInput::default(), |ctx| { egui::CentralPanel::default().show(ctx,|ui| {
        ui.set_width(900.0);
        for (sequence,value) in [(1,json!({"id":"u","type":"user","text":"Frage"})),(2,json!({"id":"a","type":"assistant","content":[{"type":"text","text":"Antwort mit **Hervorhebung** und `Code`."}]}))] {
            let available = ui.available_width();
            let response = ui.push_id(sequence, |ui| message(ui,&mut app,command,&ArchivedMessage { sequence,sample_revision:1,captured_unix_ms:1,message:value },false)).inner;
            assert!((response.rect.width()-available).abs()<=2.0,"{:?}, available {available}",response.rect);
            widths.push(response.rect.width());
        }
    }); });
    assert_eq!(widths[0], widths[1]);
    assert!(app.settings.pending.is_empty());
}

#[test]
fn groups_adjacent_activity_across_messages_and_preserves_prose_order() {
    let command = CommandId::new();
    let row = |sequence, message| TranscriptRow::Message(command, std::sync::Arc::new(
        ArchivedMessage { sequence, sample_revision: 1, captured_unix_ms: sequence, message }
    ));
    let rows = [
        row(1, json!({"id":"a","type":"assistant","content":[
            {"type":"text","text":"Before"}, {"type":"tool","name":"read"}
        ]})),
        row(2, json!({"id":"i","type":"skill","name":"skill","text":"Instructions"})),
        row(3, json!({"id":"b","type":"assistant","content":[
            {"type":"tool","name":"bash"}, {"type":"tool","name":"apply_patch"},
            {"type":"text","text":"After"}, {"type":"tool","name":"mcp"}
        ]})),
    ];
    let display = display_rows(&rows, false);
    let [DisplayRow::MessageSlice(_, _, before, false), DisplayRow::Activity(first),
        DisplayRow::MessageSlice(_, _, after, false), DisplayRow::Activity(last)] = display.as_slice()
    else { panic!("Prose should split activity groups"); };
    assert_eq!(*before, 0..1);
    assert_eq!(*after, 2..3);
    assert_eq!(activity_summary(first), "1 Lesezugriff, 1 Befehl, 1 Änderung, 1 Anweisung");
    assert_eq!(activity_summary(last), "1 Tool");
    assert!(display_rows(&rows, true).iter().all(|row| matches!(row, DisplayRow::Original(_))));
}

#[test]
fn synthetic_instruction_messages_join_tools_without_hiding_other_synthetic_messages() {
    let command = CommandId::new();
    let row = |sequence, message| TranscriptRow::Message(command, std::sync::Arc::new(
        ArchivedMessage { sequence, sample_revision: 1, captured_unix_ms: sequence, message }
    ));
    let rows = [
        row(1, json!({"id":"tool","type":"assistant","content":[{"type":"tool","name":"read"}]})),
        row(2, json!({"id":"injected","type":"synthetic","text":"Loaded repository instructions",
            "metadata":{"instruction":{"paths":["/repo/AGENTS.md"]}}})),
        row(3, json!({"id":"prefix","type":"synthetic","text":"Instructions from: /repo/src/AGENTS.md\nRules"})),
        row(4, json!({"id":"result","type":"synthetic","text":"Background job completed"})),
        row(5, json!({"id":"user","type":"user","text":"Instructions from: my message"})),
    ];
    let display = display_rows(&rows, false);
    let [DisplayRow::Activity(items), DisplayRow::Original(_), DisplayRow::Original(_)] = display.as_slice()
    else { panic!("Only instruction messages should join the tool group"); };
    assert_eq!(activity_summary(items), "1 Lesezugriff, 2 Anweisungen");
}

#[test]
fn activity_call_alignment_and_hover_are_text_only() {
    let ctx = egui::Context::default();
    let command = CommandId::new();
    let rows = [TranscriptRow::Message(command, Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 0,
        message: json!({"id":"alignment","type":"assistant","content":[
            {"type":"tool","name":"read","state":{"status":"completed","input":{"path":"file.rs"}}}
        ]}),
    }))];
    let display = display_rows(&rows, false);
    let DisplayRow::Activity(items) = &display[0] else { panic!("Expected tools"); };
    ctx.data_mut(|data| data.insert_temp(items[0].expansion_key(), true));
    let render = |events| {
        let mut left = 0.0;
        let mut indent = 0.0;
        let frame = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                transcript_style(ui);
                left = ui.next_widget_position().x + f32::from(LOG_INSET);
                indent = 2.0 * activity_glyph_width(ui, &FontId::monospace(CLI_FONT_SIZE));
                activity_group(ui, items);
            });
        });
        let texts = frame.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text),
            _ => None,
        }).collect::<Vec<_>>();
        let header = texts.iter().find(|text| text.galley.job.text.starts_with("- ")).unwrap();
        let call = texts.iter().find(|text| text.galley.job.text == "read file.rs").unwrap();
        assert!((header.pos.x - left).abs() < 0.01);
        assert!((call.pos.x - header.pos.x - indent).abs() < 0.01);
        assert!(!frame.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.fill == TOOL_BACKGROUND || rect.fill == design::HOVER_FILL)));
        (call.pos, call.galley.job.sections[0].format.color)
    };
    let (pos, color) = render(vec![]);
    assert_eq!(color, MUTED);
    let (_, color) = render(vec![egui::Event::PointerMoved(pos + egui::vec2(4.0, 4.0))]);
    assert_eq!(color, Color32::WHITE);
}

#[test]
fn activity_group_toggles_tools_and_instructions_across_the_full_row() {
    let ctx = egui::Context::default();
    let command = CommandId::new();
    let row = |sequence, message| TranscriptRow::Message(command, std::sync::Arc::new(
        ArchivedMessage { sequence, sample_revision: 1, captured_unix_ms: sequence, message }
    ));
    let rows = [
        row(1, json!({"id":"tools","type":"assistant","content":[
            {"type":"tool","name":"bash","state":{"status":"completed","input":{"command":"check-first"}}},
            {"type":"tool","name":"bash","state":{"status":"completed","input":{"command":"check-second"}}}
        ]})),
        row(2, json!({"id":"instructions","type":"synthetic","text":"Instructions from: /repo/AGENTS.md\nRepository rules"})),
        row(3, json!({"id":"background","type":"synthetic","content":[{"type":"text","text":
            "<background-result kind=\"shell\" state=\"completed\" command=\"check > report\ncd \"$PWD\"\">\n  Compiling example\n</background-result>"}]})),
    ];
    let render = |rows: &[TranscriptRow], events| {
        let display = display_rows(rows, false);
        let [DisplayRow::Activity(items)] = display.as_slice() else { panic!("Expected one activity group"); };
        let summary = activity_summary(items);
        let mut rect = egui::Rect::NOTHING;
        let frame = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(600.0);
                transcript_style(ui);
                let width = ui.available_width();
                rect = activity_group(ui, items).rect;
                assert_eq!(rect.width(), width);
                assert!(rect.height() >= line_height(ui) + 8.0);
            });
        });
        fn inspect(shape: &egui::epaint::Shape, texts: &mut Vec<String>, blocks: &mut usize) {
            match shape {
                egui::epaint::Shape::Text(text) => texts.push(text.galley.job.text.clone()),
                egui::epaint::Shape::Rect(rect) if rect.fill == TOOL_BACKGROUND => *blocks += 1,
                egui::epaint::Shape::Vec(shapes) => {
                    for shape in shapes { inspect(shape, texts, blocks); }
                }
                _ => {}
            }
        }
        let mut texts = Vec::new();
        let mut blocks = 0;
        for shape in &frame.shapes { inspect(&shape.shape, &mut texts, &mut blocks); }
        let summary_shape = frame.shapes.iter().find_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(text) if text.galley.job.text.ends_with(&summary) => Some(text),
            _ => None,
        }).expect("Expected activity summary");
        assert!(summary_shape.galley.job.sections.iter().all(|section| section.format.color == Color32::PLACEHOLDER));
        assert!(!frame.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::epaint::Shape::Rect(shape) if rect.contains_rect(shape.rect) && shape.fill != Color32::TRANSPARENT
        )), "The activity header should not paint a background");
        (rect, texts, blocks, summary_shape.fallback_color)
    };
    let (rect, texts, blocks, color) = render(&rows, vec![]);
    assert_eq!(color, MUTED);
    assert!(texts.iter().any(|text| text == "+ 3 Befehle, 1 Anweisung"));
    assert!(!texts.iter().any(|text| text.contains("Compiling example")));
    assert!(!texts.iter().any(|text| text.contains("Repository rules")));
    assert_eq!(blocks, 0);
    let edge = egui::pos2(rect.right() - 10.0, rect.center().y);
    let (_, _, _, color) = render(&rows, vec![egui::Event::PointerMoved(edge)]);
    assert_eq!(color, Color32::WHITE);
    let outside = egui::pos2(edge.x, rect.bottom() + 10.0);
    let (_, _, _, color) = render(&rows, vec![egui::Event::PointerMoved(outside)]);
    assert_eq!(color, MUTED);
    render(&rows, vec![egui::Event::PointerMoved(edge)]);
    let click = |pressed| egui::Event::PointerButton {
        pos: edge, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    render(&rows, vec![click(true)]);
    render(&rows, vec![click(false)]);
    let (_, texts, blocks, _) = render(&rows, vec![]);
    assert!(texts.iter().any(|text| text == "- 3 Befehle, 1 Anweisung"));
    assert!(texts.iter().any(|text| text == "bash check-first"));
    assert!(texts.iter().any(|text| text == "bash check-second"));
    assert!(texts.iter().any(|text| text == "Instructions from: /repo/AGENTS.md"));
    assert!(!texts.iter().any(|text| text.contains("Repository rules")));
    assert!(texts.iter().any(|text| text == "shell check > report cd \"$PWD\""));
    assert!(!texts.iter().any(|text| text == "  Compiling example"));
    assert!(!texts.iter().any(|text| text.contains("<background-result")));
    assert_eq!(blocks, 0);
    let mut updated = rows.to_vec();
    updated.push(row(4, json!({"id":"live","type":"assistant","content":[
        {"type":"tool","name":"bash","state":{"status":"completed","input":{"command":"live-update"}}}
    ]})));
    let (_, texts, blocks, _) = render(&updated, vec![]);
    assert!(texts.iter().any(|text| text == "- 4 Befehle, 1 Anweisung"));
    assert!(texts.iter().position(|text| text == "bash check-first").unwrap()
        < texts.iter().position(|text| text == "bash live-update").unwrap());
    assert_eq!(blocks, 0);

    updated.insert(0, row(0, json!({"id":"older","type":"shell","command":"older-tool"})));
    let (_, texts, blocks, _) = render(&updated, vec![]);
    assert!(texts.iter().any(|text| text == "- 5 Befehle, 1 Anweisung"));
    assert_eq!(blocks, 0);

    render(&updated, vec![click(true)]);
    render(&updated, vec![click(false)]);
    let (_, texts, blocks, _) = render(&updated, vec![]);
    assert!(texts.iter().any(|text| text == "+ 5 Befehle, 1 Anweisung"));
    assert_eq!(blocks, 0);
    let (_, texts, blocks, _) = render(&rows, vec![]);
    assert!(texts.iter().any(|text| text == "+ 3 Befehle, 1 Anweisung"));
    assert!(!texts.iter().any(|text| text.contains("Repository rules")));
    assert_eq!(blocks, 0);
}

#[test]
fn shell_tool_line_follows_reported_input_and_status() {
    let ctx = egui::Context::default();
    let render = |tool: &Value| {
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| tool_row(ui, tool));
        });
        frame.shapes.into_iter().filter_map(|shape| match shape.shape {
            egui::Shape::Text(text) => Some(text.galley.job.text.clone()),
            _ => None,
        }).collect::<Vec<_>>()
    };
    for alias in ["shell", "bash"] {
        let mut tool = json!({"type":"tool","id":"call","name":alias,
            "state":{"status":"streaming","input":"{\"command\":\"cargo"}});
        let texts = render(&tool);
        assert!(texts.iter().any(|text| text == "$ Shell · Befehl wird geschrieben …"), "{texts:?}");
        assert!(texts.iter().any(|text| text == "{\"command\":\"cargo"), "{texts:?}");

        tool["state"] = json!({"status":"running","input":{"description":"Check build","command":" "}});
        let texts = render(&tool);
        assert!(texts.iter().any(|text| text == "$ Shell · läuft – kein Befehl übermittelt"), "{texts:?}");
        assert!(texts.iter().any(|text| text == "description: Check build"), "{texts:?}");
        assert!(!texts.iter().any(|text| text == "$ · läuft"));

        tool["state"]["input"]["command"] = json!("cargo check");
        let texts = render(&tool);
        assert!(texts.iter().any(|text| text == "$ Shell · cargo check · läuft"), "{texts:?}");
        assert!(!texts.iter().any(|text| text.contains("kein Befehl") || text.contains("wird geschrieben")));
    }
    for (status, label) in [("running", "läuft"), ("completed", "abgeschlossen"), ("paused", "paused")] {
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
    let row = |command, sequence, message| TranscriptRow::Message(command, Arc::new(
        ArchivedMessage { sequence, sample_revision: 1, captured_unix_ms: sequence, message }));
    let launch = |id| json!({"id":id,"type":"assistant","content":[
        {"type":"tool","callId":id,"name":"shell","state":{"status":"completed",
            "input":{"command":"cargo check","background":true},
            "output":"Command moved to the background (shell ID: sh_test).\nPID: 123\nOutput is streaming to: task.out"}}]});
    let result = |id, state| json!({"id":id,"type":"synthetic","text":format!(
        "<background-result kind=\"shell\" state=\"{state}\" command=\"cargo check\">\nFinal background output\n</background-result>")});
    let mut rows = vec![row(command, 1, launch("launch")),
        row(command, 2, json!({"type":"idle","outcome":"succeeded"})),
        row(other, 3, result("unrelated", "completed"))];
    let original = match &rows[0] { TranscriptRow::Message(_, entry) => entry.message.clone(), _ => unreachable!() };
    let display = display_rows(&rows, false);
    let DisplayRow::Activity(items) = &display[0] else { panic!("launch"); };
    assert!(items[0].running(), "A background process outlives its assistant turn");
    let ctx = egui::Context::default();
    ctx.data_mut(|data| data.insert_temp(items[0].expansion_key(), true));
    let frame = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| { activity_group(ui, items); });
    });
    assert!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Rect(rect) if design::WORK_INDICATOR_COLORS.contains(&rect.fill))));
    assert!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Text(text) if text.galley.text() == egui_phosphor::regular::STACK)));
    rows.push(row(command, 4, result("result", "failed")));
    let display = display_rows(&rows, false);
    let all: Vec<_> = display.iter().filter_map(|row| match row {
        DisplayRow::Activity(items) => Some(items.iter()), _ => None,
    }).flatten().collect();
    assert_eq!(all.len(), 2, "one launch/result row, plus the unrelated execution's result");
    assert!(!all[0].running());
    assert_eq!(tool_status(all[0].background_result.unwrap()), "failed");
    let DisplayRow::Activity(items) = &display[0] else { panic!("launch"); };
    assert_eq!(activity_summary(items), crate::tr!("1 Befehl"));
    let TranscriptRow::Message(_, entry) = &rows[0] else { unreachable!() };
    assert_eq!(entry.message, original, "projection preserves all native data");
    let boundaries=BTreeSet::from([1,2,3]);
    let separated=display_rows_with_execution_boundaries(&rows,false,None,&boundaries);
    let DisplayRow::Activity(items)=&separated[0] else {panic!("launch survives external document facts")};
    assert!(!items[0].running());
    assert_eq!(tool_status(items[0].background_result.unwrap()),"failed",
        "Factory boundaries must not reset shared background-shell matching");
}

#[test]
fn escape_closes_tool_dialog_without_interrupting_the_underlying_chat() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.commands[0].state = factory_core::CommandState::Accepted;
    let command = snapshot.commands[0].id;
    app.open_session(app.settings.project.unwrap(), command);
    let entry = Arc::new(ArchivedMessage { sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: json!({"id":"tool","type":"assistant","content":[{
            "type":"tool","callId":"call","name":"shell","state":{"status":"running",
                "input":{"command":"check"},"output":"live output"}}]}) });
    let selection = ToolSelection::new(command, &entry, Some(0), archived_tool(&entry, 0).unwrap(), false);
    let rows = vec![TranscriptRow::Message(command, entry)];
    let ctx = egui::Context::default();
    let editor = egui::Id::new("underlying-composer");
    crate::session_interrupt::register_editor(&ctx,command,editor,egui::LayerId::background(),ctx.content_rect());
    ctx.memory_mut(|m| m.request_focus(editor));
    ctx.data_mut(|d| d.insert_temp(tool_dialog_id(), selection));
    let draw = |app: &mut App, events| ctx.run(egui::RawInput { events,
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 900.0))),
        ..Default::default()
    }, |ctx| {
        crate::session_interrupt::input(ctx, app);
        show_tool_dialog(ctx, &rows, true);
    });
    draw(&mut app, vec![]);
    assert!(ctx.data(|d| d.get_temp::<ToolSelection>(tool_dialog_id())).is_some());
    draw(&mut app, crate::native::enter_key_events(
        sdl3::keyboard::Keycode::Escape, sdl3::keyboard::Mod::NOMOD, false));
    assert!(ctx.data(|d| d.get_temp::<ToolSelection>(tool_dialog_id())).is_none());
    assert!(!crate::session_interrupt::hint(&ctx));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn background_shell_dialog_contains_launch_task_and_result_in_one_selection() {
    let command = CommandId::new();
    let entry = Arc::new(ArchivedMessage { sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: json!({"id":"launch","type":"assistant","content":[{
            "type":"tool","callId":"bg","name":"shell","state":{"status":"completed",
                "input":{"command":"check"},
                "output":"Command moved to the background (shell ID: sh_dialog).\nPID: 123"}}]}) });
    let selection = ToolSelection::new(command, &entry, Some(0), archived_tool(&entry, 0).unwrap(), false);
    let mut rows = vec![TranscriptRow::Message(command, entry)];
    let ctx = egui::Context::default();
    ctx.data_mut(|data| data.insert_temp(tool_dialog_id(), selection));
    let draw = |rows: &[TranscriptRow]| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 900.0))),
        ..Default::default()
    }, |ctx| show_tool_dialog(ctx, rows, true));
    draw(&rows);
    rows.push(TranscriptRow::Message(command, Arc::new(ArchivedMessage {
        sequence: 2, sample_revision: 1, captured_unix_ms: 2,
        message: json!({"type":"synthetic","text":"<background-result kind=\"shell\" command=\"check\">\nTask finished successfully\n</background-result>"}),
    })));
    let frame = draw(&rows);
    let mut text = Vec::new();
    for shape in &frame.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
    let text = text.join("\n");
    assert!(text.contains("sh_dialog"), "{text}");
    assert!(text.contains("Task finished successfully"), "{text}");
    assert!(text.contains(crate::tr!("Background-Task")), "{text}");
    assert_eq!(display_rows(&rows, false).len(), 1);
}

#[test]
fn background_shell_repeated_commands_settle_one_process_at_a_time() {
    let command = CommandId::new();
    let row = |sequence, message| TranscriptRow::Message(command, Arc::new(
        ArchivedMessage { sequence, sample_revision: 1, captured_unix_ms: sequence, message }));
    let launch = |id| json!({"id":id,"type":"assistant","content":[{"type":"tool","name":"shell",
        "state":{"status":"completed","input":{"command":"test"},
            "output":"Command moved to the background (shell ID: sh_test)."}}]});
    let rows = [row(1, launch("one")), row(2, launch("two")),
        row(3, json!({"type":"synthetic","text":"<background-result kind=\"shell\" command=\"test\">\nDone\n</background-result>"}))];
    let display = display_rows(&rows, false);
    let DisplayRow::Activity(items) = &display[0] else { panic!("activity"); };
    assert_eq!(items.len(), 2);
    assert!(!items[0].running());
    assert!(items[1].running());
    assert_eq!(tool_status(items[0].background_result.unwrap()), "completed");
    assert!(!background_shell_started(&json!({"name":"read","output":"Command moved to the background (shell ID: sh_test)."})));
}

#[test]
fn background_shell_task_ids_match_out_of_order_results_and_content_arrays() {
    let command = CommandId::new();
    let row = |sequence, message| TranscriptRow::Message(command, Arc::new(
        ArchivedMessage { sequence, sample_revision: 1, captured_unix_ms: sequence, message }));
    let launch = |id| json!({"id":id,"type":"assistant","content":[{"type":"tool","name":"shell",
        "state":{"status":"running","input":{"command":"test"}, "content":[{"type":"text",
            "text":format!("Command moved to the background (shell ID: {id}).")} ]}}]});
    let result = |id, state| json!({"type":"synthetic","text":format!(
        "<background-result kind=\"shell\" id=\"{id}\" state=\"{state}\" command=\"test\">\nOutput\n</background-result>")});
    let rows = [row(1, launch("one")), row(2, launch("two")),
        row(3, result("unrelated", "completed")), row(4, result("two", "failed"))];
    let display = display_rows(&rows, false);
    let DisplayRow::Activity(items) = &display[0] else { panic!("activity"); };
    assert_eq!(items.len(), 3, "the unmatched result stays accessible");
    assert!(items[0].running());
    assert!(!items[1].running());
    assert_eq!(tool_status(items[1].background_result.unwrap()), "failed");
    assert_eq!(tool_status(items[2].value), "completed");
}

#[test]
fn activity_execution_state_settles_missing_history_markers_without_rewriting_native_tools() {
    let command = CommandId::new();
    let rows = [TranscriptRow::Message(command, Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 0,
        message: json!({"id":"partial-tools","type":"assistant","finish":"tool-calls",
            "content":[{"type":"tool","name":"bash","state":{"status":"running","input":{"command":"test"}}}]}),
    }))];
    let mut snapshot: factory_protocol::Snapshot = serde_json::from_value(json!({
        "protocol_version":factory_protocol::PROTOCOL_VERSION,"server_version":"test","boot_id":factory_core::BootId::new(),
        "revision":0,"runners":[],"commands":[{
            "id":command,"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
        }]
    })).unwrap();
    let original = match &rows[0] { TranscriptRow::Message(_, entry) => entry.message.clone(), _ => unreachable!() };
    for state in [CommandState::Accepted, CommandState::Succeeded, CommandState::Failed] {
        snapshot.commands[0].state = state;
        let display = display_rows_with_execution(&rows, false, Some(&snapshot));
        let DisplayRow::Activity(items) = &display[0] else { panic!("Native tool remains visible"); };
        assert_eq!(items[0].running(), state == CommandState::Accepted);
        let ctx = egui::Context::default();
        ctx.data_mut(|data| data.insert_temp(items[0].expansion_key(), true));
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| { activity_group(ui, items); });
        });
        let animated = frame.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if design::WORK_INDICATOR_COLORS.contains(&rect.fill)));
        assert_eq!(animated, state == CommandState::Accepted, "Expanded tools use the same execution state");
    }
    let TranscriptRow::Message(_, entry) = &rows[0] else { unreachable!() };
    assert_eq!(entry.message, original);
}

#[test]
fn a_new_user_turn_closes_unmarked_historical_activity() {
    let command = CommandId::new();
    let row = |sequence, message| TranscriptRow::Message(command, Arc::new(
        ArchivedMessage { sequence, sample_revision:1, captured_unix_ms:sequence, message }));
    let tool = |id| json!({"id":id,"type":"assistant","content":[
        {"type":"tool","name":"bash","state":{"status":"running","input":{"command":"test"}}}]});
    let rows = [row(1, tool("old")), row(2, json!({"id":"next","type":"user","text":"Continue"})), row(3, tool("new"))];
    let states = display_rows(&rows, false).iter().filter_map(|row|
        if let DisplayRow::Activity(items) = row { Some(items.iter().any(Activity::running)) } else { None })
        .collect::<Vec<_>>();
    assert_eq!(states, [false, true]);
}

#[test]
fn activity_spinner_follows_its_turn_across_groups_and_new_turns() {
    let command = CommandId::new();
    let other = CommandId::new();
    let row = |command, sequence, message| TranscriptRow::Message(command, Arc::new(
        ArchivedMessage { sequence, sample_revision: 1, captured_unix_ms: sequence, message }
    ));
    let tool = |id, status| json!({"id":id,"type":"assistant","finish":"tool-calls",
        "time":{"created":1,"completed":2},"content":[
            {"type":"tool","name":"bash","state":{"status":status,"input":{"command":"test"}}}
        ]});
    for outcome in ["succeeded", "failed", "interrupted"] {
        for folded in [false, true] {
            let marker = json!({"id":"idle","type":"idle","outcome":outcome,"time":{"created":5}});
            let mut rows = vec![
                row(command, 1, tool("first", "running")),
                row(command, 2, json!({"id":"prose","type":"assistant","text":"Continuing"})),
                row(command, 3, tool("second", "streaming")),
            ];
            let states = |rows: &[TranscriptRow]| display_rows(rows, false).iter().filter_map(|row| {
                if let DisplayRow::Activity(items) = row {
                    Some(items.iter().any(Activity::running))
                } else { None }
            }).collect::<Vec<_>>();
            assert_eq!(states(&rows), [true, true], "Completed tool-call steps are not completed turns");
            let final_message = if folded {
                json!({"id":"final","type":"assistant","text":"Done","_factory_turn_marker":marker})
            } else { marker };
            rows.push(row(command, 4, final_message));
            assert_eq!(states(&rows), [false, false]);
            rows.push(row(command, 5, json!({"id":"next-user","type":"user","text":"Next"})));
            rows.push(row(command, 6, tool("next-tool", "running")));
            // A terminal event for another execution must not stop this tool.
            rows.push(row(other, 7, json!({"id":"other-idle","type":"idle","outcome":"succeeded"})));
            assert_eq!(states(&rows), [false, false, true]);
            let ctx = egui::Context::default();
            let display = display_rows(&rows, false);
            let frame = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for item in &display {
                        if let DisplayRow::Activity(items) = item { activity_group(ui, items); }
                    }
                });
            });
            assert_eq!(frame.shapes.iter().filter(|shape| matches!(&shape.shape,
                egui::Shape::Rect(rect) if design::WORK_INDICATOR_COLORS.contains(&rect.fill))).count(), 6,
                "Only the new turn paints a spinner");
            let TranscriptRow::Message(_, original) = &rows[0] else { unreachable!() };
            assert_eq!(original.message["content"][0]["state"]["status"], "running");
        }
    }
}

#[test]
fn activity_turn_completion_requires_a_terminal_marker_or_final_step() {
    assert!(activity_turn_complete(&json!({"type":"assistant","text":"Done",
        "time":{"created":1,"completed":2}})));
    for finish in ["stop", "length", "content-filter", "error"] {
        assert!(activity_turn_complete(&json!({"type":"assistant","finish":finish,
            "time":{"completed":2}})));
        assert!(!activity_turn_complete(&json!({"type":"assistant","finish":finish})));
    }
    for message in [
        json!({"type":"assistant","finish":"tool-calls","time":{"completed":2}}),
        json!({"type":"assistant","time":{"completed":2}}),
        json!({"type":"assistant","retry":{"attempt":1}}),
        json!({"type":"idle","outcome":"future"}),
        json!({"type":"user","finish":"stop","time":{"completed":2}}),
    ] { assert!(!activity_turn_complete(&message), "{message}"); }
}
