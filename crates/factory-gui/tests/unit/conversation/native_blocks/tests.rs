use super::*;
use serde_json::json;
use std::collections::BTreeSet;

#[test]
fn retry_warning_renders_the_native_error_instead_of_the_empty_assistant_json() {
    let detail = "Connection lost while reading the response: ECONNRESET";
    let retry = serde_json::json!({"type":"assistant","id":"msg_retry","agent":"build",
        "content":[],"model":{"id":"gpt-6.2-sol"},"time":{"created":1796666789420u64},
        "retry":{"at":1796677127832u64,"attempt":2,
            "error":{"type":"provider.transport","message":detail,"status":200}}});
    let mut malformed = retry.clone();
    malformed["retry"]["attempt"] = "2".into();
    let heading = crate::tr!("Modellanfrage: Wiederholung geplant (Versuch {})", 2);
    let mut app = crate::tests::fixture();
    for (value, styled) in [(retry, true), (malformed, false)] {
        let entry = ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message: value,
        };
        let command = CommandId::new();
        let text = painted(
            |ui| {
                message(ui, &mut app, command, &entry, false);
            },
            egui::vec2(820.0, 560.0),
        );
        assert_eq!(
            text.iter()
                .any(|t| t.galley.text().starts_with(heading.as_str())
                    && t.galley
                        .job
                        .sections
                        .iter()
                        .all(|section| section.format.color == AMBER)),
            styled
        );
        assert!(text.iter().any(|t| t.galley.text().contains(detail)));
        assert_eq!(
            text.iter().any(|t| t.galley.text().contains("msg_retry")),
            !styled
        );
        assert!(!text
            .iter()
            .any(|t| t.galley.text() == crate::tr!("OpenCode-Details")));
    }
}

#[test]
fn intentional_step_interruption_is_not_a_model_or_turn_failure() {
    let mut app = crate::tests::fixture();
    let command = CommandId::new();
    for interrupted in [true, false] {
        let detail = if interrupted {
            "Step interrupted"
        } else {
            "Connection interrupted: ECONNRESET"
        };
        let error = json!({"message":detail,"type":"provider.transport","status":200});
        for value in [
            json!({"type":"assistant","id":"msg_interrupt","content":[],"error":error}),
            json!({"type":"idle","id":"idle_interrupt","time":{"created":1},
                "outcome":if interrupted {"interrupted"} else {"failed"},"error":error}),
            json!({"type":"assistant","id":"msg_marker","content":[{"type":"text","text":"Reply"}],
                "_factory_turn_marker":{"type":"idle","id":"idle_marker","time":{"created":1},
                    "outcome":if interrupted {"interrupted"} else {"failed"},"error":error}}),
        ] {
            let entry = ArchivedMessage {
                sequence: 1,
                sample_revision: 1,
                captured_unix_ms: 1,
                message: value,
            };
            let text = painted(
                |ui| {
                    message(ui, &mut app, command, &entry, false);
                },
                egui::vec2(820.0, 720.0),
            );
            let has = |label: &str, color| {
                text.iter().any(|t| {
                    t.galley.text().starts_with(label)
                        && t.galley
                            .job
                            .sections
                            .iter()
                            .all(|section| section.format.color == color)
                })
            };
            assert_eq!(has(crate::tr!("Unterbrochen"), MUTED), interrupted);
            assert_eq!(
                has(crate::tr!("Modellanfrage fehlgeschlagen"), RED)
                    || has(crate::tr!("Turn fehlgeschlagen"), RED),
                !interrupted
            );
            assert_eq!(
                text.iter().any(|t| t.galley.text().contains(detail)),
                !interrupted
            );
            assert!(!text
                .iter()
                .any(|t| t.galley.text() == crate::tr!("OpenCode-Details")));
            if interrupted {
                let lines: Vec<_> = text.iter().map(|t| t.galley.text()).collect();
                assert_eq!(
                    lines,
                    if entry.message["content"]
                        .as_array()
                        .is_some_and(|v| !v.is_empty())
                    {
                        vec!["Reply", crate::tr!("Unterbrochen")]
                    } else {
                        vec![crate::tr!("Unterbrochen")]
                    }
                );
            }
        }
    }
}

