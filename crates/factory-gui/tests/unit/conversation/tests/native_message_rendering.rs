#[test]
fn long_native_messages_have_no_hidden_text_sections() {
    use super::*;
    for role in ["user", "assistant"] {
        let mut app = crate::tests::fixture();
        let id = app.snapshot.as_ref().unwrap().commands[0].id;
        let ctx = app.backend.context().clone();
        let text = format!(
            "NATIVE-BEGIN\n{}NATIVE-END",
            "Original native content.\n".repeat(3000)
        );
        let entry = ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message: json!({"id":"long-native","type":role,"text":text}),
        };
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                message(ui, &mut app, id, &entry, false);
            });
        });
        let painted = crate::tests::frame_text(&output);
        assert!(painted
            .iter()
            .any(|value| value.contains("NATIVE-BEGIN") && value.contains("NATIVE-END")));
        assert!(!painted
            .iter()
            .any(|value| value.contains("Textabschnitt") || value.contains("Abschnitt 1 /")));
    }
}

fn assert_native_prompt_visible(text: &str, spec: &factory_core::AgentSpec) {
    use super::*;
    let mut app = crate::tests::fixture();
    let snapshot = app.fixture_snapshot_mut();
    let command = &mut snapshot.commands[0];
    command.agent_spec = Some(spec.clone());
    let id = command.id;
    let entry = ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":agent_message_id(id),"type":"user","text":text}),
    };
    let ctx = app.backend.context().clone();
    ctx.style_mut(|style| style.animation_time = 0.0);
    let mut render = |events| {
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    message(ui, &mut app, id, &entry, false);
                });
            },
        )
    };
    let mut output = render(vec![]);
    if let Some(header) =
        ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new("test-native-factory-prompt")))
    {
        let _ = render(crate::tests::click_events(header.center()));
        output = render(vec![]);
    }
    let painted = crate::tests::frame_text(&output);
    let painted = painted.join("\n");
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        assert!(
            painted.contains(line),
            "Missing original line {line}: {painted}"
        );
    }
    assert_eq!(
        entry.message["text"], text,
        "Styling must not modify archived source"
    );
}

#[test]
fn native_messages_keep_source_order_even_with_missing_or_conflicting_clocks() {
    use super::*;
    let command = CommandId::new();
    let entries = [(10, 9000), (11, 1), (12, 500)]
        .into_iter()
        .map(|(sequence, time)| {
            (
                command,
                Arc::new(ArchivedMessage {
                    sequence,
                    sample_revision: 1,
                    captured_unix_ms: time,
                    message: json!({"id":format!("native-{sequence}"),"type":"user",
                "text":format!("input-{sequence}"),"time":{"created":time}}),
                }),
            )
        });
    let rows = ordered_messages(entries, false, None);
    assert_eq!(
        rows.iter()
            .map(|(_, entry)| entry.sequence)
            .collect::<Vec<_>>(),
        vec![10, 11, 12]
    );
}

#[test]
fn native_order_keeps_prompts_answers_and_tools_even_when_history_arrives_last() {
    let command = CommandId::new();
    let prompt = factory_protocol::queued_prompt_message_id(factory_core::RequestId::new());
    let messages = [
        ("assistant", "previous", Some(10.0)),
        ("idle", "previous-end", Some(20.0)),
        ("assistant", "tools", Some(30.0)),
        ("assistant", "reply", Some(40.0)),
        ("idle", "end", Some(50.0)),
        ("user", &prompt, Some(21.5)),
        ("assistant", "same-time", Some(60.0)),
        ("user", "msg_factory_tied", Some(60.0)),
        ("assistant", "missing-clock", None),
        ("user", "msg_factory_later", Some(70.0)),
        ("assistant", "unrelated", Some(90.0)),
        ("user", "native", Some(80.0)),
    ];
    let positions = messages
        .iter()
        .enumerate()
        .map(|(index, (_, id, _))| (id.to_string(), index as u64))
        .collect();
    let rows = ordered_messages(
        messages
            .into_iter()
            .enumerate()
            .rev()
            .map(|(index, (kind, id, time))| {
                (
                    command,
                    Arc::new(ArchivedMessage {
                        sequence: index as u64 + 1,
                        sample_revision: 1,
                        captured_unix_ms: 100,
                        message: json!({"id":id,"type":kind,"time":{"created":time}}),
                    }),
                )
            }),
        false,
        Some(&positions),
    );
    assert_eq!(
        rows.iter()
            .map(|(_, entry)| entry.sequence)
            .collect::<Vec<_>>(),
        vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    );
    assert_eq!(rows[5].1.message["id"], prompt);
}

