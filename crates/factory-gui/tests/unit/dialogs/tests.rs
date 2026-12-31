#[test]
fn yolo720_question_payload_uses_the_original_option_without_recoding_answers() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../shared/question-answer-utf8.json"
    ))
    .unwrap();
    let question: Question = serde_json::from_value(fixture["question"].clone()).unwrap();
    let mut entry = QuestionAnswer::new(question.clone());
    // Reading existing history must never silently "repair" custom text.
    assert_eq!(
        entry.payload().unwrap().answer,
        question.answer.clone().unwrap()
    );
    entry.values.insert(
        "q0".into(),
        question.external.payload["fields"][0]["options"][0]["value"].clone(),
    );
    let body = entry.payload().unwrap();
    assert_eq!(body.answer, json!({"q0":"Standardlizenz bestätigen"}));
    let mut app = crate::tests::fixture();
    entry.send(&mut app, body);
    let pending = app.settings.pending.last().unwrap();
    assert_eq!(
        pending.path,
        format!("/v1/questions/{}/answer", question.id)
    );
    assert_eq!(
        pending.body["answer"],
        json!({"q0":"Standardlizenz bestätigen"})
    );
    assert_eq!(question.answer.unwrap()["q0"], "Standardlizenz bestÃ¤tigen");
}

#[test]
fn question_images_use_wrapping_preview_tiles_and_preserve_the_draft() {
    for width in [260.0, 900.0] {
        let mut app = crate::tests::fixture();
        let question = app.snapshot.as_ref().unwrap().questions[0].clone();
        let mut entry = QuestionAnswer::new(question);
        entry.values.insert("color".into(), json!("blue"));
        entry.images = (0..3)
            .map(|i| PromptImage {
                name: format!("answer-{i}.png"),
                mime: "image/png".into(),
                data: format!("{i}A=="),
            })
            .collect();
        entry.save_draft(&mut app);
        let ctx = app.backend.context().clone();
        let texture = ctx.load_texture(
            "question-image",
            egui::ColorImage::filled([640, 480], egui::Color32::BLUE),
            Default::default(),
        );
        let keys: Vec<_> = entry
            .images
            .iter()
            .map(|image| format!("draft/{}", image_digest(std::slice::from_ref(image))))
            .collect();
        for key in &keys {
            app.previews.insert(key.clone(), Some(Ok(texture.clone())));
        }
        let frame = |entry: &mut QuestionAnswer, app: &mut App, events, blocked| {
            ctx.run(
                crate::tests::frame_input(egui::vec2(width, 500.0), events),
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| entry.show_images(ui, app, blocked));
                },
            )
        };
        let rect = |kind, name: &str| {
            ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new((kind, name))))
                .unwrap()
        };
        for _ in 0..3 {
            let _ = frame(&mut entry, &mut app, vec![], None);
        }
        let tiles: Vec<_> = entry
            .images
            .iter()
            .map(|image| rect("test-attachment-tile", &image.name))
            .collect();
        assert!(tiles
            .iter()
            .all(|tile| tile.size() == design::ATTACHMENT_SIZE));
        assert_eq!(tiles[0].top(), tiles[1].top());
        if width < 400.0 {
            assert!(tiles[2].top() > tiles[0].bottom());
        } else {
            assert_eq!(tiles[0].top(), tiles[2].top());
        }

        let output = frame(&mut entry, &mut app, vec![], None);
        let text = crate::tests::frame_text(&output);
        assert!(
            !text.iter().any(|line| line.contains("answer-")),
            "Attachment names belong in the tooltip, not beside the preview"
        );
        let thumb = rect("test-image-surface", &keys[0]);
        let _ = frame(
            &mut entry,
            &mut app,
            crate::tests::click_events(thumb.center()),
            None,
        );
        assert!(
            app.image_preview.is_some(),
            "The thumbnail opens the shared image preview"
        );
        assert_eq!(entry.images.len(), 3);
        app.image_preview = None;

        let remove = rect("test-attachment-remove", &entry.images[0].name);
        let _ = frame(
            &mut entry,
            &mut app,
            crate::tests::click_events(remove.center()),
            Some("pending"),
        );
        assert_eq!(
            entry.images.len(),
            3,
            "Pending answers cannot lose attachments"
        );
        let _ = frame(&mut entry, &mut app, vec![], None);
        let _ = frame(
            &mut entry,
            &mut app,
            crate::tests::click_events(remove.center()),
            None,
        );
        assert_eq!(entry.images.len(), 2);
        assert_eq!(entry.images[0].name, "answer-1.png");
        assert!(
            app.image_preview.is_none(),
            "Removing must not open the image preview"
        );
        let draft = &app.settings.question_drafts[0];
        assert_eq!(draft.images, entry.images);
        assert_eq!(draft.values["color"], "blue");
        assert!(
            app.settings.pending.is_empty(),
            "Previewing/removing must not submit an answer"
        );
    }
}