#[test]
fn model_notices_are_single_lines_opening_the_full_payload_directly() {
    let error = json!({"message":"Provider unavailable", "type":"provider.internal", "status":200,
        "response":{"body":"{\"error\":{\"code\":\"server_error\",\"param\":null}}"},
        "extra":["provider extension"]});
    let retry = json!({"type":"assistant", "id":"retry-id", "content":[],
        "retry":{"attempt":3, "at":1796677127832u64, "error":error.clone()}});
    let failure = json!({"type":"assistant", "id":"failure-id", "content":[], "error":error});
    for (value, color, heading) in [
        (
            retry,
            AMBER,
            crate::tr!("Modellanfrage: Wiederholung geplant (Versuch {})", 3),
        ),
        (
            failure,
            RED,
            crate::tr!("Modellanfrage fehlgeschlagen").to_owned(),
        ),
    ] {
        let ctx = egui::Context::default();
        let mut app = crate::tests::fixture();
        let command = CommandId::new();
        let entry = ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message: value,
        };
        let mut time = 0.0;
        let mut draw = |events| {
            time += 0.25;
            ctx.run(
                egui::RawInput {
                    time: Some(time),
                    ..crate::tests::frame_input(egui::vec2(820.0, 720.0), events)
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        message(ui, &mut app, command, &entry, false);
                    });
                    show_transcript_dialog(ctx);
                },
            )
        };
        let text = |output: &egui::FullOutput| {
            let lines = crate::tests::frame_text(&output);
            lines.join("\n")
        };
        let position = |output: &egui::FullOutput, label: &str| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text().starts_with(label) => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {label}"))
        };
        let click = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let closed = draw(vec![]);
        assert!(closed
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text().starts_with(&heading) && t.galley.rows.len() == 1
                && t.galley.job.sections.iter().all(|s| s.format.color == color))));
        assert!(!closed
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
            if r.fill == TOOL_BACKGROUND || r.fill == FACTORY_FAILURE_BACKGROUND)));
        assert!(text(&closed).contains("Provider unavailable"));
        assert!(!text(&closed).contains("provider.internal"));
        assert!(!text(&closed).contains(crate::tr!("OpenCode-Details")));
        let open = position(&closed, &heading);
        let hovered = draw(vec![egui::Event::PointerMoved(open)]);
        assert_eq!(
            hovered.platform_output.cursor_icon,
            egui::CursorIcon::PointingHand
        );
        draw(vec![click(open, true)]);
        draw(vec![click(open, false)]);
        let output = draw(vec![]);
        let dialog = text(&output);
        assert!(dialog.contains(crate::tr!("Technische Details")));
        assert!(dialog.contains("code: server_error"));
        assert!(dialog.contains("1: provider extension"));
        assert!(!dialog.contains("\"error\":"));
        let payload_pos = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().contains("code: server_error") => {
                    Some(t.pos)
                }
                _ => None,
            })
            .expect("technical payload text");
        assert!(output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
            if r.fill == Color32::BLACK && r.rect.contains(payload_pos))));
    }
}

#[test]
fn recovered_notices_disappear_without_mutating_archives_or_other_sessions() {
    let command = CommandId::new();
    let other = CommandId::new();
    let entry = |sequence, message| {
        Arc::new(ArchivedMessage {
            sequence,
            sample_revision: 1,
            captured_unix_ms: sequence,
            message,
        })
    };
    let retry = json!({"type":"assistant","content":[{"type":"text","text":""}],
        "retry":{"attempt":2,"at":1,"error":{"message":"Transport lost"}}});
    let failure = json!({"type":"assistant","content":[],"error":{"message":"Transport lost"}});
    let original = vec![
        (command, entry(1, retry.clone())),
        (command, entry(2, failure.clone())),
        (other, entry(3, failure.clone())),
        (command, entry(4, json!({"type":"user","text":"Continue"}))),
        (command, entry(5, json!({"type":"assistant","content":[]}))),
    ];
    let mut display = original.clone();
    fold_recovered_notices(&mut display);
    assert_eq!(
        display.len(),
        5,
        "A new prompt or empty step is not recovery"
    );
    display.push((
        command,
        entry(6, json!({"type":"assistant","text":"Working again"})),
    ));
    fold_recovered_notices(&mut display);
    assert_eq!(display.len(), 4);
    assert_eq!(display[0].0, other);
    assert_eq!(display[0].1.message, failure);
    assert_eq!(original[0].1.message, retry);
    assert_eq!(original[1].1.message, failure);
    let mut retained = vec![
        (
            command,
            entry(
                1,
                json!({"type":"assistant","text":"Partial answer","error":{"message":"Lost"}}),
            ),
        ),
        (
            command,
            entry(
                2,
                json!({"type":"assistant","content":[
            {"type":"tool","state":{"status":"completed"}}]}),
            ),
        ),
    ];
    fold_recovered_notices(&mut retained);
    assert_eq!(retained.len(), 2);
    assert_eq!(retained[0].1.message["text"], "Partial answer");
    assert!(retained[0].1.message["error"].is_null());
}

