#[test]
fn shell_call_has_one_gray_call_line_and_no_output_preview() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    ctx.style_mut(|style| style.animation_time = 0.0);
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    let entry = ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":"tool-message","type":"assistant","agent":"build","model":{"id":"gpt-6.2-sol"},"time":{"created":0,"completed":3400},"content":[{"id":"shell-1","type":"tool","name":"shell","state":{"status":"completed","input":{"command":"cargo build"},"content":[{"type":"text","text":"Finished successfully"}]}}]}),
    };
    fn collect(shape: &egui::epaint::Shape, texts: &mut Vec<(String, Color32)>, gray: &mut bool) {
        match shape {
            egui::epaint::Shape::Text(text) => {
                for section in &text.galley.job.sections {
                    texts.push((
                        text.galley.job.text[section.byte_range.clone()].to_string(),
                        section.format.color,
                    ));
                }
            }
            egui::epaint::Shape::Rect(rect) => *gray |= rect.fill == TOOL_BACKGROUND,
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, texts, gray);
                }
            }
            _ => {}
        }
    }
    let mut rect = egui::Rect::NOTHING;
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            rect = message(ui, &mut app, command, &entry, false).rect;
        });
    });
    let mut texts = Vec::new();
    let mut gray = false;
    for shape in &output.shapes {
        collect(&shape.shape, &mut texts, &mut gray);
    }
    assert!(!gray);
    assert!(
        texts
            .iter()
            .any(|(t, c)| t.contains("shell cargo build") && *c == MUTED),
        "{texts:?}"
    );
    let height = ctx.fonts_mut(|f| f.row_height(&FontId::monospace(CLI_FONT_SIZE)));
    assert!(
        (rect.height() - height - 8.0).abs() <= 1.0,
        "One call row: {rect:?}, line {height}"
    );
    assert!(
        texts
            .iter()
            .all(|(t, _)| !t.contains("Finished successfully")),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|(t, _)| t.contains("Original")
            || t.contains("Tooldaten")
            || t == "Eingabe"
            || t == "Ausgabe"
            || t == "build"
            || t.contains("gpt-6.2-sol")
            || t.contains("3.4 s")),
        "{texts:?}"
    );
}
#[test]
fn only_factory_prompts_have_a_petrol_bar_not_git_tool_blocks() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let command = {
        let command = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0];
        let spec = command.agent_spec.as_mut().unwrap();
        spec.role = "reviewer".into();
        spec.manual_turn = false;
        command.id
    };
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            message(ui, &mut app, command, &ArchivedMessage {
                sequence: 1, sample_revision: 1, captured_unix_ms: 1,
                message: json!({"id":agent_message_id(command),"type":"user","text":"Review this"}),
            }, false);
            factory_step(ui, "git", "Factory · Git Merge", "git merge-tree");
        });
    });
    fn bars(shape: &egui::epaint::Shape) -> usize {
        match shape {
            egui::epaint::Shape::Vec(children) => children.iter().map(bars).sum(),
            egui::epaint::Shape::Rect(rect) if rect.fill == PETROL && rect.rect.width() == 6.0 => 1,
            _ => 0,
        }
    }
    assert_eq!(
        output
            .shapes
            .iter()
            .map(|shape| bars(&shape.shape))
            .sum::<usize>(),
        1
    );
}

#[test]
fn transcript_bars_follow_prompt_origin_not_factory_instructions() {
    for (role, original, manual, own_message, expected) in [
        ("", Some("Mein Intent"), false, true, BLUE),
        ("implementer", None, false, true, BLUE),
        ("implementer", Some(""), false, true, PETROL),
        ("implementer", Some(""), true, true, BLUE),
        ("merger", Some("Mein Intent"), false, true, BLUE),
        ("merger", Some(""), false, true, PETROL),
        ("reviewer", None, false, false, BLUE),
    ] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let command = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0];
        let spec = command.agent_spec.as_mut().unwrap();
        spec.role = role.into();
        spec.manual_turn = manual;
        spec.user_prompt = original.map(str::to_owned);
        let command = command.id;
        let id = if own_message {
            agent_message_id(command)
        } else {
            "native-user-message".into()
        };
        let entry = ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message: json!({"id":id,"type":"user","text":"Mein Intent\nFactory workflow handoff:"}),
        };
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                message(ui, &mut app, command, &entry, false);
            });
        });
        fn markers(shape: &egui::epaint::Shape, colors: &mut Vec<Color32>) {
            match shape {
                egui::epaint::Shape::Vec(children) => {
                    children.iter().for_each(|shape| markers(shape, colors))
                }
                egui::epaint::Shape::Rect(rect)
                    if rect.rect.width() == USER_MARKER_WIDTH
                        && (rect.fill == BLUE || rect.fill == PETROL) =>
                {
                    colors.push(rect.fill)
                }
                _ => (),
            }
        }
        let mut colors = Vec::new();
        output
            .shapes
            .iter()
            .for_each(|shape| markers(&shape.shape, &mut colors));
        assert_eq!(
            colors,
            [expected],
            "{role:?} {original:?} manual={manual} own_message={own_message}"
        );
    }
}

