use super::*;
use factory_core::{AgentPhase, CommandState, RunnerCommand};
use factory_protocol::SESSION_INTERRUPT_CAPABILITY;

fn select_command(app: &mut App, command: &RunnerCommand) {
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0] = command.clone();
    if app.tabs.is_empty() {
        app.open_session(app.settings.project.unwrap(), command.session_root());
    }
}

#[test]
fn double_escape_in_opencode_view_preserves_prompt_draft() {
    for (direct, batched, relayout) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (true, true, false),
        (false, false, true),
        (true, false, true),
    ] {
        let mut app = crate::tests::fixture();
        let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        s.runners[0]
            .capabilities
            .push(SESSION_INTERRUPT_CAPABILITY.into());
        s.server_capabilities
            .push(factory_protocol::SESSION_CHAT_CAPABILITY.into());
        s.server_capabilities
            .push(factory_protocol::directs::CAPABILITY.into());
        s.server_capabilities
            .push(factory_protocol::directs::PROMPT_QUEUE_CAPABILITY.into());
        let root = s.commands[0].id;
        s.manual_sessions.push(root);
        s.commands[0].state = CommandState::Accepted;
        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        let chat = direct.then(|| factory_protocol::directs::Direct {
            deferred_release_command_id: None,
            follow_ups: Default::default(),
            checkout_sync: None,
            queue_wait: None,
            decision_pending: false,
            reference: None,
            release_agent: false,
            id: factory_core::CommandId::new(),
            project_id: s.projects[0].id,
            state: factory_protocol::directs::DirectState::Open,
            created_unix_ms: 1,
            stream_id: Some(s.commands[0].stream_id),
            selection: Some(factory_protocol::directs::DirectSelection {
                reasoning: Default::default(),
                runner_id: s.commands[0].runner_id,
                model: None,
                optional_mcps: None,
            }),
            root_command_id: Some(root),
            current_command_id: Some(root),
            preparation_failed: false,
        });
        if let Some(chat) = &chat {
            s.commands[0].agent_spec.as_mut().unwrap().role =
                factory_protocol::directs::ROLE.into();
            s.directs.push(chat.clone());
        }
        let project = app.settings.project.unwrap();
        if let Some(chat) = &chat {
            app.open_direct(chat);
        } else {
            app.open_session(project, root);
        }
        let draft_root = chat.as_ref().map_or(root, |chat| chat.id);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, time, events| {
            ctx.run(
                egui::RawInput {
                    time: Some(time),
                    ..crate::tests::frame_input(egui::vec2(1360.0, 900.0), events)
                },
                |ctx| {
                    app.update(ctx);
                    if relayout && ctx.current_pass_index() == 0 {
                        ctx.request_discard("exercise chat relayout during physical Escape input");
                    }
                },
            )
        };
        draw(&mut app, 0.0, vec![]);
        app.session_prompts
            .get_mut(&draft_root)
            .expect("visible composer")
            .draft
            .prompt = "Keep my draft".into();
        let editor = ctx
            .data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id")))
            .unwrap();
        ctx.memory_mut(|m| m.request_focus(editor));
        assert!(
            ctx.data(
                |d| d.get_temp::<(egui::Id, egui::LayerId, egui::Rect)>(editor_key(draft_root))
            )
            .is_some(),
            "composer registration {direct}"
        );
        if batched {
            draw(&mut app, 0.1, [escape(false), escape(false)].concat());
        } else {
            let events = escape(false);
            let output = draw(&mut app, 0.1, vec![events[0].clone()]);
            draw(&mut app, 0.11, vec![events[1].clone()]);
            let text = crate::tests::frame_text(&output);
            assert!(
                text.iter()
                    .any(|t| t.contains("esc nochmal") || t.contains("press esc again")),
                "{text:?}"
            );
            assert!(app.settings.pending.is_empty());
            draw(&mut app, 0.2, vec![]);
            draw(&mut app, 0.3, vec![]);
            draw(&mut app, 1.9, vec![events[0].clone()]);
            draw(&mut app, 1.91, vec![events[1].clone()]);
        }
        assert_eq!(app.settings.pending.len(), 1);
        assert!(app.settings.pending[0].path.ends_with("/interrupt"));
        assert_eq!(
            app.settings.pending[0].body["command_id"],
            serde_json::json!(root)
        );
        assert_eq!(
            app.session_prompts[&draft_root].draft.prompt,
            "Keep my draft"
        );
        assert_eq!(app.tabs[app.active_tab - 1].root, root);
    }
}