#[test]
fn unknown_messages_without_native_ids_are_not_deduplicated_away() {
    use super::*;
    let command = CommandId::new();
    let entries=(1..=3).map(|sequence|(command,Arc::new(ArchivedMessage {
        sequence,sample_revision:1,captured_unix_ms:sequence,
        message:json!({"type":"future-native-message","payload":format!("data-{sequence}")}),
    })));
    let rows = ordered_messages(entries, false, None);
    assert_eq!(rows.len(), 3);
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            for (command, entry) in &rows {
                ui.push_id(entry.sequence, |ui| {
                    message(ui, &mut app, *command, entry, false);
                });
            }
        });
    });
    let text = crate::tests::frame_text(&output);
    for sequence in 1..=3 {
        assert!(text
            .iter()
            .any(|text| text.contains(&format!("data-{sequence}"))));
    }
}

#[test]
fn empty_native_assistant_uses_a_compact_line_but_preserves_raw_revisions_and_unknown_content() {
    use super::*;
    let mut app = crate::tests::fixture();
    crate::i18n::set_language(crate::i18n::Language::German);
    let ctx = app.backend.context().clone();
    let command = CommandId::new();
    let native = json!({"type":"assistant","id":"msg_empty","agent":"build",
        "model":{"id":"gpt-6.2-sol","providerID":"factory-provider","variant":"default"},
        "content":[{"type":"text","text":""}],"snapshot":{"start":"native-snapshot"},
        "time":{"created":1796825075004_u64,"firstToken":1796825077531_u64}});
    let mut render = |value, versions| {
        let rows = [TranscriptRow::Message(
            command,
            Arc::new(ArchivedMessage {
                sequence: 1,
                sample_revision: 1,
                captured_unix_ms: 1,
                message: value,
            }),
        )];
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for row in display_rows(&rows, versions) {
                    show_display_row(ui, &mut app, &row, versions, false);
                }
            });
        });
        let labels = crate::tests::frame_text(&output);
        labels.join("\n")
    };
    let compact = render(native.clone(), false);
    assert!(
        compact.contains("Modellantwort ohne Text · gpt-6.2-sol"),
        "{compact}"
    );
    assert!(
        !compact.contains("firstToken") && !compact.contains("native-snapshot"),
        "{compact}"
    );
    let revision = render(native.clone(), true);
    assert!(
        revision.contains("firstToken") && revision.contains("native-snapshot"),
        "{revision}"
    );
    let mut unknown = native.clone();
    unknown["content"][0]["extension"] = json!("future payload");
    assert!(render(unknown, false).contains("future payload"));
    let mut unknown = native.clone();
    unknown["model"]["extension"] = json!("other data");
    assert!(render(unknown, false).contains("other data"));
    let mut reply = native;
    reply["content"][0]["text"] = json!("Actual reply");
    let reply = render(reply, false);
    assert!(
        reply.contains("Actual reply") && !reply.contains("Modellantwort ohne Text"),
        "{reply}"
    );
}

#[test]
fn native_compaction_renders_status_markdown_error_and_plain_fallback() {
    use super::*;
    let fixtures = [
        (
            json!({"type":"compaction","status":"completed","reason":"auto",
            "metadata":{"keepID":"msg_keep"},"tokens":{"input":42},
            "summary":"## Objective\n\n- Fix the **sync indicator**.\n\n## Next Move\n\nCheck the green mark."}),
            vec![
                "Kontext komprimiert · automatisch",
                "Objective",
                "sync indicator",
                "Next Move",
                "Check the green mark.",
            ],
        ),
        (
            json!({"type":"compaction","status":"running","reason":"manual","summary":"Partial summary"}),
            vec!["Kontext wird komprimiert … · manuell", "Partial summary"],
        ),
        (
            json!({"type":"compaction","status":"failed","reason":"manual","error":{"message":"Model timed out"}}),
            vec![
                "Kontextkomprimierung fehlgeschlagen · manuell",
                "Model timed out",
            ],
        ),
        (
            json!({"type":"compaction","status":"new-status","reason":"auto","summary":{"body":"Future payload"}}),
            vec!["new-status", "Future payload"],
        ),
    ];
    let mut app = crate::tests::fixture();
    crate::i18n::set_language(crate::i18n::Language::German);
    let ctx = app.backend.context().clone();
    let command = CommandId::new();
    for (value, expected) in fixtures {
        let rows = [TranscriptRow::Message(
            command,
            Arc::new(ArchivedMessage {
                sequence: 1,
                sample_revision: 1,
                captured_unix_ms: 1,
                message: value,
            }),
        )];
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for row in display_rows(&rows, false) {
                    show_display_row(ui, &mut app, &row, false, false);
                }
            });
        });
        let labels = crate::tests::frame_text(&output);
        let text = labels.join("\n");
        for expected in expected {
            assert!(text.contains(expected), "Missing {expected}: {text}");
        }
        assert!(
            !text.contains("keepID") && !text.contains("**sync indicator**"),
            "Unexpected raw JSON or Markdown: {text}"
        );
    }
}

