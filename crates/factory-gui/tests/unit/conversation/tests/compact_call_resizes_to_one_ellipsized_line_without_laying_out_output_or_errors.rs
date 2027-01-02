#[test]
fn compact_call_resizes_to_one_ellipsized_line_without_laying_out_output_or_errors() {
    let ctx = egui::Context::default();
    let command = CommandId::new();
    let entry = ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":"m","type":"assistant","content":[{"type":"tool","name":"shell",
            "state":{"status":"error","input":{"command":"long command ".repeat(40)},
                "output":"never show output","error":"never show error"}}]}),
    };
    let part = archived_tool(&entry, 0).unwrap();
    for width in [260.0, 900.0, 350.0] {
        let frame = ctx.run(
            crate::tests::frame_input(egui::vec2(width, 300.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    transcript_style(ui);
                    archived_tool_row(ui, part, command, &entry, Some(0), false);
                });
            },
        );
        let text = frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text().starts_with("shell long") => {
                    Some(text)
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(text.galley.rows.len(), 1);
        assert_eq!(text.galley.rows[0].glyphs.last().unwrap().chr, '…');
        assert!(text.pos.x + text.galley.size().x <= width);
        assert!(!frame.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.text().contains("never show"))));
    }
}

#[test]
fn tool_header_reserves_the_same_spinner_slot_for_all_statuses() {
    let ctx = egui::Context::default();
    let command = CommandId::new();
    let mut positions = Vec::new();
    for status in ["running", "completed", "error", "streaming", "pending"] {
        let rows = [TranscriptRow::Message(
            command,
            Arc::new(ArchivedMessage {
                sequence: 1,
                sample_revision: 1,
                captured_unix_ms: 1,
                message: json!({"id":"m","type":"assistant","content":[{"type":"tool","name":"shell","state":{"status":status}}]}),
            }),
        )];
        let display = display_rows(&rows, false);
        let DisplayRow::Activity(items) = &display[0] else {
            panic!("tool group");
        };
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                transcript_style(ui);
                activity_group(ui, items);
            });
        });
        let text = frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text().starts_with("+ ") => Some(text),
                _ => None,
            })
            .unwrap();
        positions.push(text.pos);
        assert_eq!(
            frame
                .shapes
                .iter()
                .filter(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if design::WORK_INDICATOR_COLORS.contains(&rect.fill)))
                .count(),
            if matches!(status, "running" | "streaming") {
                6
            } else {
                0
            }
        );
    }
    assert!(positions.windows(2).all(|pair| pair[0] == pair[1]));
}

