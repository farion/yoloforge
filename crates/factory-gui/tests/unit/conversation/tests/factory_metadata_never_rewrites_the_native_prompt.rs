#[test]
fn factory_metadata_never_rewrites_the_native_prompt() {
    let app = crate::tests::fixture();
    let mut spec = app.snapshot.as_ref().unwrap().commands[0]
        .agent_spec
        .clone()
        .unwrap();
    spec.role = "custom-agent".into();
    spec.user_prompt = Some("Bitte prüfen".into());
    spec.prompt = "Factory-Vorspann\n\nBitte prüfen\n\nFactory-Kontext".into();
    assert_native_prompt_visible(&spec.prompt, &spec);

    spec.prompt = "Factory hat den Auftrag neu formuliert.".into();
    assert_native_prompt_visible(&spec.prompt, &spec);

    spec.user_prompt = Some(String::new());
    assert_native_prompt_visible(&spec.prompt, &spec);
    assert_native_prompt_visible("Unveränderte weitere Nachricht", &spec);
}

#[test]
fn prompt_markdown_requires_actual_markup() {
    for text in [
        "Bitte prüfen.\n\n  Pfad: src/a_b.rs",
        "#42 und 2 * 3",
        r"\*wörtlich\*",
        "    eingerückter Klartext",
        "## Ziel\n\n<details>\nOriginalinhalt\n</details>",
    ] {
        assert!(!is_prompt_markdown(text), "{text}");
    }
    for text in [
        "## Ziel",
        "- Eintrag",
        "1. Eintrag",
        "**Fett**",
        "`src/a_b.rs`",
        "```rust\nlet a = 1;\n```",
        "| A | B |\n| --- | --- |\n| 1 | 2 |",
    ] {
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
        let output = ctx.run(crate::tests::frame_input(egui::vec2(820.0, 560.0), vec![]), |ctx| {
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
        let painted = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(painted.contains(&literal), "{painted:?}");
        let text = painted.join("\n");
        for expected in ["Projektauftrag", "Ziel", "Prüfen", "cargo test"] {
            assert!(text.contains(expected), "{text}");
        }
        assert!(
            !text.contains("## Ziel")
                && !text.contains("**Prüfen**")
                && !text.contains("`cargo test`"),
            "{text}"
        );
    }
}

#[test]
fn submitted_prompt_delivery_row_stays_compact_at_every_viewport_height() {
    for size in [egui::vec2(420.0, 320.0), egui::vec2(1040.0, 900.0)] {
        for actual in ["preparing", "queue", "steer", "interrupting"] {
            let mut app = crate::tests::fixture();
            let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
            let command = snapshot.commands[0].id;
            let request = RequestId::new();
            snapshot.prompt_deliveries = vec![factory_protocol::PromptDeliveryState {
                sequence: 1,
                prompt: "Kurzer Prompt".into(),
                attachments: vec![],
                command_id: command,
                prompt_request_id: request,
                operation_id: request,
                requested: factory_protocol::PromptDelivery::Queue,
                actual: actual.into(),
                pending: false,
                interrupt_dispatched: false,
                error: None,
            }];
            let mut prompt = SubmittedPrompt::new("Kurzer Prompt", std::iter::empty());
            prompt.steering = Some((command, request));
            let ctx = app.backend.context().clone();
            for _ in 0..2 {
                let mut bounds = egui::Rect::NOTHING;
                let mut height = 0.0;
                let output = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        transcript_style(ui);
                        height = line_height(ui);
                        bounds = prompt.show(ui, &mut app, PENDING_PROMPT_MARKER).rect;
                    });
                });
                assert!(
                    bounds.height() <= 3.0 * height + 24.0,
                    "{actual}: {bounds:?}"
                );
                let label = match actual {
                    "interrupting" => crate::tr!("Unterbrechung angefordert"),
                    "steer" => crate::tr!("Beim nächsten Schritt"),
                    _ => crate::tr!("Nach Abschluss"),
                };
                let status = output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.text() == label => {
                            Some(egui::Rect::from_min_size(text.pos, text.galley.size()))
                        }
                        _ => None,
                    })
                    .expect("delivery status stays visible");
                assert!(
                    status.top() >= bounds.top() && status.bottom() <= bounds.bottom(),
                    "{actual}: status {status:?}, block {bounds:?}"
                );
                assert!(
                    bounds.bottom() - status.bottom() <= height + 4.0,
                    "{actual}: status {status:?}, block {bounds:?}"
                );
            }
        }
    }
}