#[test]
fn native_prompt_and_unknown_parts_are_visible_without_metadata_or_disclosure_clicks() {
    use super::*;
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        for deferred in [false, true] {
            let mut app = crate::tests::fixture();
            let snapshot = app.fixture_snapshot_mut();
            let command = &mut snapshot.commands[0];
            let id = command.id;
            let spec = command.agent_spec.as_mut().unwrap();
            spec.factory_handoff = true;
            spec.discussion = true;
            spec.manual_turn = true;
            spec.prompt = if deferred {
                String::new()
            } else {
                "Stored but different wrapper".into()
            };
            spec.user_prompt = if deferred {
                None
            } else {
                Some("Stored but different user input".into())
            };
            let entry = ArchivedMessage {
                sequence: 1,
                sample_revision: 1,
                captured_unix_ms: 1,
                message: json!({"id":agent_message_id(id),"type":"user",
                    "text":"Native user prompt\n\nFactory workflow handoff:\nNative suffix",
                    "content":[{"type":"future-opencode-part","payload":"Unknown native payload"}]}),
            };
            let ctx = app.backend.context().clone();
            let output = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    message(ui, &mut app, id, &entry, false);
                });
            });
            let text = crate::tests::frame_text(&output);
            let text = text.join("\n");
            for expected in [
                "Native user prompt",
                "Native suffix",
                "Unknown native payload",
            ] {
                assert!(
                    text.contains(expected),
                    "Missing {expected} at {size:?}, deferred={deferred}: {text}"
                );
            }
            assert!(
                !text.contains("Stored but different"),
                "Metadata must not rewrite native output"
            );
        }
    }
}

#[test]
fn native_question_tools_are_not_hidden_in_collapsed_activity() {
    use super::*;
    let command = CommandId::new();
    let entry = Arc::new(ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":"native-question","type":"assistant","content":[
            {"type":"tool","id":"question-call","name":"question","state":{"status":"completed",
                "input":{"questions":[{"header":"Native question","question":"Which option?"}]},
                "content":[{"type":"text","text":"Native answer"},{"type":"future-answer","value":"Other answer data"}]}}
        ]}),
    });
    let rows = vec![TranscriptRow::Message(command, entry)];
    assert!(!display_rows(&rows, false)
        .iter()
        .any(|row| matches!(row, DisplayRow::Activity(_))));
    let output = tool_output(match &rows[0] {
        TranscriptRow::Message(_, entry) => &entry.message["content"][0],
        _ => unreachable!(),
    });
    assert!(output.contains("Native answer"));
    assert!(
        output.contains("Other answer data"),
        "Unknown native output must have a plain fallback"
    );
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let output = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for row in display_rows(&rows, false) {
                    show_display_row(ui, &mut app, &row, false, false);
                }
            });
        });
        let text = crate::tests::frame_text(&output);
        let text = text.join("\n");
        for expected in [
            "Native question",
            "Which option?",
            "Native answer",
            "Other answer data",
        ] {
            assert!(
                text.contains(expected),
                "Missing {expected} at {size:?}: {text}"
            );
        }
    }
}