#[test]
fn file_reads_are_marked_without_coloring_patch_or_directory_output() {
    let captured = "Read file crates/factoryd/src/store/project_sync.rs, lines 25-26\n25:         }\n26:         assert!(ready);";
    let label = crate::tr!("Dateiinhalt · nur gelesen");
    for (name, output, marked) in [
        ("read", captured, true),
        ("read", "Read file empty.txt, 0 lines", true),
        (
            "read",
            "Read directory crates, entries 1-2\nfactory-core/",
            false,
        ),
        (
            "patch",
            "Success. Updated the following files:\nM src/main.rs",
            false,
        ),
        ("shell", captured, false),
    ] {
        let part = serde_json::json!({"type":"tool","name":name,"state":{
            "status":"completed", "content":[{"type":"text","text":output}]
        }});
        let shown = painted(|ui| tool_row(ui, &part), egui::vec2(820.0, 560.0));
        assert_eq!(shown.iter().any(|text| text.galley.text() == label), marked);
        assert!(shown.iter().any(|text| text.galley.text() == output));
    }
}

#[test]
fn proven_factory_interview_prefix_folds_with_empty_metadata_but_the_user_question_never_does() {
    let app = crate::tests::fixture();
    let mut spec = app.snapshot.as_ref().unwrap().commands[0]
        .agent_spec
        .clone()
        .unwrap();
    spec.prompt.clear();
    spec.user_prompt = None;
    spec.discussion = true;
    spec.factory_handoff = true;
    spec.manual_turn = true;
    let user = "okay dann ist das gesamtkonzept klar und kann umgesetzt werden?";
    let text = format!("{}\n\n{user}", embedded_prompt!("discussion/input.md"));
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let shown = painted(
            |ui| {
                prompt(
                    ui,
                    &mut CommonMarkCache::default(),
                    &text,
                    Some(&spec),
                    true,
                    &mut |_, _| {},
                );
            },
            size,
        );
        assert!(shown.iter().any(|text| text.galley.job.text == user));
        assert!(shown
            .iter()
            .any(|text| text.galley.job.text == crate::tr!("Zusätzliche Anweisungen")));
        assert!(!shown
            .iter()
            .any(|text| text.galley.job.text.contains("For an interview")));
        let ordinary = painted(
            |ui| {
                prompt(
                    ui,
                    &mut CommonMarkCache::default(),
                    &text,
                    Some(&spec),
                    false,
                    &mut |_, _| {},
                );
            },
            size,
        );
        assert!(
            ordinary
                .iter()
                .any(|value| value.galley.job.text.contains("For an interview")),
            "A user quotation without native Factory provenance must not be collapsed"
        );
    }
}

