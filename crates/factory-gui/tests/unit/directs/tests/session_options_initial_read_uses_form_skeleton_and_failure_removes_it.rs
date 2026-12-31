use super::*;

#[test]
fn session_options_initial_read_uses_form_skeleton_and_failure_removes_it() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut dialog = OptionsDialog {
        reasoning: Default::default(),
        kind: OptionKind::Model,
        project: app.settings.project.unwrap(),
        initial: None,
        root: CommandId::new(),
        read: Some(900),
        write: None,
        mcp_check: None,
        loaded: false,
        mcp_editable: true,
        model: None,
        mcps: None,
        error: None,
    };
    let mut draw = |app: &mut App| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(1000.0, 720.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    dialog.show(ui, app, 600.0);
                });
            },
        )
    };
    let fields = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .filter(|shape| {
                matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.rect.height() == 32.0)
            })
            .count()
    };
    assert!(fields(&draw(&mut app)) >= 3);
    app.responses.insert(
        900,
        Err(crate::backend::Failure {
            message: "HTTP 503".into(),
            uncertain: false,
        }),
    );
    assert_eq!(fields(&draw(&mut app)), 0);
}

fn unused_chat(app: &mut App) -> Direct {
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(EMPTY_DELETE_CAPABILITY.into());
    let direct: Direct = serde_json::from_value(json!({
        "id":CommandId::new(), "project_id":snapshot.projects[0].id,
        "state":"open", "created_unix_ms":1, "stream_id":null, "selection":null,
        "root_command_id":null, "current_command_id":null, "preparation_failed":false
    }))
    .unwrap();
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    direct
}

#[test]
fn unused_chat_is_deleted_once_when_leaving_or_closing_its_tab() {
    for close in [false, true] {
        let mut app = crate::tests::fixture();
        let direct = unused_chat(&mut app);
        leave_unused_chat(&mut app);
        assert!(
            app.settings.pending.is_empty(),
            "opening a chat must not delete it"
        );
        if close {
            app.tabs.clear();
        }
        app.active_tab = 0;
        leave_unused_chat(&mut app);
        leave_unused_chat(&mut app);
        assert_eq!(app.settings.pending.len(), 1);
        let request = &app.settings.pending[0];
        assert_eq!(request.method, "DELETE");
        assert_eq!(request.path, format!("/v1/directs/{}", direct.id));
        assert_eq!(request.body["only_if_empty"], true);
    }
}

#[test]
fn leaving_chat_preserves_drafts_pending_prompts_and_concurrent_work() {
    for protection in ["draft", "saved draft", "image", "file", "pending", "work"] {
        let mut app = crate::tests::fixture();
        let direct = unused_chat(&mut app);
        let mut composer = TaskDialog::session(&app, direct.project_id, direct.id);
        if protection == "draft" || protection == "saved draft" {
            composer.draft.prompt = " ".into();
        }
        if protection == "image" {
            composer.draft.images.push(PromptImage {
                name: "picture.png".into(),
                mime: "image/png".into(),
                data: "".into(),
            });
        }
        if protection == "file" {
            composer.draft.files.push(PromptFile {
                name: "input.txt".into(),
                mime: "text/plain".into(),
                data: "".into(),
            });
        }
        if protection == "saved draft" {
            composer.persist(&mut app);
        } else {
            app.session_prompts.insert(direct.id, composer);
        }
        leave_unused_chat(&mut app);
        if protection == "pending" {
            app.write(
                "prompt",
                "POST",
                format!("/v1/directs/{}/prompt", direct.id),
                json!({"request_id":RequestId::new(), "prompt":"hello"}),
            );
        }
        if protection == "work" {
            std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
                .directs
                .iter_mut()
                .find(|d| d.id == direct.id)
                .unwrap()
                .current_command_id = Some(CommandId::new());
        }
        app.active_tab = 0;
        leave_unused_chat(&mut app);
        assert!(
            app.settings.pending.iter().all(|r| r.method != "DELETE"),
            "{protection}"
        );
    }
}