fn escape(repeat: bool) -> Vec<egui::Event> {
    crate::native::enter_key_events(
        sdl3::keyboard::Keycode::Escape,
        sdl3::keyboard::Mod::NOMOD,
        repeat,
    )
}

fn focus_editor(ctx: &egui::Context, app: &App) {
    let tab = &app.tabs[app.active_tab - 1];
    let id = egui::Id::new("test-interrupt-editor");
    register_editor(
        ctx,
        tab.direct_id.unwrap_or(tab.root),
        id,
        egui::LayerId::background(),
        ctx.content_rect(),
    );
    ctx.memory_mut(|m| m.request_focus(id));
}

#[test]
fn escape_outside_composer_or_in_a_popup_is_not_consumed_and_clears_the_gesture() {
    for popup in [false, true] {
        let mut app = crate::tests::fixture();
        let mut command = app.snapshot.as_ref().unwrap().commands[0].clone();
        command.state = CommandState::Accepted;
        select_command(&mut app, &command);
        let ctx = egui::Context::default();
        let _ = ctx.run(
            egui::RawInput {
                time: Some(0.0),
                events: escape(false),
                ..Default::default()
            },
            |ctx| {
                focus_editor(ctx, &app);
                input(ctx, &mut app);
                assert!(hint(ctx));
            },
        );
        let _ = ctx.run(
            egui::RawInput {
                time: Some(0.5),
                events: escape(false),
                ..Default::default()
            },
            |ctx| {
                if popup {
                    focus_editor(ctx, &app);
                    egui::Popup::open_id(ctx, egui::Id::new("test-menu"));
                } else {
                    ctx.memory_mut(|m| m.request_focus(egui::Id::new("other-field")));
                }
                input(ctx, &mut app);
                assert!(ctx.input(|i| i.key_pressed(egui::Key::Escape)));
                assert!(!hint(ctx));
            },
        );
        assert!(app.settings.pending.is_empty());
    }
}

#[test]
fn hint_expires_without_input_and_next_execution_can_be_interrupted() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.runners[0]
        .capabilities
        .push(SESSION_INTERRUPT_CAPABILITY.into());
    let mut command = snapshot.commands[0].clone();
    command.state = CommandState::Accepted;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let ctx = egui::Context::default();
    let draw = |app: &mut App, command: &RunnerCommand, time, events| {
        select_command(app, command);
        let _ = ctx.run(
            egui::RawInput {
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                focus_editor(ctx, app);
                input(ctx, app);
            },
        );
        hint(&ctx)
    };
    assert!(draw(&mut app, &command, 0.0, escape(false)));
    assert!(draw(&mut app, &command, 1.999, vec![]));
    assert!(!draw(&mut app, &command, 2.0, vec![]));
    assert!(app.settings.pending.is_empty());
    assert!(draw(&mut app, &command, 2.1, escape(false)));
    assert!(!draw(&mut app, &command, 3.9, escape(false)));
    assert_eq!(app.settings.pending.len(), 1);
    app.settings.pending.clear(); // Receipt has been applied before the next queued execution.
                                  // Native queued turns reuse the same command, while a continuation may get a new ID.
    assert!(draw(&mut app, &command, 4.0, escape(false)));
    assert!(!draw(&mut app, &command, 5.9, escape(false)));
    assert_eq!(app.settings.pending.len(), 1);
    app.settings.pending.clear();
    command.id = factory_core::CommandId::new();
    app.tabs[0].root = command.id;
    assert!(draw(&mut app, &command, 6.0, escape(false)));
    assert!(!draw(&mut app, &command, 7.9, escape(false)));
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(
        app.settings.pending[0].body["command_id"],
        serde_json::json!(command.id)
    );
}