#[test]
fn cross_device_read_status_question_has_the_same_renderer_even_without_answer_metadata() {
    let text="Factory kennt heute keine persönlichen Nutzerkonten: Desktop und Android melden sich mit Geräteschlüsseln an. Wer soll den Lesestatus einer Inbox-Meldung teilen?";
    let part = serde_json::json!({"type":"tool","name":"question","state":{
        "status":"completed","input":{"questions":[{"header":"Geräteübergreifend gelesen",
            "question":text,"options":[
                {"label":"Alle an dieser Factory","description":"Ein gemeinsamer Lesestatus für alle berechtigten Desktop- und Android-Clients derselben Factory."},
                {"label":"Nur gekoppelte Geräte","description":"Andere Personen behalten ihren eigenen Lesestatus."}]}]},
        "content":[{"type":"text","text":format!("User has answered your questions: \"{text}\"=\"Alle an dieser Factory\". You can now continue with the user's answers in mind.")}]}});
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let shown = painted(|ui| assert!(question(ui, &part)), size);
        assert!(shown.iter().any(|shape| shape.galley.job.text == text
            && shape
                .galley
                .job
                .sections
                .iter()
                .all(|section| section.format.color == TEXT)));
        assert!(shown
            .iter()
            .any(|shape| shape.galley.job.text.contains("User has answered")
                && shape
                    .galley
                    .job
                    .sections
                    .iter()
                    .all(|section| section.format.color == Color32::WHITE)));
    }
}

fn painted(mut draw: impl FnMut(&mut egui::Ui), size: egui::Vec2) -> Vec<egui::epaint::TextShape> {
    let ctx = egui::Context::default();
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
    let output = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            transcript_style(ui);
            draw(ui);
        });
    });
    output
        .shapes
        .into_iter()
        .filter_map(|shape| match shape.shape {
            egui::Shape::Text(text) => Some(text),
            _ => None,
        })
        .collect()
}

#[test]
fn native_question_answer_names_only_the_recorded_answering_agent() {
    let mut part = serde_json::json!({"type":"tool","name":"question","state":{
        "status":"completed","input":{"questions":[{"question":"Which?","options":[{"label":"A"}]}]},
        "metadata":{"answers":[["A"]]},"output":"Additional native output"}});
    part["factory_answer_reason"] = "The intent explicitly selects A.".into();
    for agent in [None, Some(""), Some("Orchestrator")] {
        if let Some(agent) = agent {
            part["factory_answer_agent"] = agent.into();
        }
        let text = painted(|ui| assert!(question(ui, &part)), egui::vec2(820.0, 900.0));
        let heading = if agent == Some("Orchestrator") {
            crate::tr!("Antwort (durch {agent})", agent = "Orchestrator")
        } else {
            crate::tr!("Antwort").to_owned()
        };
        assert_eq!(
            text.iter()
                .filter(|shape| shape.galley.job.text == heading)
                .count(),
            1
        );
        assert!(text
            .iter()
            .any(|shape| shape.galley.job.text == "Additional native output"));
        assert!(text.iter().any(|shape| shape.galley.job.text == "A"));
        let reason = crate::tr!(
            "Begründung: {reason}",
            reason = "The intent explicitly selects A."
        );
        assert_eq!(
            text.iter()
                .filter(|shape| shape.galley.job.text == reason)
                .count(),
            usize::from(agent == Some("Orchestrator"))
        );
    }
}