#[test]
fn opencode_tool_copy_on_hover_copies_full_call_and_output() {
    use super::*;

    let ctx = egui::Context::default();
    let mut style = (*ctx.style()).clone();
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
    style.spacing.item_spacing.y = 0.0;
    ctx.set_style(style);
    let command = format!("echo {}\necho second line", "x".repeat(130));
    let output = format!("{}\nlast output page", "first output page\n".repeat(900));
    let tool = serde_json::json!({"tool":"bash", "state":{
        "input":{"command":command}, "content":output, "status":"completed"
    }});
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 480.0));
    let button = std::cell::Cell::new(egui::Pos2::ZERO);
    let draw = |events| {
        ctx.run(
            egui::RawInput {
                events,
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    transcript_style(ui);
                    button.set(egui::pos2(
                        ui.available_rect_before_wrap().right() - 15.0,
                        ui.cursor().top() + 12.0,
                    ));
                    tool_row(ui, &tool);
                });
            },
        )
    };
    let shows_copy = |frame: &egui::FullOutput| {
        frame.shapes.iter().any(|shape| {
        matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text() == egui_phosphor::regular::COPY_SIMPLE)
    })
    };
    assert!(!shows_copy(&draw(vec![])));
    let button = button.get();
    assert!(shows_copy(&draw(vec![egui::Event::PointerMoved(button)])));
    let press = |pressed| egui::Event::PointerButton {
        pos: button,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    draw(vec![press(true)]);
    let frame = draw(vec![press(false)]);
    assert!(frame
        .platform_output
        .commands
        .contains(&egui::OutputCommand::CopyText(format!(
            "$ Shell · {command}\n\n{output}"
        ))));
}
use super::*;
use serde_json::json;

#[test]
fn submitted_image_only_prompt_displays_a_clickable_thumbnail_and_keeps_file_names() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(2, 2)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let image = PromptImage::from_bytes("clipboard.png".into(), png.get_ref()).unwrap();
    let prompt = SubmittedPrompt::from_request(&json!({"prompt":"", "images":[image,
        {"name":"missing.png", "mime":"image/png", "data":""}], "files":[{"name":"notes.txt"}]}))
    .unwrap();
    assert_eq!(prompt.images.as_slice(), std::slice::from_ref(&image));
    let key = format!(
        "submitted/{:016x}",
        prompt.image_namespace.with(0usize).value()
    );
    let texture = ctx.load_texture(
        "test-submitted-image",
        egui::ColorImage::filled([80, 60], BLUE),
        Default::default(),
    );
    app.previews.insert(key.clone(), Some(Ok(texture)));
    let mut render = |events| {
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    prompt.show(ui, &mut app, PENDING_PROMPT_MARKER);
                });
            },
        )
    };
    let output = render(vec![]);
    let text: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text()),
            _ => None,
        })
        .collect();
    assert!(text.contains(&"Anhang: notes.txt"));
    assert!(text.contains(&"Anhang: missing.png"));
    assert!(!text.contains(&"Anhang: clipboard.png"));
    let thumbnail = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-image-surface", &key))))
        .unwrap();
    render(crate::tests::click_events(thumbnail.center()));
    assert!(app.image_preview.is_some());
}

#[test]
fn transcript_images_align_with_the_activity_marker_without_save_links() {
    for role in ["assistant", "user"] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let command = CommandId::new();
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2000, 150)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let source = PromptImage::from_bytes("example.png".into(), png.get_ref()).unwrap();
        let image = ArchivedMessage {
            sequence: 2,
            sample_revision: 1,
            captured_unix_ms: 2,
            message: json!({"id":"image", "type":role, "parts":[
                {"type":"file", "name":"example.png", "mime":"image/png", "data":source.data}
            ]}),
        };
        let key = format!("archive/{command}/2/0");
        let texture = ctx.load_texture(
            "test-transcript-image",
            egui::ColorImage::filled([600, 45], Color32::BLUE),
            Default::default(),
        );
        app.previews.insert(key.clone(), Some(Ok(texture)));
        let rows = [
            TranscriptRow::Message(
                command,
                Arc::new(ArchivedMessage {
                    sequence: 1,
                    sample_revision: 1,
                    captured_unix_ms: 1,
                    message: json!({"id":"tools", "type":"assistant", "content":[{"type":"tool","name":"read"}]}),
                }),
            ),
            TranscriptRow::Message(command, Arc::new(image)),
        ];
        let mut render = |width| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 600.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        transcript_style(ui);
                        for row in display_rows(&rows, false) {
                            show_display_row(ui, &mut app, &row, false, false);
                        }
                    });
                },
            )
        };
        let output = render(800.0);
        let text_x = |prefix: &str| {
            output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text().starts_with(prefix) => {
                        Some(text.pos.x)
                    }
                    _ => None,
                })
                .unwrap()
        };
        let thumbnail_rect = || {
            ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-image-surface", &key))))
                .unwrap()
        };
        let thumbnail = thumbnail_rect();
        assert!(
            (thumbnail.width() - 600.0).abs() < 0.1 && (thumbnail.height() - 45.0).abs() < 0.1,
            "{role} image must not reserve a fixed-height slot"
        );
        let marker_x = text_x("+ ");
        assert!((thumbnail.left() - marker_x).abs() < 0.1, "{role} image");
        assert!(
            !output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.text() == "example.png")),
            "{role} image must not have a separate save link"
        );
        let _ = render(320.0);
        let narrow = thumbnail_rect();
        assert_eq!(narrow.left(), thumbnail.left());
        assert!(narrow.width() > 240.0 && narrow.right() <= 320.0);
        assert!((narrow.height() - narrow.width() * 150.0 / 2000.0).abs() < 0.1);
    }
}