#[test]
fn guarded_delete_receipt_keeps_chat_that_received_work() {
    let mut app = crate::tests::fixture();
    let mut direct = unused_chat(&mut app);
    leave_unused_chat(&mut app);
    app.active_tab = 0;
    leave_unused_chat(&mut app);
    let request = app.settings.pending[0].id;
    direct.current_command_id = Some(CommandId::new());
    app.backend
        .emit_for_test(crate::backend::Event::Request(request, Ok(json!(direct))));
    app.receive();
    assert!(app
        .snapshot
        .as_ref()
        .unwrap()
        .directs
        .iter()
        .any(|d| d.id == direct.id));
    assert!(app.tabs.iter().any(|t| t.direct_id == Some(direct.id)));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn deleting_active_unused_chat_does_not_schedule_another_delete() {
    for guarded in [false, true] {
        let mut app = crate::tests::fixture();
        let direct = unused_chat(&mut app);
        leave_unused_chat(&mut app);
        let request = app.write(
            "delete",
            "DELETE",
            format!("/v1/directs/{}", direct.id),
            json!(DeleteDirect {
                request_id: RequestId::new(),
                only_if_empty: guarded
            }),
        );
        app.backend
            .emit_for_test(crate::backend::Event::Request(request, Ok(json!(direct))));
        app.receive();
        leave_unused_chat(&mut app);
        leave_current_chat(&mut app);
        assert!(
            app.settings.pending.is_empty(),
            "deleted chat must not be deleted again"
        );
        assert!(!app.tabs.iter().any(|tab| tab.direct_id == Some(direct.id)));
    }
}

#[test]
fn leaving_unused_chat_with_pending_delete_does_not_duplicate_request() {
    let mut app = crate::tests::fixture();
    let direct = unused_chat(&mut app);
    leave_unused_chat(&mut app);
    app.write(
        "delete",
        "DELETE",
        format!("/v1/directs/{}", direct.id),
        json!(DeleteDirect {
            request_id: RequestId::new(),
            only_if_empty: false
        }),
    );
    app.active_tab = 0;
    leave_unused_chat(&mut app);
    assert_eq!(app.settings.pending.len(), 1);
}

#[test]
fn scoped_read_omitting_active_chat_does_not_count_as_navigation() {
    let mut app = crate::tests::fixture();
    let direct = unused_chat(&mut app);
    leave_unused_chat(&mut app);
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .directs
        .clear();
    leave_unused_chat(&mut app);
    assert!(app.settings.pending.is_empty());
    app.active_tab = 0;
    leave_unused_chat(&mut app);
    assert_eq!(
        app.settings.pending[0].path,
        format!("/v1/directs/{}", direct.id)
    );
}

#[test]
fn closing_window_discards_untouched_chat_but_preserves_draft() {
    for draft in [false, true] {
        let mut app = crate::tests::fixture();
        let direct = unused_chat(&mut app);
        if draft {
            let mut composer = TaskDialog::session(&app, direct.project_id, direct.id);
            composer.draft.prompt = "continue later".into();
            app.session_prompts.insert(direct.id, composer);
        }
        leave_current_chat(&mut app);
        assert_eq!(
            app.settings.pending.iter().any(|r| r.method == "DELETE"),
            !draft
        );
    }
}

#[test]
fn failed_seeded_chat_creation_keeps_retry_context_only_for_delivery_retries() {
    for uncertain in [false, true] {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        create_with_prompt(&mut app, project, "Fix\nlog".into());
        let request = app.chat_creation.unwrap().0;
        app.backend.emit_for_test(crate::backend::Event::Request(
            request,
            Err(crate::backend::Failure {
                message: "connection failed".into(),
                uncertain,
            }),
        ));
        app.receive();
        assert_eq!(
            app.settings.pending_chat_prompts.contains_key(&request),
            uncertain
        );
        assert_eq!(
            app.settings.pending.iter().any(|r| r.id == request),
            uncertain
        );
    }
}

#[test]
fn seeded_chat_survives_navigation_and_restores_editable_prompt_without_sending() {
    let mut app = crate::tests::fixture();
    let direct = unused_chat(&mut app);
    app.tabs.clear();
    app.active_tab = 0;
    create_with_prompt(
        &mut app,
        direct.project_id,
        "Fix the cause\n\ncomplete log".into(),
    );
    let request = app.chat_creation.unwrap().0;
    let saved: crate::persistence::Settings =
        serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    assert_eq!(
        saved.pending_chat_prompts[&request],
        "Fix the cause\n\ncomplete log"
    );
    app.set_page(Page::Tasks);
    app.backend
        .emit_for_test(crate::backend::Event::Request(request, Ok(json!(direct))));
    app.receive();
    assert!(app.settings.pending_chat_prompts.is_empty());
    let composer = TaskDialog::session(&app, direct.project_id, direct.id);
    assert_eq!(composer.draft.prompt, "Fix the cause\n\ncomplete log");
    assert!(!app
        .settings
        .pending
        .iter()
        .any(|r| r.method == "DELETE" || r.path.ends_with("/prompt")));
}

#[test]
fn creation_confirmed_after_navigation_is_discarded_instead_of_reopened() {
    let mut app = crate::tests::fixture();
    let direct = unused_chat(&mut app);
    app.tabs.clear();
    app.active_tab = 0;
    app.set_page(Page::Sessions);
    create(&mut app, direct.project_id);
    let request = app.chat_creation.unwrap().0;
    app.set_page(Page::Tasks);
    app.backend
        .emit_for_test(crate::backend::Event::Request(request, Ok(json!(direct))));
    app.receive();
    assert!(app.tabs.is_empty());
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(app.settings.pending[0].body["only_if_empty"], true);
}

#[test]
fn chat_intent_and_draft_confirmations_only_submit_the_requested_save() {
    for enqueue in [false, true] {
        let mut app = crate::tests::fixture();
        app.online = true;
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(CAPABILITY.into());
        let mut question = snapshot.questions[0].clone();
        question.external.kind = QuestionKind::Permission;
        question.external.payload = json!({"action":INTENT_APPROVAL,
            "metadata":{"direct_intent":{"title":"Suche","prompt":"Nach Datum sortieren","enqueue":enqueue}}});
        let intent = DirectIntent::from_permission(&question.external).unwrap();
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            ctx.run(
                crate::tests::frame_input(egui::vec2(900.0, 600.0), events),
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| intent_approval(ui, app, &question, &intent));
                },
            )
        };
        let output = draw(&mut app, vec![]);
        let text = crate::tests::frame_text(&output);
        assert!(
            text.iter().any(|s| s.contains(if enqueue {
                "Intent einreihen"
            } else {
                "Entwurf speichern"
            })),
            "{text:?}"
        );
        assert!(text.iter().all(|s| !s.contains("gespeichert")));
        assert!(app.settings.pending.is_empty());
        let rect = ctx.data(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new("test-chat-intent-confirm"))
                .unwrap()
        });
        let _ = draw(&mut app, crate::tests::click_events(rect.center()));
        assert_eq!(app.settings.pending.len(), 1);
        assert_eq!(
            app.settings.pending[0].path,
            format!("/v1/questions/{}/answer", question.id)
        );
        assert_eq!(
            app.settings.pending[0].body["answer"],
            json!({"decision":"once"})
        );
    }
}

