#[test]
fn chat_snapshot_fallback_keeps_the_current_turn_visible_during_finalization_and_queueing() {
    use factory_core::AgentPhase;
    use factory_protocol::directs::DirectQueueWait;

    let mut app = crate::tests::fixture();
    let snapshot = app.fixture_without_questions();
    snapshot.session_states.clear();
    let command = &mut snapshot.commands[0];
    command.state = CommandState::Accepted;
    command.result = None;
    command.agent_spec.as_mut().unwrap().role = factory_protocol::directs::ROLE.into();
    let direct = crate::tests::fixture_chat(snapshot.projects[0].id, Some(command.id));
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);

    for (phase, queue, label, color, working) in [
        (
            AgentPhase::Succeeded,
            None,
            crate::tr!("Antwort entsteht …"),
            BLUE,
            true,
        ),
        (
            AgentPhase::WaitingInput,
            Some(DirectQueueWait::CurrentTurn),
            crate::tr!("Deine Antwort erforderlich"),
            PURPLE,
            false,
        ),
        (
            AgentPhase::Succeeded,
            Some(DirectQueueWait::Publication),
            crate::tr!("Wartet auf Git-Übernahme"),
            AMBER,
            false,
        ),
    ] {
        let snapshot = app.fixture_snapshot_mut();
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase = phase;
        snapshot.directs[0].queue_wait = queue;
        let snapshot = app.snapshot.as_deref().unwrap();
        let row = app.direct_current_activity(snapshot, &snapshot.directs[0], None);
        assert_eq!(
            (row.label.as_deref(), row.color, row.working),
            (Some(label), color, working)
        );
        let (_, tab_color, tab_working, tab_label) = icon(&app, 0);
        assert_eq!(
            (tab_label.as_deref(), tab_color, tab_working),
            (Some(label), color, working)
        );
    }
}

#[test]
fn chat_snapshot_fallback_keeps_error_details_and_factory_offline_precedence() {
    use factory_core::CommandOutput;

    let mut app = crate::tests::fixture();
    let snapshot = app.fixture_without_questions();
    let command = &mut snapshot.commands[0];
    command.state = CommandState::Failed;
    let detail = "Workspace konnte nicht erstellt werden";
    command.result = Some(CommandOutput::WorkspaceError {
        workspace_error: detail.into(),
    });
    let direct = crate::tests::fixture_chat(snapshot.projects[0].id, Some(command.id));
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);

    for (online, label, color) in [
        (true, detail, RED),
        (false, crate::tr!("Keine Verbindung zur Factory."), AMBER),
    ] {
        app.online = online;
        let (_, tab_color, working, tab_label) = icon(&app, 0);
        assert_eq!(
            (tab_label.as_deref(), tab_color, working),
            (Some(label), color, false)
        );
    }
}

#[test]
fn chat_snapshot_fallback_distinguishes_queued_delivery_from_a_delivered_prompt() {
    let mut app = crate::tests::fixture();
    let snapshot = app.fixture_without_questions();
    let command = &mut snapshot.commands[0];
    command.state = CommandState::Succeeded;
    command.result = None;
    let id = command.id;
    let direct = crate::tests::fixture_chat(snapshot.projects[0].id, Some(id));
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);

    let request = factory_core::RequestId::new();
    for (command_id, actual, label, color, working) in [
        (
            id,
            "queue",
            crate::tr!("Antwort wird vorbereitet …"),
            BLUE,
            true,
        ),
        (id, "delivered", crate::tr!("Fertig"), GREEN, false),
        (id, "cancelled", crate::tr!("Fertig"), GREEN, false),
        (
            CommandId::new(),
            "queue",
            crate::tr!("Fertig"),
            GREEN,
            false,
        ),
    ] {
        app.fixture_snapshot_mut().prompt_deliveries =
            vec![factory_protocol::PromptDeliveryState {
                sequence: 1,
                prompt: "Hallo".into(),
                attachments: vec![],
                command_id,
                prompt_request_id: request,
                operation_id: request,
                requested: factory_protocol::PromptDelivery::Queue,
                actual: actual.into(),
                pending: false,
                interrupt_dispatched: false,
                error: None,
            }];
        let (_, tab_color, tab_working, tab_label) = icon(&app, 0);
        assert_eq!(
            (tab_label.as_deref(), tab_color, tab_working),
            (Some(label), color, working)
        );
    }
}

