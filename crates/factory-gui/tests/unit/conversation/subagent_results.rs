use super::*;
use serde_json::json;

fn disclosure_frame(
    ctx: &egui::Context,
    hidden: &str,
    mut render: impl FnMut(&egui::Context),
) -> egui::FullOutput {
    ctx.style_mut(|style| style.animation_time = 0.0);
    let input = || crate::tests::frame_input(egui::vec2(1400., 1400.), vec![]);
    fn text(shape: &egui::Shape) -> String {
        match shape {
            egui::Shape::Text(text) => text.galley.text().to_owned(),
            egui::Shape::Vec(shapes) => shapes.iter().map(text).collect::<Vec<_>>().join("\n"),
            _ => String::new(),
        }
    }
    let collapsed = ctx.run(input(), &mut render);
    assert!(!collapsed
        .shapes
        .iter()
        .any(|shape| text(&shape.shape).contains(hidden)));
    let toggle = |render: &mut dyn FnMut(&egui::Context)| {
        let rect = ctx.data_mut(|data| {
            data.get_temp::<egui::Rect>(egui::Id::new("test-subagent-disclosure"))
                .unwrap()
        });
        for pressed in [true, false] {
            let mut input = input();
            input.events = vec![
                egui::Event::PointerMoved(rect.center()),
                egui::Event::PointerButton {
                    pos: rect.center(),
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ];
            let _ = ctx.run(input, &mut *render);
        }
    };
    toggle(&mut render);
    let expanded = ctx.run(input(), &mut render);
    assert!(expanded
        .shapes
        .iter()
        .any(|shape| text(&shape.shape).contains(hidden)));
    toggle(&mut render);
    let collapsed = ctx.run(input(), &mut render);
    assert!(!collapsed
        .shapes
        .iter()
        .any(|shape| text(&shape.shape).contains(hidden)));
    expanded
}

#[test]
fn subagent_results_preserve_markdown_metadata_and_native_message() {
    let text = "<background-result state='completed' kind=\"subagent\" sessionID=\"ses_one\" description=\"Check > build\" extra=\"native\">\n**Seven tests passed**\n\n- `cargo check`\n</background-result>";
    for role in ["synthetic", "user"] {
        for field in ["text", "parts", "content"] {
            let mut value = json!({"type":role});
            value[field] = if field == "text" {
                json!(text)
            } else {
                json!([{"type":"text","text":text}])
            };
            let original = value.clone();
            let (attributes, body) = subagent_results::result(&value).unwrap();
            assert!(attributes.contains(&("description", "Check > build")));
            assert!(attributes.contains(&("extra", "native")));
            assert_eq!(body, "**Seven tests passed**\n\n- `cargo check`");
            let mut app = crate::tests::fixture();
            let ctx = egui::Context::default();
            let frame = disclosure_frame(&ctx, "Seven tests passed", |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    transcript_style(ui);
                    assert!(subagent_results::render(ui, &mut app, &value));
                });
            });
            let texts = crate::tests::frame_text(&frame);
            assert!(texts.iter().any(|text| text.contains("Seven tests passed")));
            assert!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.text() == format!("Subagent \"Check > build\" ses_one {}: completed",crate::tr!("Rückmeldung"))
                    && text.galley.job.sections.iter().all(|section| section.format.color == subagent_results::ACCENT))));
            let header = ctx.data_mut(|data| {
                data.get_temp::<egui::Rect>(egui::Id::new("test-subagent-disclosure"))
                    .unwrap()
            });
            let body_top = frame
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text)
                        if text.galley.text().contains("Seven tests passed") =>
                    {
                        Some(text.pos.y)
                    }
                    _ => None,
                })
                .next()
                .unwrap();
            assert!(
                body_top - header.bottom() >= header.height() - 1.0,
                "one blank line before the reply"
            );
            fn rectangles(shape: &egui::Shape, rects: &mut Vec<egui::epaint::RectShape>) {
                match shape {
                    egui::Shape::Rect(rect) => rects.push(rect.clone()),
                    egui::Shape::Vec(shapes) => {
                        for shape in shapes {
                            rectangles(shape, rects);
                        }
                    }
                    _ => {}
                }
            }
            let mut rects = Vec::new();
            for shape in &frame.shapes {
                rectangles(&shape.shape, &mut rects);
            }
            let panel = rects
                .iter()
                .find(|r| r.fill == subagent_results::BACKGROUND)
                .expect("one green-turquoise box around the complete Subagent result");
            let background = panel.rect;
            assert_eq!(panel.stroke.width, 0.0, "no surrounding frame");
            let marker = rects
                .iter()
                .find(|r| r.fill == subagent_results::ACCENT && r.rect.width() == USER_MARKER_WIDTH)
                .expect("existing left-marker style");
            assert_eq!(marker.rect.left_top(), background.left_top());
            assert_eq!(marker.rect.bottom(), background.bottom());
            let visible_text = frame.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(text) => Some(text.galley.rect.translate(text.pos.to_vec2())),
                _ => None,
            });
            assert!(visible_text
                .into_iter()
                .all(|rect| background.contains_rect(rect)));
            assert!(!texts
                .iter()
                .any(|text| text.contains("<background-result") || text.contains("**Seven")));
            assert_eq!(value, original);
        }
    }
}