#[test]
fn double_escape_interrupts_once_and_ignores_timeout_and_repeat() {
    for scenario in [
        "double",
        "factory-hosted",
        "timeout",
        "repeat",
        "typing",
        "offline",
        "modal",
        "other-run",
        "idle",
        "factory",
    ] {
        let mut app = crate::tests::fixture();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.runners[0]
            .capabilities
            .push(SESSION_INTERRUPT_CAPABILITY.into());
        let mut command = snapshot.commands[0].clone();
        if scenario == "factory-hosted" {
            command.runner_id = factory_core::FACTORY_EXECUTOR_ID.parse().unwrap();
            snapshot
                .server_capabilities
                .push(SESSION_INTERRUPT_CAPABILITY.into());
        }
        command.state = CommandState::Accepted;
        command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        let ctx = egui::Context::default();
        let draw = |app: &mut App, command: &RunnerCommand, time, events| {
            select_command(app, command);
            let _ = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    focus_editor(ctx, app);
                    input(ctx, app);
                },
            );
        };
        draw(&mut app, &command, 0.0, escape(false));
        assert!(app.settings.pending.is_empty(), "{scenario}: first ESC");
        if scenario == "typing" {
            draw(
                &mut app,
                &command,
                0.1,
                vec![egui::Event::Text("draft".into())],
            );
        }
        if scenario == "offline" {
            app.online = false;
        }
        if scenario == "modal" {
            app.dialog = Some(crate::dialogs::Dialog::Read {
                title: "Test".into(),
                request: 99,
                path: "/test".into(),
            });
        }
        if scenario == "other-run" {
            command.id = factory_core::CommandId::new();
        }
        if scenario == "idle" {
            command.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        }
        if scenario == "factory" {
            command.agent_spec.as_mut().unwrap().role = "reviewer".into();
        }
        draw(
            &mut app,
            &command,
            if scenario == "timeout" { 2.0 } else { 0.2 },
            escape(scenario == "repeat"),
        );
        if matches!(
            scenario,
            "double" | "factory-hosted" | "typing" | "offline" | "idle"
        ) {
            assert_eq!(app.settings.pending.len(), 1);
            assert_eq!(
                app.settings.pending[0].path,
                format!("/v1/commands/{}/interrupt", command.session_root())
            );
            assert_eq!(
                app.settings.pending[0].body["command_id"],
                serde_json::json!(command.id)
            );
            draw(&mut app, &command, 0.3, escape(false));
            draw(&mut app, &command, 0.4, escape(false));
            assert_eq!(app.settings.pending.len(), 1);
        } else {
            assert!(app.settings.pending.is_empty(), "{scenario}");
        }
    }
}

#[test]
fn focused_composer_interrupts_every_delivery_phase_without_capabilities() {
    for state in [CommandState::Pending, CommandState::Accepted] {
        for phase in [
            None,
            Some(AgentPhase::Starting),
            Some(AgentPhase::Running),
            Some(AgentPhase::Unknown),
        ] {
            let mut app = crate::tests::fixture();
            let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.questions.clear();
            snapshot.runners[0].capabilities.clear();
            snapshot.server_capabilities.clear();
            let mut command = snapshot.commands[0].clone();
            command.state = state;
            command.agent_progress = phase.map(|phase| factory_core::AgentProgress {
                phase,
                session_id: command.session_id(),
                message_id: factory_core::agent_message_id(command.id),
                summary: String::new(),
            });
            select_command(&mut app, &command);
            let ctx = app.backend.context().clone();
            for (time, events) in [(0.1, escape(false)), (1.9, escape(false))] {
                let _ = ctx.run(
                    egui::RawInput {
                        time: Some(time),
                        ..crate::tests::frame_input(egui::vec2(1360.0, 900.0), events)
                    },
                    |ctx| {
                        focus_editor(ctx, &app);
                        input(ctx, &mut app);
                    },
                );
            }
            assert_eq!(app.settings.pending.len(), 1, "{state:?} {phase:?}");
            assert_eq!(
                app.settings.pending[0].body["command_id"],
                serde_json::json!(command.id)
            );
        }
    }
}