#[test]
fn direct_decision_updates_menu_list_and_tab_without_opening_or_reloading() {
    use factory_protocol::directs::Direct;
    let mut app = crate::tests::fixture();
    let s = app.fixture_without_questions();
    s.server_capabilities
        .retain(|cap| cap != factory_protocol::desktop_reads::CAPABILITY);
    let command = &mut s.commands[0];
    command.state = CommandState::Succeeded;
    command.agent_progress.as_mut().unwrap().phase = factory_core::AgentPhase::Succeeded;
    let direct = Direct {
        stream_id: Some(command.stream_id),
        ..crate::tests::fixture_chat(s.projects[0].id, Some(command.id))
    };
    s.directs.push(direct.clone());
    let check_menu = |s: &factory_protocol::Snapshot, pending: bool| {
        assert_eq!(
            crate::directs::navigation_indicator(s, direct.project_id, true, None).is_some(),
            pending
        );
        let mut indexed = s.clone();
        indexed
            .server_capabilities
            .push(factory_protocol::desktop_reads::CAPABILITY.into());
        let counts = factory_protocol::desktop_reads::NavigationCounts {
            project_id: direct.project_id,
            directs_attention: Some(if pending {
                factory_protocol::desktop_reads::DirectsAttention::NeedsInput
            } else {
                factory_protocol::desktop_reads::DirectsAttention::Idle
            }),
            ..Default::default()
        };
        let menu =
            crate::directs::navigation_indicator(&indexed, direct.project_id, true, Some(&counts));
        assert_eq!(menu.is_some(), pending);
        if pending {
            assert!(matches!(
                menu,
                Some(crate::design::RowIndicator::Status(
                    egui_phosphor::regular::CHAT_CIRCLE_TEXT,
                    crate::app::PURPLE,
                    _
                ))
            ));
        }
    };

    // The list uses the same decision even before any tab/archive exists.
    for pending in [false, true, false, true] {
        app.fixture_snapshot_mut().directs[0].decision_pending = pending;
        let s = app.snapshot.as_deref().unwrap();
        let row = app.direct_current_activity(s, &s.directs[0], None);
        assert_eq!(row.color, if pending { crate::app::PURPLE } else { GREEN });
        assert!(!row.working);
        check_menu(s, pending);
        assert!(app.tabs.is_empty());
    }

    app.open_direct(&direct);
    let request = ready_read(&mut app);
    let key = target(&app, &app.tabs[0], server(&app));
    // A delayed native execution status must never dismiss user attention.
    for session in [
        TabSessionStatus::Idle,
        TabSessionStatus::Done,
        TabSessionStatus::Working,
    ] {
        receive(
            &mut app,
            request,
            vec![(key, TabStatus { session, ..idle() })],
        );
        for pending in [true, false, true] {
            app.fixture_snapshot_mut().directs[0].decision_pending = pending;
            let s = app.snapshot.as_deref().unwrap();
            let row = app.direct_current_activity(s, &s.directs[0], Some(0));
            assert_eq!(row.color == crate::app::PURPLE, pending);
            assert_eq!(icon(&app, 0).1 == crate::app::PURPLE, pending);
            check_menu(s, pending);
            if pending {
                assert_eq!(row.label.as_deref(), Some(crate::tr!("Bereit")));
                assert_eq!(row.glyph, egui_phosphor::regular::CHAT_CIRCLE_TEXT);
                assert!(!row.working);
            }
        }
    }
}