#[test]
fn session_footer_shows_exactly_one_complete_tooltip() {
    for width in [360.0, 900.0, 2400.0] {
        for (interrupt_hint, with_status) in [(false, true), (false, false), (true, false)] {
            let ctx = egui::Context::default();
            let details = "Model / Provider · Runner with a long descriptive name";
            let expected = if with_status {
                format!("Ready · {details}")
            } else {
                details.into()
            };
            let mut footer = SessionPromptFooter {
                interrupt_hint,
                details: details.into(),
                status: with_status.then(|| ("Ready".into(), crate::app::GREEN)),
                ..Default::default()
            };
            let mut draw = |events| {
                ctx.run(
                    crate::tests::frame_input(egui::vec2(width, 200.0), events),
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            footer.row(ui, None);
                        });
                    },
                )
            };
            let mut output = draw(vec![]);
            for _ in 0..3 {
                output = draw(vec![]);
            }
            let target = output
                .shapes
                .iter()
                .find_map(|shape| {
                    if let egui::Shape::Text(text) = &shape.shape {
                        if text.galley.text() == expected {
                            return Some(text.pos + text.galley.size() * 0.5);
                        }
                    }
                    None
                })
                .expect("Footer details must be rendered");
            let text = crate::tests::hover_frame_text(&ctx, target, &mut draw);
            // One label in the row, one complete copy in the tooltip, even when elided.
            assert_eq!(
                text.iter().filter(|line| **line == expected).count(),
                2,
                "width={width}, interrupt={interrupt_hint}, status={with_status}: {text:?}"
            );
        }
    }
}

#[test]
fn session_footer_separates_attachments_from_the_joined_send_button() {
    for width in [360.0, 900.0] {
        for offer_delivery in [false, true] {
            let ctx = egui::Context::default();
            let mut footer = SessionPromptFooter {
                offer_delivery,
                offer_attachments: true,
                ..Default::default()
            };
            let _ = ctx.run(
                crate::tests::frame_input(egui::vec2(width, 200.0), vec![]),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let send = footer.row(ui, Some(("Senden", None))).unwrap();
                        let attachments: egui::Rect = ui
                            .data(|d| d.get_temp(egui::Id::new("test-session-attachments")))
                            .unwrap();
                        assert!(
                            send.rect.left() - attachments.right()
                                >= SessionPromptFooter::ACTION_GAP - 0.1
                        );
                        if offer_delivery {
                            let menu: egui::Rect = ui
                                .data(|d| d.get_temp(egui::Id::new("test-session-delivery-menu")))
                                .unwrap();
                            assert!((menu.left() - send.rect.right()).abs() < 0.1);
                        }
                    });
                },
            );
        }
    }
}

#[test]
fn double_escape_cancels_local_prompt_preparation_before_a_late_mcp_response() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let root = CommandId::new();
    let direct = serde_json::from_value(json!({
        "id":root,"project_id":project,"state":"open","created_unix_ms":1,
        "root_command_id":null,"current_command_id":null,"selection":null,
        "stream_id":null,"preparation_failed":false
    }))
    .unwrap();
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .directs
        .push(direct);
    app.open_direct(
        &app.snapshot
            .as_ref()
            .unwrap()
            .directs
            .last()
            .unwrap()
            .clone(),
    );
    let mut composer = TaskDialog::session(&app, project, root);
    composer.draft.prompt = "Keep this draft, never send it automatically".into();
    composer.mcp_prompt_check = Some((
        98766,
        format!("/v1/directs/{root}/prompt"),
        json!({
            "request_id":composer.id,"prompt":composer.draft.prompt,
            "selection":{"runner_id":RunnerId::new(),"optional_mcps":[]}
        }),
    ));
    app.session_prompts.insert(root, composer);
    let ctx = egui::Context::default();
    let presses = crate::native::enter_key_events(
        sdl3::keyboard::Keycode::Escape,
        sdl3::keyboard::Mod::NOMOD,
        false,
    );
    let _ = ctx.run(
        egui::RawInput {
            time: Some(1.0),
            events: [presses.clone(), presses].concat(),
            ..Default::default()
        },
        |ctx| {
            let id = egui::Id::new("preparing-chat-editor");
            crate::session_interrupt::register_editor(
                ctx,
                root,
                id,
                egui::LayerId::background(),
                ctx.content_rect(),
            );
            ctx.memory_mut(|m| m.request_focus(id));
            crate::session_interrupt::input(ctx, &mut app);
        },
    );
    app.responses
        .insert(98766, Ok(json!({"revision":3,"required":[],"optional":[]})));
    let mut composer = app.session_prompts.remove(&root).unwrap();
    assert!(composer.poll_mcp_prompt(&mut app).is_none());
    assert!(app.settings.pending.is_empty());
    assert_eq!(
        composer.draft.prompt,
        "Keep this draft, never send it automatically"
    );
}