#[test]
fn saved_chat_intents_and_drafts_have_visible_open_actions() {
    for draft in [false, true] {
        let mut app = crate::tests::fixture();
        app.online = true;
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot
            .server_capabilities
            .retain(|c| c != factory_protocol::desktop_reads::CAPABILITY);
        let ticket = &mut snapshot.tickets[0];
        ticket.draft = draft;
        ticket.status = if draft {
            TicketState::Draft
        } else {
            TicketState::Backlog
        };
        let id = ticket.id;
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| saved_intent_link(ui, app, id, draft));
                },
            )
        };
        let output = draw(&mut app, vec![]);
        let text = crate::tests::frame_text(&output);
        let expected = if draft {
            "Entwurf gespeichert. Öffnen"
        } else {
            "Intent gespeichert und eingereiht. Öffnen"
        };
        assert!(text.iter().any(|s| s.contains(expected)), "{text:?}");
        let rect = ctx.data(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new("test-chat-intent-open"))
                .unwrap()
        });
        let _ = draw(&mut app, crate::tests::click_events(rect.center()));
        if draft {
            assert!(
                matches!(app.dialog, Some(Dialog::TaskEditing { id: opened, .. }) if opened == id)
            );
        } else {
            assert!(app.tabs.iter().any(|tab| tab.intent == Some(id)));
        }
    }
}