#[test]
fn malformed_and_unrelated_background_results_keep_literal_fallback() {
    for text in [
        "<background-result kind='subagent'>partial",
        "<background-result kind='shell'>output</background-result>",
        "<background-result kind='subagent' broken>output</background-result>",
    ] {
        assert!(subagent_results::result(&json!({"type":"synthetic","text":text})).is_none());
    }
    assert!(subagent_results::result(&json!({"type":"assistant","text":
        "<background-result kind='subagent'>example</background-result>"}))
    .is_none());
}

#[test]
fn subagent_spawn_is_visible_between_collapsed_tool_groups() {
    let app = crate::tests::fixture();
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    let entry = Arc::new(ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"type":"assistant","parts":[
            {"type":"tool","name":"read","state":{"status":"completed"}},
            {"type":"tool","name":"subagent","state":{"status":"completed","input":{"description":"Check build"}}},
            {"type":"tool","name":"shell","state":{"status":"running"}}
        ]}),
    });
    let rows = vec![TranscriptRow::Message(command, entry)];
    let display = display_rows(&rows, false);
    assert!(matches!(&display[0], DisplayRow::Activity(items) if items.len() == 1));
    assert!(matches!(&display[1], DisplayRow::MessageSlice(_, _, range, _) if *range == (1..2)));
    assert!(matches!(&display[2], DisplayRow::Activity(items) if items.len() == 1));
}

#[test]
fn subagent_start_uses_the_same_green_turquoise_block_as_results_without_a_completion_check() {
    for status in ["completed", "running", "failed"] {
        let tool = json!({"type":"tool","name":"subagent","state":{"status":status,
            "input":{"description":"Check build","prompt":"Preserve this entire task","agent":"explore"},
            "output":"sessionID: ses_one\nThe subagent is working in the background (sessionID: ses_one). You will receive a <background-result kind=\"subagent\"> message.",
            "error":if status=="failed" {json!("Start rejected")}else{Value::Null}}});
        let original = tool.clone();
        let ctx = egui::Context::default();
        let frame = disclosure_frame(&ctx, "Preserve this entire task", |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                transcript_style(ui);
                render_tool_row_active(ui, &tool, None, TOOL_BACKGROUND, false);
            });
        });
        fn collect(
            shape: &egui::Shape,
            texts: &mut Vec<String>,
            rects: &mut Vec<egui::epaint::RectShape>,
        ) {
            match shape {
                egui::Shape::Text(text) => texts.push(text.galley.text().to_owned()),
                egui::Shape::Rect(rect) => rects.push(rect.clone()),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        collect(shape, texts, rects);
                    }
                }
                _ => {}
            }
        }
        let mut texts = vec![];
        let mut rects = vec![];
        for shape in &frame.shapes {
            collect(&shape.shape, &mut texts, &mut rects);
        }
        let text = texts.join("\n");
        let title_color = if status == "failed" {
            RED
        } else {
            subagent_results::ACCENT
        };
        assert!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.text() == format!("Subagent \"Check build\" ses_one {}",crate::tr!("Start"))
                && text.galley.job.sections.iter().all(|section| section.format.color == title_color))));
        for expected in [
            crate::tr!("Start"),
            "Check build",
            "Preserve this entire task",
        ] {
            assert!(text.contains(expected), "{expected}: {text}");
        }
        for expected in ["agent: explore", "Preserve this entire task"] {
            assert!(
                texts.iter().any(|text| text == expected),
                "{expected}: {text}"
            );
        }
        assert!(!text.contains("\"prompt\""));
        assert!(!text.contains("<background-result"));
        assert!(!text.contains("The subagent is working"));
        assert!(!text.contains("sessionID:"));
        assert_eq!(
            texts.iter().filter(|text| text.contains("ses_one")).count(),
            1
        );
        let disclosure = ctx.data_mut(|data| {
            data.get_temp::<egui::Rect>(egui::Id::new("test-subagent-disclosure"))
                .unwrap()
        });
        assert_eq!(
            frame
                .shapes
                .iter()
                .filter(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.pos.y+text.galley.rect.height()<=disclosure.top()
                && text.galley.text().chars().any(|c|c.is_ascii_alphanumeric())))
                .count(),
            1,
            "only one heading above Prompt"
        );
        assert!(!text.contains(egui_phosphor::regular::CHECK));
        assert!(!text.contains(crate::tr!("Rückmeldung")));
        if status == "failed" {
            assert!(text.contains("Start rejected"));
        }
        let panel = rects
            .iter()
            .find(|r| r.fill == subagent_results::BACKGROUND)
            .unwrap();
        assert_eq!(panel.stroke.width, 0.0);
        let marker = rects
            .iter()
            .find(|r| r.fill == subagent_results::ACCENT && r.rect.width() == USER_MARKER_WIDTH)
            .unwrap();
        assert_eq!(marker.rect.left_top(), panel.rect.left_top());
        assert_eq!(marker.rect.bottom(), panel.rect.bottom());
        assert_eq!(tool, original);
    }
}