#[test]
fn initial_chat_prompt_rechecks_remote_grants_without_changing_the_prompt() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let root = CommandId::new();
    let mut composer = TaskDialog::session(&app, project, root);
    composer.mcp_prompt_check = Some((
        98766,
        format!("/v1/directs/{root}/prompt"),
        json!({
            "request_id":RequestId::new(),"prompt":"Local chat draft",
            "selection":{"runner_id":RunnerId::new(),"optional_mcps":["revoked","remote"]}
        }),
    ));
    app.responses.insert(
        98766,
        Ok(json!({"revision":3,"required":[],"optional":["remote"]})),
    );
    let id = composer.poll_mcp_prompt(&mut app).unwrap();
    let sent = app.settings.pending.iter().find(|r| r.id == id).unwrap();
    assert_eq!(sent.body["selection"]["optional_mcps"], json!(["remote"]));
    assert_eq!(sent.body["prompt"], "Local chat draft");
    assert!(composer.mcp_prompt_check.is_none());
}

#[test]
fn task_submission_reloads_grants_before_sending_an_explicit_mcp_selection() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let mut dialog = Dialog::task(app.server.clone(), project, None);
    let Dialog::Task(task) = &mut dialog else {
        unreachable!()
    };
    task.draft.prompt = "Keep this local prompt".into();
    task.draft.local_mcps = Some(vec!["revoked".into(), "promoted".into(), "remote".into()]);
    task.submit(&mut app, TaskSubmitAction::SaveDraft);
    let (read, _) = task
        .mcp_check
        .expect("Read grants before preparing a write");
    assert!(task.request.is_none());
    assert!(app.settings.pending.is_empty());
    app.responses.insert(
        read,
        Ok(json!({
            "revision":7,"required":["promoted"],"optional":["remote"]
        })),
    );
    let ctx = app.backend.context().clone();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        dialog.show(ctx, &mut app);
    });
    let request = app
        .settings
        .pending
        .iter()
        .find(|r| r.path == "/v1/tasks/submit-with-model")
        .unwrap();
    assert_eq!(request.body["local_mcps"], json!(["remote"]));
    assert_eq!(
        request.body["submission"]["task"]["prompt"],
        "Keep this local prompt"
    );
}

#[test]
fn follow_up_submission_tracks_the_link_only_after_explicit_confirmation() {
    for action in [
        TaskSubmitAction::Queue,
        TaskSubmitAction::QueueAndNew,
        TaskSubmitAction::SaveDraft,
        TaskSubmitAction::SaveDraftAndNew,
    ] {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let direct = CommandId::new();
        let key = (app.server.clone(), direct, "answer".to_owned());
        let mut dialog = Dialog::task(app.server.clone(), project, None);
        let Dialog::Task(task) = &mut dialog else {
            unreachable!()
        };
        task.direct_conversion = Some((direct, None, false));
        task.direct_action = Some(key.clone());
        task.submit_checked(&mut app, action, true);
        assert!(
            app.settings.pending_direct_actions.is_empty(),
            "Validation failure must not consume the link"
        );
        task.draft.prompt = "Confirmed follow-up".into();
        task.submit_checked(&mut app, action, true);
        let request = task.request.expect("explicit submission");
        assert_eq!(
            app.settings.pending_direct_actions.get(&request),
            Some(&key)
        );
        assert!(!app.settings.executed_direct_actions.contains(&key));
        let stored: crate::persistence::Settings =
            serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
        assert_eq!(stored.pending_direct_actions.get(&request), Some(&key));
        let body = &stored
            .pending
            .iter()
            .find(|r| r.id == request)
            .unwrap()
            .body;
        assert_eq!(body["message_id"], "answer");
        assert_eq!(body["submission"]["task"]["prompt"], "Confirmed follow-up");
    }
}