#[test]
fn native_question_structures_heading_options_and_answer_without_losing_content() {
    let question_text = "Offene Fälle nach dem Umstieg anzeigen?";
    let answer = "Nur neue Fälle anzeigen";
    let output=format!("User has answered your questions: \"{question_text}\"=\"{answer}\". You can now continue with the user's answers in mind.");
    let part = serde_json::json!({"type":"tool","name":"question","state":{
        "status":"completed","input":{"questions":[{"header":"Offene Fälle beim Umstieg",
            "question":question_text,"options":[
                {"label":"Offene Fälle wieder anzeigen","description":"Bestehende Fragen erhalten."},
                {"label":answer,"description":"Vorhandene Historie bleibt erhalten."}]}]},
        "metadata":{"answers":[[answer]]},"content":[{"type":"text","text":output}]}});
    for size in [
        egui::vec2(360.0, 1600.0),
        egui::vec2(820.0, 900.0),
        egui::vec2(1440.0, 1000.0),
    ] {
        let text = painted(|ui| assert!(question(ui, &part)), size);
        for (expected, color) in [
            (question_text, TEXT),
            ("Offene Fälle beim Umstieg", EMPHASIS),
            ("Bestehende Fragen erhalten.", MUTED),
            ("Vorhandene Historie bleibt erhalten.", MUTED),
        ] {
            let shape = text
                .iter()
                .find(|text| text.galley.job.text == expected)
                .unwrap();
            assert!(shape
                .galley
                .job
                .sections
                .iter()
                .all(|section| section.format.color == color));
        }
        let find = |value: &str| {
            text.iter()
                .find(|shape| shape.galley.job.text == value)
                .unwrap()
        };
        let heading = find("Offene Fälle beim Umstieg");
        let body = find(question_text);
        let options = find(crate::tr!("Optionen"));
        let option = find("Offene Fälle wieder anzeigen");
        let description = find("Bestehende Fragen erhalten.");
        let reply = find(crate::tr!("Antwort"));
        let selected = find(answer);
        assert!(heading.pos.y < body.pos.y && body.pos.y < options.pos.y);
        assert!(options.pos.y < option.pos.y && option.pos.y < description.pos.y);
        assert!(option.pos.x > options.pos.x && description.pos.x == option.pos.x);
        assert!(reply.pos.y > selected.pos.y);
        assert!(selected
            .galley
            .job
            .sections
            .iter()
            .all(|section| section.format.color == GREEN));
        for shape in &text {
            assert!(
                shape.pos.x + shape.galley.size().x <= size.x + 1.0,
                "Text must wrap at {size:?}: {}",
                shape.galley.job.text
            );
        }
        assert!(text.iter().any(|text| text.galley.job.text == answer
            && text
                .galley
                .job
                .sections
                .iter()
                .all(|section| section.format.color == Color32::WHITE)));
        assert!(!text
            .iter()
            .any(|text| text.galley.job.text.contains("You can now continue")));
        let mut unusual = part.clone();
        unusual["state"]["content"] =
            serde_json::json!([{"type":"text","text":"Unbekannte native Zusatzausgabe"}]);
        let text = painted(|ui| assert!(question(ui, &unusual)), size);
        assert!(text
            .iter()
            .any(|text| text.galley.job.text == "Unbekannte native Zusatzausgabe"));
    }
    let mut unknown = part;
    unknown["state"]["input"]["future"] = "Never hide unknown fields".into();
    painted(
        |ui| assert!(!question(ui, &unknown)),
        egui::vec2(820.0, 560.0),
    );
}

#[test]
fn native_question_keeps_custom_multiple_empty_answers_and_native_details() {
    let part = serde_json::json!({"name":"question","state":{"status":"completed","input":{"questions":[
        {"header":"Scope","question":"Which scope?","multiple":true,"custom":false,"options":[
            {"label":"All","description":"Include everything."},{"label":"New","description":"Only new entries."}]},
        {"question":"Anything else?","options":[]},
        {"question":"Optional comment?","options":[]}
    ]},"metadata":{"answers":[["All","New"],["My own answer"],[]],"truncated":true},
        "error":"Original native error","content":[{"type":"text","text":"Original extra output"}]}});
    for size in [egui::vec2(360.0, 1600.0), egui::vec2(1440.0, 1600.0)] {
        let shown = painted(|ui| assert!(question(ui, &part)), size);
        for expected in [
            "Which scope?",
            "Anything else?",
            "Optional comment?",
            "My own answer",
            "multiple: true",
            "custom: false",
            "Original extra output",
            "\"Original native error\"",
            crate::tr!("Keine Antwort gespeichert."),
            crate::tr!(
                "Die erfasste Toolausgabe ist gekürzt; nicht als vollständigen Stand behandeln."
            ),
        ] {
            assert!(
                shown.iter().any(|shape| shape.galley.job.text == expected),
                "Missing {expected}"
            );
        }
        assert_eq!(
            shown
                .iter()
                .filter(|shape| shape.galley.job.text == crate::tr!("Antwort"))
                .count(),
            3
        );
        assert_eq!(
            shown
                .iter()
                .filter(|shape| shape.galley.job.text == egui_phosphor::regular::CHECK)
                .count(),
            2
        );
    }
}