#[test]
fn input_background_and_six_point_marker_share_the_exact_line_grid() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    let mut height = 0.0;
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            transcript_style(ui);
            height = line_height(ui);
            message(
                ui,
                &mut app,
                command,
                &ArchivedMessage {
                    sequence: 1,
                    sample_revision: 1,
                    captured_unix_ms: 1,
                    message: json!({"id":"input","type":"user","text":"Erste Zeile\nZweite Zeile"}),
                },
                false,
            );
        });
    });
    fn collect(
        shape: &egui::epaint::Shape,
        rects: &mut Vec<(egui::Rect, Color32)>,
        text_top: &mut Option<f32>,
    ) {
        match shape {
            egui::epaint::Shape::Rect(rect) => rects.push((rect.rect, rect.fill)),
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, rects, text_top);
                }
            }
            egui::epaint::Shape::Text(text) if text.galley.job.text.contains("Erste Zeile") => {
                *text_top = Some(text.pos.y)
            }
            _ => {}
        }
    }
    let mut rects = Vec::new();
    let mut text_top = None;
    for shape in &output.shapes {
        collect(&shape.shape, &mut rects, &mut text_top);
    }
    let background = rects
        .iter()
        .find(|(_, color)| *color == USER_BACKGROUND)
        .unwrap()
        .0;
    let marker = rects.iter().find(|(_, color)| *color == BLUE).unwrap().0;
    assert_eq!(marker.top(), background.top());
    assert_eq!(marker.bottom(), background.bottom());
    assert_eq!(marker.left(), background.left());
    assert_eq!(marker.width(), 6.0);
    assert!(
        (background.height() - 4.0 * height).abs() <= 1.0,
        "Two text rows + two blank rows: {background:?}, line {height}"
    );
    assert!(
        (text_top.unwrap() - background.top() - height).abs() <= 1.0,
        "One colored blank row before input text"
    );
}
#[test]
fn cli_lines_have_no_extra_vertical_gap() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            transcript_style(ui);
            markdown(ui, &mut app, "erste  \nzweite  \ndritte");
        });
    });
    fn collect(shape: &egui::epaint::Shape, lines: &mut Vec<(String, f32)>) {
        match shape {
            egui::epaint::Shape::Text(text) => {
                lines.push((text.galley.job.text.clone(), text.pos.y))
            }
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, lines);
                }
            }
            _ => {}
        }
    }
    let mut lines = Vec::new();
    for shape in &output.shapes {
        collect(&shape.shape, &mut lines);
    }
    let positions = ["erste", "zweite", "dritte"]
        .map(|needle| lines.iter().find(|(text, _)| text == needle).unwrap().1);
    for pair in positions.windows(2) {
        let step = pair[1] - pair[0];
        assert!(
            (CLI_FONT_SIZE..=CLI_FONT_SIZE * 1.4).contains(&step),
            "Expected compact {CLI_FONT_SIZE}pt monospace rows, got {step}pt"
        );
    }
}
#[test]
fn reads_real_v2_text_reasoning_and_nested_tool_result_shapes() {
    let value = json!({"type":"assistant","agent":"build","model":{"id":"test"},"content":[
        {"type":"reasoning","text":"Überlegung"},
        {"type":"tool","name":"shell","state":{"status":"completed","input":{"command":"cargo test"},"content":[{"type":"text","text":"11 tests passed"}]}},
        {"type":"text","text":"**Ergebnis**\n\n- Fertig\n\n```sh\ncargo test\n```"}
    ]});
    let content = parts(&value);
    assert_eq!(content.len(), 3);
    assert_eq!(content[0], Part::Reasoning("Überlegung"));
    let Part::Tool(tool) = content[1] else {
        panic!("Expected V2 tool");
    };
    assert_eq!(tool_name(tool), "shell");
    assert_eq!(tool_status(tool), "completed");
    assert_eq!(tool_input(tool)["command"], "cargo test");
    assert_eq!(tool_output(tool), "11 tests passed");
    assert!(matches!(content[2],Part::Text(text) if text.contains("**Ergebnis**")));
}
#[test]
fn legacy_parts_and_top_level_text_remain_readable_without_duplication() {
    let value = json!({"text":"Hallo","parts":[{"type":"text","text":"Hallo"},{"type":"tool","tool":"read","input":{"path":"a.rs"},"output":"Dateiinhalt"}]});
    let content = parts(&value);
    assert_eq!(content.len(), 2);
    let Part::Tool(tool) = content[1] else {
        panic!("Expected tool");
    };
    assert_eq!(tool_name(tool), "read");
    assert_eq!(tool_output(tool), "Dateiinhalt");
}
#[test]
fn repeated_text_parts_are_not_silently_removed() {
    let value = json!({"type":"assistant","content":[{"type":"text","text":"Noch einmal"},{"type":"text","text":"Noch einmal"}]});
    assert_eq!(
        parts(&value),
        vec![Part::Text("Noch einmal"), Part::Text("Noch einmal")]
    );
}
#[test]
fn orchestrator_json_is_highlighted_without_changing_the_capture() {
    let mut app = crate::tests::fixture();
    let command = {
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.commands[0].agent_spec.as_mut().unwrap().role = "orchestrator".into();
        snapshot.commands[0].id
    };
    let code = r#"{"intent_title":"OpenCode-Zusammenfassungen korrekt darstellen","extra":[true,-2,null,"**literal**"]}"#;
    let entry = ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"type":"assistant","finish":"stop","content":[{"type":"text","text":code}]}),
    };
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            message_content(
                ui,
                &mut app,
                command,
                &Arc::new(entry.clone()),
                false,
                None,
                true,
                false,
            );
        });
    });
    let job = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == code => Some(&text.galley.job),
            _ => None,
        })
        .expect("Original JSON must remain visible, including Markdown characters");
    let first = job.sections[0].format.color;
    assert!(job
        .sections
        .iter()
        .any(|section| section.format.color != first));
    assert!(!is_json_document("{\"intent_title\":"));
    assert!(!is_json_document("{} zusätzliche Erläuterung"));
}