#[test]
fn empty_user_rows_are_not_conversation_blocks_but_files_and_failures_remain() {
    for value in [
        json!({"type":"user","text":""}),
        json!({"role":"user","parts":[]}),
        json!({"type":"user","text":" \n\t","parts":[{"type":"text","text":"  "}]}),
    ] {
        assert!(empty_user(&value));
    }
    for value in [
        json!({"type":"user","parts":[{"type":"file","name":"spec.md"}]}),
        json!({"type":"user","error":{"message":"failed"}}),
        json!({"type":"user","text":"continue"}),
    ] {
        assert!(!empty_user(&value));
    }
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let id = app.snapshot.as_ref().unwrap().commands[0].id;
        let _ = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let entry = ArchivedMessage {
                    sequence: 1,
                    sample_revision: 1,
                    captured_unix_ms: 1,
                    message: json!({"type":"user","text":""}),
                };
                assert_eq!(message(ui, &mut app, id, &entry, false).rect.height(), 0.0);
                assert_eq!(
                    SubmittedPrompt::new("", std::iter::empty())
                        .show(ui, &mut app, BLUE)
                        .rect
                        .height(),
                    0.0
                );
            });
        });
    }
}

#[test]
fn metadata_prompt_placeholders_cannot_hide_native_messages() {
    let app = crate::tests::fixture();
    let mut spec = app.snapshot.as_ref().unwrap().commands[0]
        .agent_spec
        .clone()
        .unwrap();
    spec.prompt.clear();
    spec.user_prompt = None;
    spec.factory_handoff = true;
    let text = "continue\n\nFactory workflow handoff:\nInternal workflow instructions.";
    assert_native_prompt_visible(text, &spec);
    spec.manual_turn = true;
    assert_native_prompt_visible(text, &spec);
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
        let entry = ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message: json!({"id":agent_message_id(id), "type":"user",
                "parts":[{"type":"text","text":"Bitte prüfen\nFactory workflow handoff:\nHistorical internal instructions"}]}),
        };
        let ctx = app.backend.context().clone();
        let output = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                message(ui, &mut app, id, &entry, false);
            });
        });
        let text = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("Bitte prüfen"), "{text}");
        assert!(
            text.contains(crate::tr!("Zusätzliche Anweisungen")),
            "{text}"
        );
        assert!(!text.contains("Historical internal instructions"), "{text}");
    }
}

#[test]
fn historical_runner_handoff_and_user_quotation_are_preserved() {
    let app = crate::tests::fixture();
    let mut spec = app.snapshot.as_ref().unwrap().commands[0]
        .agent_spec
        .clone()
        .unwrap();
    spec.factory_handoff = true;
    spec.prompt = "Bitte prüfen".into();
    let historic = "Factory workflow handoff:\nInstructions from an older runner.";
    let text = format!("{}\n{historic}", spec.prompt);
    assert_native_prompt_visible(&text, &spec);
    spec.user_prompt = Some(String::new());
    assert_eq!(SubmittedPrompt::from_agent(&spec).text, "Bitte prüfen");
}

#[test]
fn provider_endpoint_failure_has_a_recovery_instruction_without_raw_response() {
    let error =
        serde_json::json!({"message":"Provider request failed with HTTP 404: 404 page not found"});
    let text = design_error_line(&error);
    assert!(text.contains("continue"));
    assert!(!text.contains("404 page not found"));
}