#[test]
fn file_reads_and_loaded_markdown_have_syntax_colors_and_keep_the_exact_capture() {
    let rust="Read file crates/factory-gui/src/app.rs, lines 1900-1902\n1900: pub fn title() -> &'static str {\n1901:     \"Original λ\"\n1902: }\n[Output truncated. Continue reading with offset: 1903]";
    let markdown=format!("Loaded crates/factory-gui/AGENTS.md\n\nInstructions from: /does-not-exist/AGENTS.md\n# Native heading\n\n**Original content** and `source`.\n{}", "- More original text.\n".repeat(900));
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        for (output, path) in [
            (rust, Some("crates/factory-gui/src/app.rs")),
            (markdown.as_str(), None),
        ] {
            let text = painted(|ui| assert!(source(ui, output, path)), size);
            let shape = text
                .iter()
                .find(|text| text.galley.job.text == output)
                .expect("Exact native text, including line numbers and truncation notice");
            let colors = shape
                .galley
                .job
                .sections
                .iter()
                .map(|section| section.format.color.to_array())
                .collect::<BTreeSet<_>>();
            assert!(colors.len() > 1, "Missing source syntax colors at {size:?}");
        }
    }
    painted(
        |ui| {
            assert!(!source(
                ui,
                "Original plain output",
                Some("/unknown.filetype")
            ))
        },
        egui::vec2(820.0, 560.0),
    );
}

#[test]
fn idle_status_is_an_icon_on_the_existing_model_footer_not_a_second_message() {
    for outcome in ["succeeded", "failed", "interrupted"] {
        let command = CommandId::new();
        let body = serde_json::json!({"id":"reply","type":"assistant","text":"Original answer",
            "time":{"created":1000,"completed":2000},"model":{"id":"native-model"}});
        let idle = serde_json::json!({"id":"idle-marker","type":"idle","outcome":outcome,"time":{"created":2001}});
        let original = vec![
            (
                command,
                Arc::new(ArchivedMessage {
                    sequence: 1,
                    sample_revision: 1,
                    captured_unix_ms: 1,
                    message: body,
                }),
            ),
            (
                command,
                Arc::new(ArchivedMessage {
                    sequence: 2,
                    sample_revision: 1,
                    captured_unix_ms: 2,
                    message: idle.clone(),
                }),
            ),
        ];
        let mut display = original.clone();
        fold_turn_outcomes(&mut display);
        assert_eq!(display.len(), 1);
        assert_eq!(display[0].1.message["_factory_turn_marker"], idle);
        assert_eq!(original.len(), 2);
        assert!(
            original[0].1.message.get("_factory_turn_marker").is_none(),
            "Never modify original archive bodies"
        );
        let mut app = crate::tests::fixture();
        let text = painted(
            |ui| {
                super::super::message(ui, &mut app, command, &display[0].1, false);
            },
            egui::vec2(820.0, 560.0),
        );
        let footer = text
            .iter()
            .find(|text| text.galley.job.text.starts_with("native-model"))
            .unwrap();
        let glyph = match outcome {
            "succeeded" => egui_phosphor::regular::CHECK_CIRCLE,
            "failed" => egui_phosphor::regular::WARNING_CIRCLE,
            _ => egui_phosphor::regular::PAUSE_CIRCLE,
        };
        let icon = text
            .iter()
            .find(|text| text.galley.job.text == glyph)
            .unwrap();
        assert!((icon.pos.y - footer.pos.y).abs() <= 3.0);
        assert!(!text
            .iter()
            .any(|text| text.galley.job.text.contains("idle-marker")));
        let mut unknown = original.clone();
        Arc::make_mut(&mut unknown[1].1).message["future"] = "Raw fallback".into();
        fold_turn_outcomes(&mut unknown);
        assert_eq!(unknown.len(), 2, "Unknown marker extensions remain visible");
    }
}

#[test]
fn shared_turn_outcomes_match_android_without_losing_unknown_content() {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../../../shared/opencode-turn-outcomes.json"
    ))
    .unwrap();
    for case in cases.as_array().unwrap() {
        assert_eq!(
            turn_outcome(&case["value"]),
            case["outcome"].as_str(),
            "{}",
            case["name"]
        );
    }
}