#[test]
fn prompt_delivery_shortcuts_are_one_shot_and_shift_remains_a_newline() {
    for (modifiers, repeat, expected) in [
        (
            egui::Modifiers::CTRL,
            false,
            Some(factory_protocol::PromptDelivery::Steer),
        ),
        (
            egui::Modifiers::CTRL | egui::Modifiers::ALT,
            false,
            Some(factory_protocol::PromptDelivery::Interrupt),
        ),
        (egui::Modifiers::CTRL, true, None),
        (egui::Modifiers::SHIFT, false, None),
        (egui::Modifiers::NONE, false, None),
    ] {
        let context = egui::Context::default();
        let _ = context.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.input_mut(|input| {
                    input.events = vec![egui::Event::Key {
                        key: egui::Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat,
                        modifiers,
                    }]
                });
                assert_eq!(super::session_delivery_shortcut(ui), expected);
                assert_eq!(
                    super::session_delivery_shortcut(ui),
                    None,
                    "Consumed shortcuts cannot submit twice"
                );
            });
        });
    }
    assert_eq!(
        factory_protocol::PromptDelivery::default(),
        factory_protocol::PromptDelivery::Queue
    );
}
use super::*;

#[test]
fn project_usage_errors_show_the_cause_and_never_the_empty_state() {
    let ctx = egui::Context::default();
    let error = serde_json::from_value::<ProjectUsage>(json!({"groups":[]})).unwrap_err();
    let message = crate::tr!("Verbrauch konnte nicht ausgewertet werden: {}", error);
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| usage_load_failed(ui, &message));
    });
    let text = crate::tests::frame_text(&output);
    assert!(
        text.iter().any(|text| text.contains("project_id")),
        "{text:?}"
    );
    assert!(!text
        .iter()
        .any(|text| text.contains("Keine Verbrauchsdaten") || text.contains("Noch kein")));
}

#[test]
fn project_usage_dialog_distinguishes_loading_http_and_decode_errors() {
    let project = ProjectId::new();
    let request = 789;
    let mut app = crate::tests::fixture();
    for (response, expected) in [
        (None, crate::tr!("Verbrauch wird geladen …").to_string()),
        (
            Some(Err(crate::backend::Failure {
                message: "HTTP 500: invalid column type for tokens_input".into(),
                uncertain: false,
            })),
            "invalid column type for tokens_input".into(),
        ),
        (Some(Ok(json!({"groups":[]}))), "project_id".into()),
    ] {
        app.responses.remove(&request);
        if let Some(response) = response {
            app.responses.insert(request, response);
        }
        let ctx = egui::Context::default();
        let mut dialog = Dialog::read(
            "Verbrauch".into(),
            request,
            format!("/v1/projects/{project}/usage"),
        );
        let mut text = Vec::new();
        for _ in 0..2 {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                dialog.show(ctx, &mut app);
            });
            text = crate::tests::frame_text(&output);
        }
        assert!(text.iter().any(|text| text.contains(&expected)), "{text:?}");
        assert!(!text
            .iter()
            .any(|text| text.contains("Keine Verbrauchsdaten") || text.contains("Noch kein")));
    }
}

#[test]
fn project_usage_empty_and_missing_tokens_are_not_recorded_zero() {
    let ctx = egui::Context::default();
    let today = chrono::Local::now().date_naive();
    for groups in [
        vec![],
        vec![UsageGroup {
            assistant_messages: 1,
            messages_missing_tokens: 1,
            ..Default::default()
        }],
        vec![UsageGroup {
            assistant_messages: 1,
            ..Default::default()
        }],
    ] {
        let recorded = groups
            .iter()
            .any(|g| g.assistant_messages > g.messages_missing_tokens);
        let report = ProjectUsage {
            project_id: ProjectId::new(),
            groups,
            first_observed_unix_ms: None,
            token_budget: None,
            source: String::new(),
        };
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default()
                .show(ctx, |ui| project_usage_summary(ui, &report, None, today));
        });
        let text = crate::tests::frame_text(&output);
        assert_eq!(
            text.contains(&crate::tr!("Noch kein Tokenverbrauch erfasst.").to_string()),
            !recorded,
            "{text:?}"
        );
        if recorded {
            assert!(text.contains(&"0".to_string()), "{text:?}");
        }
    }
}