#[test]
fn tool_input_and_factory_failure_share_left_edge_and_width() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    let mut tool = egui::Rect::NOTHING;
    let output=ctx.run(egui::RawInput::default(),|ctx| {egui::CentralPanel::default().show(ctx,|ui| {
        transcript_style(ui);
        for (sequence,value) in [(1,json!({"id":"u","type":"user","text":"Eingabe"})),(2,json!({"id":"a","type":"assistant","content":[{"type":"tool","name":"shell","state":{"status":"completed","input":{"command":"cargo test"},"content":[{"type":"text","text":"OK"}]}}]}))] {
            let rect = ui.push_id(sequence,|ui| message(ui,&mut app,command,&ArchivedMessage {sequence,sample_revision:1,captured_unix_ms:1,message:value},false)).inner.rect;
            if sequence == 2 { tool = rect; }
        }
        ExecutionOutcome { label: "Fehlgeschlagen", color: RED, fallback: Some("Fehlergrund".into()),
             factory_failure: true, hide_label: false }.show(ui, &mut app);
    });});
    fn collect(shape: &egui::epaint::Shape, rects: &mut Vec<(egui::Rect, Color32)>) {
        match shape {
            egui::epaint::Shape::Rect(r) => rects.push((r.rect, r.fill)),
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, rects);
                }
            }
            _ => {}
        }
    }
    let mut rects = Vec::new();
    for shape in &output.shapes {
        collect(&shape.shape, &mut rects);
    }
    let input = rects.iter().find(|(_, c)| *c == USER_BACKGROUND).unwrap().0;
    assert!(!rects.iter().any(|(_, color)| *color == TOOL_BACKGROUND));
    assert_eq!(input.left(), tool.left());
    assert_eq!(input.right(), tool.right());
    let failure = rects
        .iter()
        .find(|(_, c)| *c == FACTORY_FAILURE_BACKGROUND)
        .unwrap()
        .0;
    assert_eq!(failure.left(), tool.left());
    assert_eq!(failure.right(), tool.right());
    let reason = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "Fehlergrund" => Some(text),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        reason.galley.job.sections[0].format.font_id.family,
        FontFamily::Monospace
    );
    assert_eq!(reason.pos.x, failure.left() + 16.0);
    assert!(reason.pos.y > failure.top());
}
#[test]
fn message_boundaries_are_one_blank_line_not_padded_cards() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    let _=ctx.run(egui::RawInput::default(),|ctx| { egui::CentralPanel::default().show(ctx,|ui| {
        transcript_style(ui);
        let height=line_height(ui); let mut rows=Vec::new();
        for (sequence,value) in [(1,json!({"id":"u","type":"user","text":"Eine Zeile"})),(2,json!({"id":"a","type":"assistant","agent":"build","model":{"id":"gpt-6.2-sol"},"time":{"created":0,"completed":3400},"content":[{"type":"text","text":"Eine Antwortzeile"}]}))] {
            rows.push(ui.push_id(sequence,|ui| message(ui,&mut app,command,&ArchivedMessage {sequence,sample_revision:1,captured_unix_ms:1,message:value},false)).inner.rect);
            ui.add_space(height);
        }
        assert!((rows[0].height()-3.0*height).abs()<=1.0,"User row is text + two colored blank lines: {:?}, line {height}",rows[0]);
         assert!((rows[1].height()-3.0*height).abs()<=1.0,"Answer, blank line and footer: {:?}, line {height}",rows[1]);
        assert!((rows[1].top()-rows[0].bottom()-height).abs()<=1.0,"One blank line expected: {rows:?}, line {height}");
    }); });
}