#[test]
fn subagent_start_formats_encoded_fields_and_preserves_unknown_and_partial_input() {
    let input = json!({"agent":"general", "description":"Check \"build\"",
        "prompt":"First line\nSecond line\twith \"quotes\" and \\path",
        "model":"provider/model", "custom":{"enabled":true}, "empty":"", "flag":false});
    for input in [input.clone(), json!(input.to_string())] {
        let fields = subagent_results::start_input(&input);
        for expected in [
            "agent: general",
            "First line\nSecond line\twith \"quotes\" and \\path",
            "model: provider/model",
            "custom: {\n  \"enabled\": true\n}",
            "empty: ",
            "flag: false",
        ] {
            assert!(fields.iter().any(|field| field == expected), "{fields:?}");
        }
    }
    for text in ["{\"prompt\":\"partial", "native input", "\"quoted text\""] {
        assert_eq!(subagent_results::start_input(&json!(text)), vec![text]);
    }
    assert!(subagent_results::start_input(&Value::Null).is_empty());
}

#[test]
fn subagent_delivery_is_not_a_new_user_turn() {
    let app = crate::tests::fixture();
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    for role in ["synthetic", "user"] {
        let rows = [
            json!({"type":"assistant","parts":[{"type":"tool","name":"read","state":{"status":"running"}}]}),
            json!({"type":role,"text":"<background-result kind='subagent' state='completed'>Done</background-result>"}),
        ].into_iter().enumerate().map(|(index, message)| TranscriptRow::Message(command,
            Arc::new(ArchivedMessage { sequence:index as u64, sample_revision:1, captured_unix_ms:1, message })))
            .collect::<Vec<_>>();
        let display = display_rows(&rows, false);
        assert!(matches!(&display[0], DisplayRow::Activity(items) if items[0].running()));
        assert!(ordering::completed_activity_turns(&rows)
            .iter()
            .all(|completed| !completed));
    }
}

#[test]
fn subagent_start_projects_transport_metadata_without_xml_guidance() {
    let output="sessionID: ses_123456\nThe subagent is working in the background (sessionID: ses_123456). You will receive a\n<background-result kind=\"subagent\"> message when it goes idle.";
    let input = json!({"description":"bla blupp","prompt":"Keep <custom>literal</custom>"});
    assert_eq!(
        subagent_results::start_session(&input, output),
        "ses_123456"
    );
    assert_eq!(subagent_results::start_output(output), "ses_123456");
    assert_eq!(
        subagent_results::heading("bla blupp", "ses_123456", "Start"),
        "Subagent \"bla blupp\" ses_123456 Start"
    );
    assert_eq!(
        subagent_results::start_input(&input),
        vec!["Keep <custom>literal</custom>"]
    );
    assert_eq!(
        subagent_results::start_output("Unknown native output"),
        "Unknown native output"
    );
    assert_eq!(
        subagent_results::start_session(&json!({"sessionID":"ses_existing"}), output),
        "ses_existing"
    );
}