#[test]
fn factory_handoff_suffix_is_never_removed_from_native_output() {
    let app = crate::tests::fixture();
    let mut spec = app.snapshot.as_ref().unwrap().commands[0]
        .agent_spec
        .clone()
        .unwrap();
    spec.factory_handoff = true;
    spec.prompt = "Bitte prüfen".into();
    for manual in [false, true] {
        spec.manual_turn = manual;
        let handoff = factory_core::prompts::implementer_handoff(manual);
        let text = format!("{}\n{handoff}", spec.prompt);
        assert_native_prompt_visible(&text, &spec);
    }
    let other = format!("{}\nEin anderer Zusatz", spec.prompt);
    assert_native_prompt_visible(&other, &spec);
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
    let row = |sequence, message| {
        TranscriptRow::Message(
            command,
            std::sync::Arc::new(ArchivedMessage {
                sequence,
                sample_revision: 1,
                captured_unix_ms: sequence,
                message,
            }),
        )
    };
    let rows = [
        row(
            1,
            json!({"id":"a","type":"assistant","content":[
                {"type":"text","text":"Before"}, {"type":"tool","name":"read"}
            ]}),
        ),
        row(
            2,
            json!({"id":"i","type":"skill","name":"skill","text":"Instructions"}),
        ),
        row(
            3,
            json!({"id":"b","type":"assistant","content":[
                {"type":"tool","name":"bash"}, {"type":"tool","name":"apply_patch"},
                {"type":"text","text":"After"}, {"type":"tool","name":"mcp"}
            ]}),
        ),
    ];
    let display = display_rows(&rows, false);
    let [DisplayRow::MessageSlice(_, _, before, false), DisplayRow::Activity(first), DisplayRow::MessageSlice(_, _, after, false), DisplayRow::Activity(last)] =
        display.as_slice()
    else {
        panic!("Prose should split activity groups");
    };
    assert_eq!(*before, 0..1);
    assert_eq!(*after, 2..3);
    assert_eq!(
        activity_summary(first),
        "1 Lesezugriff, 1 Befehl, 1 Änderung, 1 Anweisung"
    );
    assert_eq!(activity_summary(last), "1 Tool");
    assert!(display_rows(&rows, true)
        .iter()
        .all(|row| matches!(row, DisplayRow::Original(_))));
}

#[test]
fn synthetic_instruction_messages_join_tools_without_hiding_other_synthetic_messages() {
    let command = CommandId::new();
    let row = |sequence, message| {
        TranscriptRow::Message(
            command,
            std::sync::Arc::new(ArchivedMessage {
                sequence,
                sample_revision: 1,
                captured_unix_ms: sequence,
                message,
            }),
        )
    };
    let rows = [
        row(
            1,
            json!({"id":"tool","type":"assistant","content":[{"type":"tool","name":"read"}]}),
        ),
        row(
            2,
            json!({"id":"injected","type":"synthetic","text":"Loaded repository instructions",
            "metadata":{"instruction":{"paths":["/repo/AGENTS.md"]}}}),
        ),
        row(
            3,
            json!({"id":"prefix","type":"synthetic","text":"Instructions from: /repo/src/AGENTS.md\nRules"}),
        ),
        row(
            4,
            json!({"id":"result","type":"synthetic","text":"Background job completed"}),
        ),
        row(
            5,
            json!({"id":"user","type":"user","text":"Instructions from: my message"}),
        ),
    ];
    let display = display_rows(&rows, false);
    let [DisplayRow::Activity(items), DisplayRow::Original(_), DisplayRow::Original(_)] =
        display.as_slice()
    else {
        panic!("Only instruction messages should join the tool group");
    };
    assert_eq!(activity_summary(items), "1 Lesezugriff, 2 Anweisungen");
}