#[test]
fn live_tool_dialog_anchors_output_when_input_above_grows_and_follows_only_at_end() {
    let ctx = egui::Context::default();
    ctx.style_mut(|style| style.animation_time = 0.0);
    let command = CommandId::new();
    let row = |sequence, input_lines, tail: &str| {
        TranscriptRow::Message(
            command,
            Arc::new(ArchivedMessage {
                sequence,
                sample_revision: sequence,
                captured_unix_ms: sequence,
                message: json!({"id":"m","type":"assistant","content":[{"type":"tool","callId":"c","name":"shell",
            "state":{"status":"running","input":{"command":"echo hi","extra":"input\n".repeat(input_lines)},
                "output":format!("{}\n{tail}", "output\n".repeat(150))}}]}),
            }),
        )
    };
    let initial = row(1, 2, "first");
    let TranscriptRow::Message(_, entry) = &initial else {
        unreachable!()
    };
    ctx.data_mut(|data| {
        data.insert_temp(
            tool_dialog_id(),
            ToolSelection::new(
                command,
                entry,
                Some(0),
                archived_tool(entry, 0).unwrap(),
                false,
            ),
        )
    });
    let events = std::cell::RefCell::new(Vec::new());
    let draw = |row: &TranscriptRow| {
        ctx.run(
            crate::tests::frame_input(
                egui::vec2(820.0, 600.0),
                events.borrow_mut().drain(..).collect(),
            ),
            |ctx| show_tool_dialog(ctx, std::slice::from_ref(row), true),
        )
    };
    draw(&initial);
    draw(&initial);
    let (scroll_id, rect, _) = ctx
        .data(|data| {
            data.get_temp::<(egui::Id, egui::Rect, egui::Id)>(tool_dialog_id().with("test-scroll"))
        })
        .unwrap();
    events.borrow_mut().extend([
        egui::Event::PointerMoved(rect.center()),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -420.0),
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    draw(&initial);
    for _ in 0..40 {
        draw(&initial);
    }
    let before = egui::scroll_area::State::load(&ctx, scroll_id)
        .unwrap()
        .offset
        .y;
    let updated = row(2, 12, "second");
    draw(&updated);
    draw(&updated);
    let after = egui::scroll_area::State::load(&ctx, scroll_id)
        .unwrap()
        .offset
        .y;
    assert!(
        after > before + 100.0,
        "Output anchor compensates growing input: {before} -> {after}"
    );
    let appended = row(3, 12, &"new tail\n".repeat(60));
    draw(&appended);
    let retained = egui::scroll_area::State::load(&ctx, scroll_id)
        .unwrap()
        .offset
        .y;
    assert!(
        (retained - after).abs() <= 1.0,
        "Appending output must not move a reader away from the end: {after} -> {retained}"
    );
    events.borrow_mut().extend([
        egui::Event::PointerMoved(rect.center()),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -100_000.0),
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    draw(&appended);
    for _ in 0..40 {
        draw(&appended);
    }
    let end = egui::scroll_area::State::load(&ctx, scroll_id)
        .unwrap()
        .offset
        .y;
    let grown = row(4, 12, &"new tail\n".repeat(100));
    draw(&grown);
    draw(&grown);
    assert!(
        egui::scroll_area::State::load(&ctx, scroll_id)
            .unwrap()
            .offset
            .y
            > end + 100.0
    );
}

#[test]
fn mixed_native_shapes_keep_legacy_parts_and_malformed_known_parts() {
    use super::*;
    let value = json!({"type":"assistant","content":[
        {"type":"text","text":"Native text"},
        {"type":"text","payload":"Unrecognized text shape"},
        {"type":"reasoning","payload":"Unrecognized reasoning shape"}],
        "parts":[{"type":"future-part","payload":"Legacy extension"}]});
    let parts = parts(&value);
    assert_eq!(parts.len(), 4);
    assert!(matches!(parts[0], Part::Text("Native text")));
    assert!(matches!(parts[1], Part::Other(_)));
    assert_eq!(parts[2], Part::HiddenReasoning);
    assert!(matches!(parts[3], Part::Other(_)));
    let legacy =
        json!({"content":[],"parts":[{"type":"text","text":"Not hidden by empty content"}]});
    assert_eq!(
        super::parts(&legacy),
        vec![Part::Text("Not hidden by empty content")]
    );
}

#[test]
fn encrypted_reasoning_stays_out_of_transcript_without_mutating_native_message() {
    use super::*;
    let native = json!({
        "id":"reasoning-only-message", "type":"assistant", "agent":"build",
        "content":[
            {"type":"reasoning", "text":"", "native":{
                "itemId":"native-reasoning-item", "reasoningEncryptedContent":"synthetic-ciphertext"
            }, "time":{"created":10,"completed":12}},
            {"type":"text", "text":""}
        ],
        "snapshot":{"start":"message-snapshot"}
    });
    assert_eq!(parts(&native), vec![Part::HiddenReasoning]);
    let mut mixed = native.clone();
    let content = mixed["content"].as_array_mut().unwrap();
    content.insert(0, json!({"type":"text","text":"Before reasoning"}));
    content.push(json!({"type":"text","text":"After reasoning"}));
    assert_eq!(
        parts(&mixed),
        vec![
            Part::Text("Before reasoning"),
            Part::HiddenReasoning,
            Part::Text("After reasoning"),
        ]
    );
    mixed["content"][1]["text"] = json!("Readable reasoning");
    assert_eq!(parts(&mixed)[1], Part::Reasoning("Readable reasoning"));

    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = crate::tests::fixture();
        let command = app.snapshot.as_ref().unwrap().commands[0].id;
        let entry = Arc::new(ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message: native.clone(),
        });
        let rows = [TranscriptRow::Message(command, entry.clone())];
        assert!(display_rows(&rows, false).is_empty());
        let ctx = app.backend.context().clone();
        ctx.style_mut(|style| style.animation_time = 0.0);
        let mut render = |events| {
            ctx.run(crate::tests::frame_input(size, events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for row in display_rows(&rows, false) {
                        show_display_row(ui, &mut app, &row, false, false);
                    }
                });
            })
        };
        let painted = |output: &egui::FullOutput| {
            let text = crate::tests::frame_text(&output);
            text.join("\n")
        };
        let initial = render(vec![]);
        let clicked = render(crate::tests::click_events(size.to_pos2() * 0.5));
        for output in [initial, clicked, render(vec![])] {
            assert!(painted(&output).is_empty());
        }
        assert_eq!(entry.message, native);
    }
}