#[test]
fn project_usage_counts_input_and_output_across_all_days_since_first_sample() {
    let start = chrono::DateTime::from_timestamp_millis(1_750_000_000_000)
        .unwrap()
        .with_timezone(&chrono::Local)
        .date_naive();
    let report = ProjectUsage {
        project_id: ProjectId::new(),
        groups: vec![UsageGroup {
            assistant_messages: 1,
            tokens: TokenUsage {
                input: 2400,
                output: 600,
                reasoning: 700,
                cache: CacheUsage {
                    read: 1100,
                    write: 500,
                },
            },
            ..Default::default()
        }],
        first_observed_unix_ms: Some(1_750_000_000_000),
        token_budget: None,
        source: String::new(),
    };
    let ctx = egui::Context::default();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            project_usage_summary(ui, &report, None, start + chrono::Days::new(2));
        });
    });
    let text = crate::tests::frame_text(&output);
    assert!(text.contains(&"3.000".into()), "{text:?}");
    assert!(
        text.contains(&start.format("%d.%m.%Y").to_string()),
        "{text:?}"
    );
    assert!(text.contains(&"1.000 Tokens".into()), "{text:?}");
    let without_observation = ProjectUsage {
        first_observed_unix_ms: None,
        ..report
    };
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            project_usage_summary(
                ui,
                &without_observation,
                Some(1_750_000_000_000),
                start + chrono::Days::new(2),
            );
        });
    });
    let text = crate::tests::frame_text(&output);
    assert!(
        text.contains(&"Berechnet seit Projektanlage".into()),
        "{text:?}"
    );
    assert!(
        text.contains(&start.format("%d.%m.%Y").to_string()),
        "{text:?}"
    );
    assert!(text.contains(&"1.000 Tokens".into()), "{text:?}");
}

#[test]
fn project_editor_creates_managed_projects_even_with_legacy_drafts() {
    let mut app = crate::tests::fixture();
    app.project_editor(None);
    let Some(Dialog::Form(mut form)) = app.dialog.take() else {
        panic!("expected project form")
    };
    form.body["name"] = json!(" Neues Projekt ");
    form.body["key"] = json!(" woai ");
    let managed = form.project_request(&app).unwrap();
    assert_eq!(managed["repository"], "factory:managed");
    assert_eq!(managed["base_branch"], "main");
    assert!(managed.get("_repository_kind").is_none());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    let git = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(path)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    git(&["init", "-b", "develop"]);
    git(&[
        "-c",
        "user.name=Factory Test",
        "-c",
        "user.email=test@example.invalid",
        "commit",
        "--allow-empty",
        "-m",
        "Initial",
    ]);
    form.body["repository"] = json!(path);
    form.body["_repository_kind"] = json!("local");
    let request = form.project_request(&app).unwrap();
    assert_eq!(request["name"], "Neues Projekt");
    assert_eq!(request["key"], "WOAI");
    assert_eq!(request["repository"], "factory:managed");
    assert_eq!(request["base_branch"], "main");
    assert!(request.get("setup").is_none());
    assert!(request.get("runner_id").is_none());
    assert!(request.get("runner_mapping").is_none());
    form.body["_repository_kind"] = json!("runner");
    form.body["repository"] = json!("/srv/projects/example");
    form.body["base_branch"] = json!("release");
    let request = form.project_request(&app).unwrap();
    assert_eq!(request["repository"], "factory:managed");
    assert_eq!(request["base_branch"], "main");
    form.body["_repository_kind"] = json!("git");
    form.body["repository"] = json!("git@example.test:team/project.git");
    form.body["base_branch"] = json!("develop");
    let request = form.project_request(&app).unwrap();
    assert_eq!(request["repository"], "factory:managed");
    assert_eq!(request["base_branch"], "main");
    let runner = app.snapshot.as_ref().unwrap().runners[0].id;
    form.body["runner_mapping"] = json!(ProjectRunnerMapping::Runner(runner));
    let request = form.project_request(&app).unwrap();
    assert!(request.get("runner_mapping").is_none());
    let nested = dir.path().join("unterordner");
    assert_eq!(
        local_project_branch(nested.to_str().unwrap()).unwrap(),
        "main"
    );
    assert!(!nested.exists());
    std::fs::create_dir(&nested).unwrap();
    assert_eq!(
        local_project_branch(nested.to_str().unwrap()).unwrap(),
        "main"
    );
    assert!(
        !nested.join(".git").exists(),
        "Only the runner may initialize Git"
    );
    std::fs::write(nested.join("keep.txt"), "preserve").unwrap();
    assert!(local_project_branch(nested.to_str().unwrap()).is_err());
    assert!(local_project_branch("relative").is_err());
}