#[test]
fn activity_call_alignment_and_hover_are_text_only() {
    let ctx = egui::Context::default();
    let command = CommandId::new();
    let rows = [TranscriptRow::Message(
        command,
        Arc::new(ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 0,
            message: json!({"id":"alignment","type":"assistant","content":[
                {"type":"tool","name":"read","state":{"status":"completed","input":{"path":"file.rs"}}}
            ]}),
        }),
    )];
    let display = display_rows(&rows, false);
    let DisplayRow::Activity(items) = &display[0] else {
        panic!("Expected tools");
    };
    ctx.data_mut(|data| data.insert_temp(items[0].expansion_key(), true));
    let render = |events| {
        let mut left = 0.0;
        let mut indent = 0.0;
        let frame = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    transcript_style(ui);
                    left = ui.next_widget_position().x + f32::from(LOG_INSET);
                    indent = 2.0 * activity_glyph_width(ui, &FontId::monospace(CLI_FONT_SIZE));
                    activity_group(ui, items);
                });
            },
        );
        let texts = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text),
                _ => None,
            })
            .collect::<Vec<_>>();
        let header = texts
            .iter()
            .find(|text| text.galley.job.text.starts_with("- "))
            .unwrap();
        let call = texts
            .iter()
            .find(|text| text.galley.job.text == "read file.rs")
            .unwrap();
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
    let row = |sequence, message| {
        TranscriptRow::Message(
            command,
            std::sync::Arc::new(ArchivedMessage {
                sequence,
                sample_revision: 1,
                captured_unix_ms: sequence,
                message,
            }),
        )
    };
    let rows = [
        row(
            1,
            json!({"id":"tools","type":"assistant","content":[
                {"type":"tool","name":"bash","state":{"status":"completed","input":{"command":"check-first"}}},
                {"type":"tool","name":"bash","state":{"status":"completed","input":{"command":"check-second"}}}
            ]}),
        ),
        row(
            2,
            json!({"id":"instructions","type":"synthetic","text":"Instructions from: /repo/AGENTS.md\nRepository rules"}),
        ),
        row(
            3,
            json!({"id":"background","type":"synthetic","content":[{"type":"text","text":
            "<background-result kind=\"shell\" state=\"completed\" command=\"check > report\ncd \"$PWD\"\">\n  Compiling example\n</background-result>"}]}),
        ),
    ];
    let render = |rows: &[TranscriptRow], events| {
        let display = display_rows(rows, false);
        let [DisplayRow::Activity(items)] = display.as_slice() else {
            panic!("Expected one activity group");
        };
        let summary = activity_summary(items);
        let mut rect = egui::Rect::NOTHING;
        let frame = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(600.0);
                    transcript_style(ui);
                    let width = ui.available_width();
                    rect = activity_group(ui, items).rect;
                    assert_eq!(rect.width(), width);
                    assert!(rect.height() >= line_height(ui) + 8.0);
                });
            },
        );
        fn inspect(shape: &egui::epaint::Shape, texts: &mut Vec<String>, blocks: &mut usize) {
            match shape {
                egui::epaint::Shape::Text(text) => texts.push(text.galley.job.text.clone()),
                egui::epaint::Shape::Rect(rect) if rect.fill == TOOL_BACKGROUND => *blocks += 1,
                egui::epaint::Shape::Vec(shapes) => {
                    for shape in shapes {
                        inspect(shape, texts, blocks);
                    }
                }
                _ => {}
            }
        }
        let mut texts = Vec::new();
        let mut blocks = 0;
        for shape in &frame.shapes {
            inspect(&shape.shape, &mut texts, &mut blocks);
        }
        let summary_shape = frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text) if text.galley.job.text.ends_with(&summary) => {
                    Some(text)
                }
                _ => None,
            })
            .expect("Expected activity summary");
        assert!(summary_shape
            .galley
            .job
            .sections
            .iter()
            .all(|section| section.format.color == Color32::PLACEHOLDER));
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
        pos: edge,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    render(&rows, vec![click(true)]);
    render(&rows, vec![click(false)]);
    let (_, texts, blocks, _) = render(&rows, vec![]);
    assert!(texts.iter().any(|text| text == "- 3 Befehle, 1 Anweisung"));
    assert!(texts.iter().any(|text| text == "bash check-first"));
    assert!(texts.iter().any(|text| text == "bash check-second"));
    assert!(texts
        .iter()
        .any(|text| text == "Instructions from: /repo/AGENTS.md"));
    assert!(!texts.iter().any(|text| text.contains("Repository rules")));
    assert!(texts
        .iter()
        .any(|text| text == "shell check > report cd \"$PWD\""));
    assert!(!texts.iter().any(|text| text == "  Compiling example"));
    assert!(!texts.iter().any(|text| text.contains("<background-result")));
    assert_eq!(blocks, 0);
    let mut updated = rows.to_vec();
    updated.push(row(4, json!({"id":"live","type":"assistant","content":[
        {"type":"tool","name":"bash","state":{"status":"completed","input":{"command":"live-update"}}}
    ]})));
    let (_, texts, blocks, _) = render(&updated, vec![]);
    assert!(texts.iter().any(|text| text == "- 4 Befehle, 1 Anweisung"));
    assert!(
        texts
            .iter()
            .position(|text| text == "bash check-first")
            .unwrap()
            < texts
                .iter()
                .position(|text| text == "bash live-update")
                .unwrap()
    );
    assert_eq!(blocks, 0);

    updated.insert(
        0,
        row(
            0,
            json!({"id":"older","type":"shell","command":"older-tool"}),
        ),
    );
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