#[test]
fn encrypted_reasoning_does_not_split_activity_or_remain_before_a_reply() {
    use super::*;
    let mut app = crate::tests::fixture();
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    let row = |sequence, message| {
        TranscriptRow::Message(
            command,
            Arc::new(ArchivedMessage {
                sequence,
                sample_revision: 1,
                captured_unix_ms: 1,
                message,
            }),
        )
    };
    let reasoning =
        json!({"type":"reasoning", "text":"", "native":{"reasoningEncryptedContent":"synthetic"}});
    let mut rows = vec![
        row(
            1,
            json!({"type":"assistant", "content":[{"type":"tool", "name":"read"}]}),
        ),
        row(2, json!({"type":"assistant", "content":[reasoning]})),
        row(
            3,
            json!({"type":"assistant", "content":[reasoning,{"type":"tool", "name":"grep"},reasoning,reasoning]}),
        ),
    ];
    assert!(matches!(display_rows(&rows, false).as_slice(),
        [DisplayRow::Activity(items)] if items.len() == 2));
    let mut completed = rows.clone();
    let TranscriptRow::Message(_, last) = &mut completed[2] else {
        unreachable!()
    };
    Arc::make_mut(last).message["finish"] = json!("stop");
    assert!(matches!(display_rows(&completed, false).as_slice(),
        [DisplayRow::Activity(items)] if items.len() == 2));
    rows.push(row(
        4,
        json!({"type":"assistant", "content":[{"type":"text", "text":"Antwort im Verlauf"}]}),
    ));
    let ctx = app.backend.context().clone();
    let frame = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            transcript_style(ui);
            for row in display_rows(&rows, false) {
                show_display_row(ui, &mut app, &row, false, false);
            }
        });
    });
    let x = |matches: &dyn Fn(&str) -> bool| {
        frame.shapes.iter().find_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(text) if matches(&text.galley.job.text) => Some(text.pos.x),
            _ => None,
        })
    };
    let marker = x(&|text| text.starts_with("+ ")).expect("Expected grouped tools");
    assert_eq!(x(&|text| text == crate::tr!("Überlege …")), None);
    assert_eq!(x(&|text| text == "Antwort im Verlauf"), Some(marker));
}

#[test]
fn completed_native_question_is_not_duplicated_as_a_factory_exchange() {
    use super::*;
    let app = crate::tests::fixture();
    let mut snapshot = app.snapshot.as_ref().unwrap().as_ref().clone();
    snapshot.questions.truncate(1);
    let question = &mut snapshot.questions[0];
    question.state = QuestionState::Answered;
    question.answer = Some(json!({"color":"blue"}));
    let root = snapshot.commands[0].session_root();
    let entry = Arc::new(ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":"native-question","type":"assistant","content":[
            {"type":"tool","id":question.external.external_id,"name":"question","state":{
                "status":"completed","input":{"questions":[{"header":"Farbe wählen","question":"Welche Farbe?"}]},
                "content":[{"type":"text","text":"User answered: blue"}]}}
        ]}),
    });
    let rows = transcript_rows(
        vec![(question.command_id, entry)],
        Some(&snapshot),
        root,
        None,
    );
    assert_eq!(
        rows.len(),
        1,
        "The native question/result is the historical exchange, not a second Factory copy"
    );
    assert!(matches!(rows[0], TranscriptRow::Message(..)));
}