#[test]
fn escape_before_factory_receipt_withdraws_only_current_submission_and_preserves_queue() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let direct: factory_protocol::directs::Direct = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"project_id":project,"state":"open","created_unix_ms":1,
        "root_command_id":null,"current_command_id":null,"selection":null,
        "stream_id":null,"preparation_failed":false
    }))
    .unwrap();
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .directs
        .push(direct.clone());
    app.open_direct(&direct);
    let first = RequestId::new();
    let second = RequestId::new();
    let path = format!("/v1/directs/{}/prompt", direct.id);
    let current = app.write(
        "current",
        "POST",
        path.clone(),
        serde_json::json!({"request_id":first,"prompt":"current"}),
    );
    let queued = app.write(
        "queued",
        "POST",
        path,
        serde_json::json!({"request_id":second,"prompt":"queued"}),
    );
    let queued_write = app
        .settings
        .pending
        .iter()
        .find(|p| p.id == queued)
        .unwrap()
        .clone();
    let ctx = egui::Context::default();
    let _ = ctx.run(
        egui::RawInput {
            time: Some(1.0),
            events: [escape(false), escape(false)].concat(),
            ..Default::default()
        },
        |ctx| {
            focus_editor(ctx, &app);
            input(ctx, &mut app);
        },
    );
    assert!(!app.settings.pending.iter().any(|p| p.id == current));
    assert_eq!(
        serde_json::to_value(
            app.settings
                .pending
                .iter()
                .find(|p| p.id == queued)
                .unwrap()
        )
        .unwrap(),
        serde_json::to_value(queued_write).unwrap()
    );
    let stop = app
        .settings
        .pending
        .iter()
        .find(|p| p.path.ends_with("/interrupt"))
        .unwrap();
    assert_eq!(stop.path, format!("/v1/commands/{}/interrupt", direct.id));
    assert_eq!(
        stop.body["command_id"],
        serde_json::json!(CommandId(first.0))
    );
    assert_eq!(app.settings.pending.len(), 2);
}

#[test]
fn rejected_double_escape_reports_the_error_and_allows_another_attempt() {
    let mut app = crate::tests::fixture();
    let mut command = app.snapshot.as_ref().unwrap().commands[0].clone();
    command.state = CommandState::Accepted;
    select_command(&mut app, &command);
    let ctx = egui::Context::default();
    let gesture = |app: &mut App, time| {
        let _ = ctx.run(
            egui::RawInput {
                time: Some(time),
                events: [escape(false), escape(false)].concat(),
                ..Default::default()
            },
            |ctx| {
                focus_editor(ctx, app);
                input(ctx, app);
            },
        );
    };
    gesture(&mut app, 0.1);
    let request = app.settings.pending[0].clone();
    app.backend.emit_for_test(crate::backend::Event::Request(
        request.id,
        Err(crate::backend::Failure {
            message: "interrupt transaction rejected".into(),
            uncertain: false,
        }),
    ));
    app.receive();
    assert!(app.settings.pending.is_empty());
    assert_eq!(app.notices.len(), 1);
    assert_eq!(app.notices[0].2, crate::app::ToastKind::Error);
    assert!(app.notices[0].0.contains("interrupt transaction rejected"));
    assert!(app
        .action_errors
        .iter()
        .any(|(_, message)| message.contains("interrupt transaction rejected")));
    assert_eq!(
        app.snapshot.as_ref().unwrap().commands[0].state,
        CommandState::Accepted,
        "A rejected receipt cannot make the command look stopped"
    );
    gesture(&mut app, 0.5);
    assert_eq!(app.settings.pending.len(), 1);
    assert_ne!(
        app.settings.pending[0].body["request_id"],
        request.body["request_id"]
    );
}