#[test]
fn editing_project_details_does_not_reconfigure_an_existing_repository() {
    let mut app = crate::tests::fixture();
    let project = &mut std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).projects[0];
    project.key = "OLD".into();
    project.repository = "git@example.test:repo".into();
    project.base_branch = "develop".into();
    project.cross_project_logs = true;
    let project = project.clone();
    app.project_editor(Some(&project));
    let Some(Dialog::Form(mut form)) = app.dialog.take() else {
        panic!("expected project form")
    };
    assert_eq!(form.body["repository"], "git@example.test:repo");
    assert_eq!(form.body["cross_project_logs"], true);
    form.body["cross_project_logs"] = json!(false);
    form.body["name"] = json!("Umbenannt");
    form.body["key"] = json!("new");
    let runner = app.snapshot.as_ref().unwrap().runners[0].id;
    form.body["runner_mapping"] = json!(ProjectRunnerMapping::Runner(runner));
    let request = form.project_request(&app).unwrap();
    assert_eq!(request["name"], "Umbenannt");
    assert_eq!(request["cross_project_logs"], false);
    assert_eq!(request["key"], "NEW");
    assert!(request["repository"].is_null());
    assert!(request["base_branch"].is_null());
    assert!(request.get("profile").is_none());
    assert!(request.get("runner_mapping").is_none());
    form.persist(&mut app);
    app.project_editor(Some(&project));
    assert!(matches!(&app.dialog, Some(Dialog::Form(form)) if form.body["name"] == "Umbenannt"));
}

#[test]
fn retired_runner_mapping_only_form_cannot_be_submitted() {
    let app = crate::tests::fixture();
    let project = app.project().unwrap();
    let runner = app.snapshot.as_ref().unwrap().runners[0].id;
    let Dialog::Form(form) = Dialog::form(
        "Runner-Zuordnung",
        "",
        "PATCH",
        format!("/v1/projects/{}", project.id),
        json!({
            "request_id": RequestId::new(),
            "expected_revision": project.revision,
            "runner_mapping": ProjectRunnerMapping::Runner(runner),
        }),
    ) else {
        unreachable!()
    };
    assert!(form.project_request(&app).is_err());
}

#[test]
fn answers_validate_choices_unicode_and_limits() {
    assert!(validate_field(
        &json!({"type":"string","required":true,"minLength":2}),
        &json!("界界")
    )
    .is_ok());
    assert!(validate_field(&json!({"type":"string","required":true}), &json!("")).is_err());
    assert!(validate_field(&json!({"type":"integer","minimum":1}), &json!(0)).is_err());
    assert!(validate_field(
        &json!({"type":"multiselect","minItems":1,"options":[{"value":"a"}]}),
        &json!(["b"])
    )
    .is_err());
    assert!(!field_enabled(
        &json!({"when":[{"key":"x","op":"eq","value":true}]}),
        &BTreeMap::new()
    ));
}
#[test]
fn long_text_pages_reconstruct_every_unicode_byte() {
    let text = "Grüße 界 🦀\n".repeat(10000);
    let reconstructed = (0..text.len().div_ceil(16 * 1024))
        .map(|p| text_page(&text, p))
        .collect::<String>();
    assert_eq!(reconstructed, text);
}

#[test]
fn new_local_copy_validation_does_not_modify_existing_content() {
    let directory = tempfile::tempdir().unwrap();
    let empty = directory.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    assert!(validate_new_copy_path(empty.to_str().unwrap()).is_ok());
    assert!(!empty.join(".git").exists());
    let new = directory.path().join("new");
    assert!(validate_new_copy_path(new.to_str().unwrap()).is_ok());
    assert!(!new.exists());
    std::fs::write(empty.join("keep.txt"), b"user content").unwrap();
    assert!(validate_new_copy_path(empty.to_str().unwrap()).is_err());
    assert_eq!(
        std::fs::read(empty.join("keep.txt")).unwrap(),
        b"user content"
    );
    assert!(validate_new_copy_path("relative").is_err());
}