#[test]
fn accepted_chat_prompt_stays_active_across_receipt_and_stale_idle_summaries() {
    use factory_core::{AgentPhase, SessionContinuation};
    use factory_protocol::directs::Direct;
    let mut app = crate::tests::fixture();
    let s = app.fixture_without_questions();
    let command = &mut s.commands[0];
    command.state = CommandState::Succeeded;
    command.result = None;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    command.agent_spec.as_mut().unwrap().role = factory_protocol::directs::ROLE.into();
    let root = command.id;
    let mut next = command.clone();
    next.id = CommandId::new();
    next.state = CommandState::Accepted;
    next.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: root,
        previous_command_id: root,
    });
    let direct = Direct {
        stream_id: Some(command.stream_id),
        ..crate::tests::fixture_chat(s.projects[0].id, Some(root))
    };
    s.directs.push(direct.clone());
    app.open_direct(&direct);
    let request = ready_read(&mut app);
    let key = target(&app, &app.tabs[0], server(&app));
    let check = |app: &mut App, label, color, working| {
        let status = app.direct_current_activity(
            app.snapshot.as_ref().unwrap(),
            &app.snapshot.as_ref().unwrap().directs[0],
            Some(0),
        );
        assert_eq!(
            (status.label.as_deref(), status.color, status.working),
            (Some(label), color, working)
        );
        let ctx = app.backend.context().clone();
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx));
        assert_eq!(
            ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-opencode-working")))
                .unwrap()
                .1,
            working
        );
    };
    check(&mut app, crate::tr!("Fertig"), GREEN, false);
    app.queued_session_prompts.insert(
        (direct.id, 1),
        (
            None,
            Some(next.id),
            crate::conversation::SubmittedPrompt::new("Hallo erneut", std::iter::empty()),
        ),
    );
    for session in [TabSessionStatus::Idle, TabSessionStatus::Done] {
        receive(
            &mut app,
            request,
            vec![(key, TabStatus { session, ..idle() })],
        );
        check(
            &mut app,
            crate::tr!("Antwort wird vorbereitet …"),
            BLUE,
            true,
        );
    }
    let s = app.fixture_snapshot_mut();
    s.directs[0].current_command_id = Some(next.id);
    s.commands.push(next.clone());
    check(&mut app, crate::tr!("Antwort entsteht …"), BLUE, true);
    let s = app.fixture_snapshot_mut();
    let command = s.commands.iter_mut().find(|c| c.id == next.id).unwrap();
    command.state = CommandState::Succeeded;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    receive(
        &mut app,
        request,
        vec![(
            key,
            TabStatus {
                session: TabSessionStatus::Working,
                ..idle()
            },
        )],
    );
    check(&mut app, crate::tr!("Fertig"), GREEN, false);
}

#[test]
fn confirmed_chat_retry_retires_only_the_matching_failed_placeholder() {
    use crate::conversation::SubmittedPrompt;
    use factory_core::{CommandState, SessionContinuation};
    use factory_protocol::directs::Direct;
    let mut app = crate::tests::fixture();
    let s = app.fixture_snapshot_mut();
    let failed = &mut s.commands[0];
    failed.state = CommandState::Failed;
    failed.agent_spec.as_mut().unwrap().role = factory_protocol::directs::ROLE.into();
    let root = failed.id;
    let mut retry = failed.clone();
    retry.id = CommandId::new();
    retry.state = CommandState::Pending;
    retry.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: root,
        previous_command_id: root,
    });
    let direct = Direct {
        stream_id: Some(retry.stream_id),
        current_command_id: Some(retry.id),
        ..crate::tests::fixture_chat(s.projects[0].id, Some(root))
    };
    s.directs.push(direct.clone());
    s.commands.push(retry.clone());
    app.open_direct(&direct);
    for (n, id, text) in [
        (1, root, "alt"),
        (2, root, "nochmal"),
        (3, retry.id, "nochmal"),
    ] {
        app.queued_session_prompts.insert(
            (direct.id, n),
            (
                None,
                Some(id),
                SubmittedPrompt::new(text, std::iter::empty()),
            ),
        );
    }
    assert_eq!(app.submitted_session_prompts(0)[&2].1, crate::app::RED);
    app.tabs[0].archives.entry(root).or_default().push(std::sync::Arc::new(factory_core::ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: serde_json::json!({"id":factory_core::agent_message_id(retry.id),"type":"user","text":"nochmal"}),
    }));
    assert_eq!(
        app.submitted_session_prompts(0)
            .into_keys()
            .collect::<Vec<_>>(),
        [1]
    );
    assert_eq!(app.queued_session_prompts.len(), 1);
}