#[test]
fn factory_handoff_follows_final_output_without_moving_the_native_call() {
    let app = crate::tests::fixture();
    let mut snapshot = app.snapshot.as_ref().unwrap().as_ref().clone();
    snapshot.questions.truncate(1);
    let q = &mut snapshot.questions[0];
    q.external.kind = QuestionKind::Permission;
    q.external.payload = json!({"action":"factory_handoff",
        "source":{"type":"tool","id":"handoff-call","messageID":"handoff-message"}});
    q.state = QuestionState::Answered;
    q.observed_unix_ms = Some(2);
    let command = q.command_id;
    let root = snapshot.commands[0].session_root();
    let call = Arc::new(ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":"handoff-message","type":"assistant","content":[
            {"type":"tool","id":"handoff-call","name":"factory_handoff",
                "state":{"status":"completed","input":{},"output":"Requested"}}]}),
    });
    let final_reply = Arc::new(ArchivedMessage {
        sequence: 2,
        sample_revision: 1,
        captured_unix_ms: 2,
        message: json!({"id":"final","type":"assistant","text":"Implementation complete","time":{"created":3}}),
    });
    for owner in [command, CommandId::new()] {
        let rows = transcript_rows(
            vec![(owner, call.clone()), (owner, final_reply.clone())],
            Some(&snapshot),
            root,
            None,
        );
        assert!(matches!(rows.as_slice(), [
            TranscriptRow::Message(_, first), TranscriptRow::Message(_, last), TranscriptRow::Question(_)
        ] if first.message["id"]=="handoff-message" && last.message["id"]=="final"));
        let display = display_rows(&rows, false);
        assert!(
            matches!(&display[0], DisplayRow::Activity(items) if items.len()==1
            && tool_name(items[0].value)=="factory_handoff")
        );
        assert!(matches!(
            display.last(),
            Some(DisplayRow::Original(TranscriptRow::Question(_)))
        ));
        let followup = Arc::new(ArchivedMessage {
            sequence: 3,
            sample_revision: 2,
            captured_unix_ms: 3,
            message: json!({"id":"followup","type":"user","text":"Bitte weiterarbeiten"}),
        });
        let working = Arc::new(ArchivedMessage {
            sequence: 4,
            sample_revision: 2,
            captured_unix_ms: 4,
            message: json!({"id":"working","type":"assistant","text":"Ich arbeite weiter"}),
        });
        let rows = transcript_rows(
            vec![
                (owner, call.clone()),
                (owner, final_reply.clone()),
                (owner, followup),
                (owner, working),
            ],
            Some(&snapshot),
            root,
            None,
        );
        assert!(
            matches!(rows.as_slice(), [
            TranscriptRow::Message(_, first), TranscriptRow::Message(_, last), TranscriptRow::Question(_),
            TranscriptRow::Message(_, prompt), TranscriptRow::Message(_, active)
        ] if first.message["id"]=="handoff-message" && last.message["id"]=="final"
            && prompt.message["id"]=="followup" && active.message["id"]=="working"),
            "A historical handoff must not move behind a running continuation"
        );
    }
}

#[test]
fn answered_question_history_survives_compact_polls_and_keeps_the_latest_answer() {
    use super::*;
    let app = crate::tests::fixture();
    let mut snapshot = app.snapshot.as_ref().unwrap().as_ref().clone();
    let root = snapshot.commands[0].session_root();
    for question in &mut snapshot.questions {
        question.state = QuestionState::Answered;
        question.answer = Some(json!({"color":"blue"}));
    }
    let retained = snapshot
        .questions
        .iter()
        .map(|question| (question.id, question.clone()))
        .collect();
    let mut newer = snapshot.questions[0].clone();
    newer.update_seq.0 += 1;
    newer.answer = Some(json!({"color":"new answer"}));
    snapshot.questions.clear();
    let rows = transcript_rows_with_history(vec![], Some(&snapshot), root, None, &retained);
    assert_eq!(
        rows.len(),
        2,
        "An absent answered question in a live poll is not a deletion"
    );
    snapshot.questions.push(newer.clone());
    let rows = transcript_rows_with_history(vec![], Some(&snapshot), root, None, &retained);
    assert_eq!(rows.len(), 2);
    assert!(rows
        .iter()
        .any(|row| matches!(row,TranscriptRow::Question(q)
        if q.id==newer.id && q.answer==newer.answer && q.update_seq==newer.update_seq)));
}