#[test]
fn engineer_starts_on_factory_with_all_runners_offline_and_no_checkout_binding() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(factory_protocol::releases::FACTORY_ENGINEER_CAPABILITY.into());
    for runner in &mut snapshot.runners {
        runner.connection = ConnectionState::Unreachable;
    }
    snapshot.projects[0].runner_bindings.clear();
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        reference: None,
        release_agent: true,
        id: CommandId::new(),
        project_id: snapshot.projects[0].id,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: None,
        selection: None,
        root_command_id: None,
        current_command_id: None,
        preparation_failed: false,
    };
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    let index = app.active_tab - 1;
    app.tabs[index].direct_options.runner = Some(RunnerId::new());
    let selection = initial_choices(None, &mut app, index, &direct).unwrap();
    assert_eq!(selection.runner_id.to_string(), FACTORY_EXECUTOR_ID);
    assert!(app.snapshot.as_ref().unwrap().projects[0]
        .runner_bindings
        .is_empty());
}

#[test]
fn new_chat_can_select_a_server_runner_without_checkout_binding() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    let project_id = snapshot.projects[0].id;
    let source = snapshot.runners[0].id;
    snapshot.runners[0].connection = ConnectionState::Online;
    snapshot.runners[0].opencode = OpenCodeStatus::Ready {
        version: "2.4.1".into(),
    };
    snapshot.runners[0].capabilities.push(CAPABILITY.into());
    let mut server = snapshot.runners[0].clone();
    server.id = RunnerId::new();
    server.name = "Hetzner".into();
    server.location = RunnerLocation::Server;
    let server_id = server.id;
    snapshot.runners.push(server);
    snapshot.projects[0].runner_bindings = [(
        source,
        ProjectLocation {
            repository_path: "/laptop/project".into(),
            service_registration: String::new(),
        },
    )]
    .into();
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        reference: None,
        release_agent: false,
        id: CommandId::new(),
        project_id,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: None,
        selection: None,
        root_command_id: None,
        current_command_id: None,
        preparation_failed: false,
    };
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    let index = app.active_tab - 1;
    app.tabs[index].direct_options.runner = Some(server_id);
    let selected =
        initial_choices(None, &mut app, index, &direct).expect("unbound server is selectable");
    assert_eq!(selected.runner_id, server_id);
    assert!(!app.snapshot.as_ref().unwrap().projects[0]
        .runner_bindings
        .contains_key(&server_id));

    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .runners
        .last_mut()
        .unwrap()
        .connection = ConnectionState::Unreachable;
    assert!(initial_choices(None, &mut app, index, &direct).is_none());
    let runner = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .runners
        .last_mut()
        .unwrap();
    runner.connection = ConnectionState::Online;
    runner.opencode = OpenCodeStatus::Unavailable;
    assert!(initial_choices(None, &mut app, index, &direct).is_none());
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .runners
        .last_mut()
        .unwrap()
        .opencode = OpenCodeStatus::Ready {
        version: "2.4.1".into(),
    };
    assert!(
        initial_choices(
            None,
            &mut app,
            index,
            &Direct {
                release_agent: true,
                ..direct
            }
        )
        .is_none(),
        "Engineer still requires a ready target checkout"
    );
}