#[test]
fn direct_tab_list_composer_and_prompt_follow_the_same_turn() {
    use factory_core::{AgentPhase, CommandState};
    use factory_protocol::directs::Direct;
    use serde_json::json;
    use std::sync::Arc;

    let mut app = crate::tests::fixture();
    let s = app.fixture_without_questions();
    let command = &mut s.commands[0];
    command.state = CommandState::Accepted;
    command.agent_spec.as_mut().unwrap().role = factory_protocol::directs::ROLE.into();
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let root = command.id;
    let direct = Direct {
        stream_id: Some(command.stream_id),
        ..crate::tests::fixture_chat(s.projects[0].id, Some(root))
    };
    s.directs.push(direct.clone());
    app.open_direct(&direct);
    // Exercise the snapshot/archive fallback without an indexed status
    // response. Indexed servers own their current-turn status; a cached
    // Working response must not be used to simulate changing snapshots.

    let ctx = app.backend.context().clone();
    let runner_wait = format!("{}: Windows", crate::tr!("Wartet auf Runner-Rückmeldung"));
    let check = |app: &mut App, label: &str, working| {
        let output = crate::tests::shell_frame(app, egui::vec2(1360.0, 900.0), vec![]);
        let text = crate::tests::frame_text(&output);
        assert!(
            text.iter().any(|line| line.starts_with(label)),
            "{label:?}: {text:?}"
        );
        if label == runner_wait {
            assert!(text
                .iter()
                .filter(|line| line.starts_with(label))
                .all(|line| line.matches("Windows").count() == 1));
        }
        let dots = ctx
            .data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-opencode-working")))
            .unwrap();
        assert_eq!(dots.1, working);
        assert_eq!(icon(app, 0).2, working);
        assert_eq!(icon(app, 0).3.as_deref(), Some(label));
        assert_eq!(
            icon(app, 0).1,
            if working {
                BLUE
            } else if label == runner_wait {
                AMBER
            } else if label == crate::tr!("Fertig") {
                GREEN
            } else {
                PURPLE
            }
        );
    };
    app.queued_session_prompts.insert(
        (direct.id, 1),
        (
            None,
            Some(root),
            crate::conversation::SubmittedPrompt::new("Hallo", std::iter::empty()),
        ),
    );
    app.fixture_snapshot_mut().commands[0].state = CommandState::Pending;
    app.settings.pending.push(crate::persistence::PendingWrite {
        id: 1,
        server: app.server.clone(),
        method: "POST".into(),
        path: format!("/v1/directs/{}/prompt", direct.id),
        label: "Chat".into(),
        body: serde_json::Value::Null,
        import_existing: false,
        local_copy_path: None,
    });
    assert_eq!(
        {
            let (_, color, working, label) = icon(&app, 0);
            (label, color, working)
        },
        (Some(crate::tr!("Wird gesendet …").into()), BLUE, true)
    );
    let sending = app.direct_current_activity(app.snapshot.as_deref().unwrap(), &direct, Some(0));
    assert_eq!(
        (sending.label.as_deref(), sending.color, sending.working),
        (Some(crate::tr!("Wird gesendet …")), BLUE, true)
    );
    app.settings.pending.clear();
    app.fixture_snapshot_mut().directs[0].root_command_id = None;
    check(&mut app, crate::tr!("Antwort wird vorbereitet …"), true);
    app.fixture_snapshot_mut().directs[0].root_command_id = Some(root);
    check(&mut app, crate::tr!("Antwort wird vorbereitet …"), true);
    assert_eq!(
        app.submitted_session_prompts(0)[&1].1,
        crate::conversation::PENDING_PROMPT_MARKER
    );
    {
        let command = &mut app.fixture_snapshot_mut().commands[0];
        let previous = command.agent_progress.clone();
        command.agent_progress = Some(factory_protocol::directs::startup_progress(
            command,
            "runner_wait",
            "Wartet auf die Freigabe des Git-/Worktree-Zugriffs",
        ));
        let status = crate::directs::status(app.snapshot.as_ref().unwrap(), &direct);
        assert_eq!(
            status.label.as_deref(),
            Some("Wartet auf die Freigabe des Git-/Worktree-Zugriffs")
        );
        assert!(!status.working);
        app.fixture_snapshot_mut().commands[0].agent_progress = previous;
    }
    let command = &mut app.fixture_snapshot_mut().commands[0];
    command.state = CommandState::Accepted;
    let running = command.agent_progress.take();
    check(&mut app, crate::tr!("Antwort wird vorbereitet …"), true);
    {
        let mut missing = app.snapshot.as_ref().unwrap().as_ref().clone();
        missing.commands.clear();
        assert_eq!(
            crate::directs::status(&missing, &direct).label.as_deref(),
            Some(crate::tr!("Antwort wird vorbereitet …"))
        );
    }
    for (summary, label) in [
        ("direct-start:worktree:", crate::tr!("Lege Worktree an")),
        (
            "OpenCode lädt den Skill-Katalog",
            "OpenCode lädt den Skill-Katalog",
        ),
        (
            "direct-start:new_step:Details",
            "direct-start:new_step:Details",
        ),
        ("", crate::tr!("Antwort wird vorbereitet …")),
    ] {
        let command = &mut app.fixture_snapshot_mut().commands[0];
        let mut progress = running.clone().unwrap();
        progress.phase = AgentPhase::Starting;
        progress.summary = summary.into();
        command.agent_progress = Some(progress);
        check(&mut app, label, true);
    }
    let command = &mut app.fixture_snapshot_mut().commands[0];
    command.agent_progress = Some(factory_protocol::directs::startup_progress(
        command, "mcp_wait", "GitHub",
    ));
    check(&mut app, &crate::tr!("Warte auf MCP: {}", "GitHub"), true);
    let request = ready_read(&mut app);
    let active = target(&app, &app.tabs[0], server(&app));
    let snapshot = app.fixture_snapshot_mut();
    let runner = snapshot.commands[0].runner_id;
    snapshot
        .runners
        .iter_mut()
        .find(|r| r.id == runner)
        .unwrap()
        .name = "Windows".into();
    snapshot.runner_names.insert(runner, "Windows".into());
    receive(
        &mut app,
        request,
        vec![(
            active,
            TabStatus {
                direct: Some(factory_protocol::desktop_reads::DirectTabActivity {
                    command_id: Some(root),
                    state: factory_protocol::interactive::InteractiveState::Preparing,
                }),
                session: TabSessionStatus::WaitingRunner,
                ..idle()
            },
        )],
    );
    check(&mut app, &runner_wait, false);
    receive(
        &mut app,
        request,
        vec![(
            active,
            TabStatus {
                direct: Some(factory_protocol::desktop_reads::DirectTabActivity {
                    command_id: Some(root),
                    state: factory_protocol::interactive::InteractiveState::Working,
                }),
                session: TabSessionStatus::Working,
                ..idle()
            },
        )],
    );
    check(&mut app, crate::tr!("Antwort entsteht …"), true);
    assert_eq!(app.submitted_session_prompts(0)[&1].1, BLUE);
    app.fixture_snapshot_mut().commands[0].agent_progress = running;
    check(&mut app, crate::tr!("Antwort entsteht …"), true);
    assert_eq!(app.submitted_session_prompts(0)[&1].1, BLUE);
    let mut queued =
        crate::conversation::SubmittedPrompt::new("Nächster Prompt", std::iter::empty());
    queued.native_message_id = Some("msg_factory_queue_test".into());
    app.queued_session_prompts
        .insert((root, 2), (None, Some(root), queued));
    check(&mut app, crate::tr!("Antwort entsteht …"), true);
    assert_eq!(
        app.submitted_session_prompts(0)[&2].1,
        crate::conversation::PENDING_PROMPT_MARKER
    );
    app.tabs[0]
        .message_positions
        .insert("msg_factory_queue_test".into(), 1);
    check(&mut app, crate::tr!("Antwort entsteht …"), true);
    app.queued_session_prompts.remove(&(root, 2));
    app.tab_activity.statuses.clear();
    let list = crate::directs::status(app.snapshot.as_ref().unwrap(), &direct);
    assert_eq!(
        (list.label.as_deref(), list.color, list.working),
        (Some(crate::tr!("Antwort entsteht …")), BLUE, true)
    );
    let message = |sequence, message| {
        Arc::new(factory_core::ArchivedMessage {
            sequence,
            message,
            captured_unix_ms: sequence,
            sample_revision: 1,
        })
    };
    app.tabs[0].archives.insert(
        root,
        vec![message(1, json!({"type":"idle","outcome":"succeeded"}))],
    );
    // Loading terminal transcript content is not a live status update.
    check(&mut app, crate::tr!("Antwort entsteht …"), true);
    app.fixture_snapshot_mut().commands[0].state = CommandState::Succeeded;
    check(&mut app, crate::tr!("Fertig"), false);
    receive(
        &mut app,
        request,
        vec![(
            active,
            TabStatus {
                session: TabSessionStatus::WaitingRunner,
                ..idle()
            },
        )],
    );
    check(&mut app, crate::tr!("Fertig"), false);
    app.tab_activity.statuses.clear();
    app.fixture_snapshot_mut().commands[0]
        .agent_progress
        .as_mut()
        .unwrap()
        .phase = AgentPhase::Unknown;
    check(&mut app, crate::tr!("Fertig"), false);
    app.fixture_snapshot_mut().commands[0].state = CommandState::Accepted;
    app.fixture_snapshot_mut().commands[0]
        .agent_progress
        .as_mut()
        .unwrap()
        .phase = AgentPhase::WaitingInput;
    check(&mut app, crate::tr!("Deine Antwort erforderlich"), false);
    let mut answered = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    answered.command_id = root;
    answered.state = factory_core::QuestionState::Answered;
    app.fixture_snapshot_mut().questions.push(answered);
    check(&mut app, crate::tr!("Deine Antwort erforderlich"), false);
    assert!(crate::directs::navigation_indicator(
        app.snapshot.as_ref().unwrap(),
        direct.project_id,
        true,
        None
    )
    .is_some());
    app.fixture_snapshot_mut().commands[0]
        .agent_progress
        .as_mut()
        .unwrap()
        .phase = AgentPhase::Running;
    app.tabs[0].archives.get_mut(&root).unwrap().push(message(
        2,
        json!({"type":"user","id":factory_core::agent_message_id(root),"text":"Nächster Prompt"}),
    ));
    check(&mut app, crate::tr!("Antwort entsteht …"), true);
    assert!(app.submitted_session_prompts(0).is_empty());
    app.tabs[0].archives.clear();
    let command = &mut app.fixture_snapshot_mut().commands[0];
    command.state = CommandState::Succeeded;
    command.agent_spec.as_mut().unwrap().manual_turn = true;
    app.queued_session_prompts.insert(
        (direct.id, 2),
        (
            None,
            Some(root),
            crate::conversation::SubmittedPrompt::new("Hallo", std::iter::empty()),
        ),
    );
    assert_eq!(app.submitted_session_prompts(0)[&2].1, BLUE);
    check(&mut app, crate::tr!("Fertig"), false);
    let list = crate::directs::status(app.snapshot.as_ref().unwrap(), &direct);
    assert_eq!(
        (list.label.as_deref(), list.color, list.working),
        (Some(crate::tr!("Fertig")), GREEN, false)
    );
    assert!(crate::directs::navigation_indicator(
        app.snapshot.as_ref().unwrap(),
        direct.project_id,
        true,
        None
    )
    .is_none());
}