#[test]
fn unlabelled_rust_snippet_renders_multiple_syntax_colors() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let code = "let prompt = embedded_prompt!(\"orchestrator/recovery-approval.md\");";
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            transcript_style(ui);
            markdown(ui, &mut app, &format!("```\n{code}\n```"));
        });
    });
    let job = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == code => Some(&text.galley.job),
            _ => None,
        })
        .unwrap();
    let first = job.sections[0].format.color;
    assert!(job
        .sections
        .iter()
        .any(|section| section.format.color != first));
}

#[test]
fn shell_activity_highlights_rust_without_rewriting_output() {
    let ctx = egui::Context::default();
    let command = "sed -n '750,780p' app.rs; rg -n 'pub fn set_project' store.rs";
    // The only complete Rust signature is in a numbered search match.
    let source =
        "\n        self.settings_dirty = true;\n    }\n459:    pub fn set_project(&self) {\n";
    let log = "12:34 Compiling factory-gui\nFinished successfully";
    for (contents, colored) in [(source, true), (log, false)] {
        let tool = json!({"name":"shell", "state":{
            "status":"completed", "input":{"command":command},
            "content":[{"type":"text", "text":contents}]
        }});
        let native = json!({"type":"shell", "command":command, "output":{"output":contents}});
        let background = json!({"type":"synthetic", "content":[{"type":"text", "text":format!(
            "<background-result kind=\"shell\" command=\"{command}\">\n{contents}\n</background-result>"
        )}]});
        for (index, expected) in [contents, contents, contents.trim_matches('\n')]
            .into_iter()
            .enumerate()
        {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    transcript_style(ui);
                    match index {
                        0 => tool_row(ui, &tool),
                        1 => native_activity(ui, &native, None, TOOL_BACKGROUND),
                        _ => native_activity(ui, &background, None, TOOL_BACKGROUND),
                    }
                });
            });
            let shape = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == expected => Some(text),
                    _ => None,
                })
                .expect("original shell output should be painted");
            let sections = &shape.galley.job.sections;
            assert!(sections
                .iter()
                .all(|section| section.format.font_id == FontId::monospace(CLI_FONT_SIZE)));
            if colored {
                assert!(sections
                    .iter()
                    .any(|section| section.format.color != sections[0].format.color));
                assert_eq!(shape.override_text_color, None);
            } else {
                assert!(sections
                    .iter()
                    .all(|section| section.format.color == TOOL_OUTPUT));
            }
        }
    }
}
