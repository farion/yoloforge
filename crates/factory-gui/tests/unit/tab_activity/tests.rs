use super::event_reads::idle;
use super::*;
use factory_core::{CommandId, TicketState};

#[test]
fn prompt_waits_and_work_have_short_labels_and_matching_colors() {
    use factory_core::{AgentPhase, AgentProgress, CommandState};
    use factory_protocol::{directs, interactive};
    let app = crate::tests::fixture();
    let mut snapshot = app.snapshot.as_deref().unwrap().clone();
    snapshot.questions.clear();
    let command = &mut snapshot.commands[0];
    command.state = CommandState::Accepted;
    command.agent_spec.as_mut().unwrap().role = directs::ROLE.into();
    let mut direct = directs::Direct {
        stream_id: Some(command.stream_id),
        ..crate::tests::fixture_chat(snapshot.projects[0].id, Some(command.id))
    };
    for (phase, summary, label, color, working) in [
        (
            AgentPhase::Starting,
            "direct-start:send:",
            crate::tr!("Antwort wird vorbereitet …"),
            BLUE,
            true,
        ),
        (
            AgentPhase::Starting,
            directs::PROMPT_DELIVERY_WAIT,
            crate::tr!("Antwort wird vorbereitet …"),
            BLUE,
            true,
        ),
        (
            AgentPhase::Starting,
            directs::PROMPT_QUEUED_WAIT,
            crate::tr!("Antwort wird vorbereitet …"),
            BLUE,
            true,
        ),
        (
            AgentPhase::Running,
            "OpenCode execution active",
            crate::tr!("Antwort entsteht …"),
            BLUE,
            true,
        ),
    ] {
        let command = &mut snapshot.commands[0];
        command.agent_progress = Some(AgentProgress {
            session_id: command.session_id(),
            message_id: factory_core::agent_message_id(command.id),
            phase,
            summary: summary.into(),
        });
        let state = interactive::state(command, false, false);
        for indexed in [false, true] {
            snapshot.session_states.clear();
            if indexed {
                snapshot
                    .session_states
                    .insert(snapshot.commands[0].id, state.clone());
            }
            let status = crate::directs::status(&snapshot, &direct, true, false, false);
            assert_eq!(
                (status.label.as_deref(), status.color, status.working),
                (Some(label), color, working)
            );
            assert_eq!(
                status.glyph,
                crate::design::labeled_status_icon(label, color)
            );
        }
    }
    use crate::runner_status::Offline;
    snapshot.runners[0].connection = factory_core::ConnectionState::Unreachable;
    snapshot.runners[0].name = "Laptop".into();
    let question = interactive_status(&interactive::InteractiveState::NeedsInput);
    let offline = Offline::direct(&snapshot, &direct, &question);
    assert_eq!(offline.name().as_deref(), Some("Laptop (offline)"));
    let shown = offline.tab(question.clone());
    assert_eq!(
        (shown.color, shown.glyph, &shown.label),
        (MUTED, question.glyph, &question.label)
    );
    let finished = interactive_status(&interactive::InteractiveState::Idle);
    assert!(!Offline::direct(&snapshot, &direct, &finished).is_offline());
    direct.state = directs::DirectState::Archived;
    assert!(!Offline::direct(&snapshot, &direct, &question).is_offline());
    direct.state = directs::DirectState::Open;
    snapshot.runners[0].connection = factory_core::ConnectionState::Online;
    assert_eq!(
        Offline::direct(&snapshot, &direct, &question)
            .tab(question)
            .color,
        PURPLE
    );
}

pub(super) fn ready_read(app: &mut App) -> u64 {
    app.fixture_snapshot_mut()
        .server_capabilities
        .push(TAB_STATUS_CAPABILITY.into());
    let ctx = app.backend.context().clone();
    poll(app, &ctx);
    app.tab_activity.request
}

pub(super) fn icon(app: &App, index: usize) -> (&'static str, egui::Color32, bool, Option<String>) {
    let status = app.top_tab_status(index);
    (
        status.glyph,
        status.color,
        status.working,
        status.label.map(|label| label.into_owned()),
    )
}

#[test]
fn presence_recolors_background_tabs_without_replacing_glyphs_labels_or_timers() {
    use factory_core::ConnectionState::{Online, Unreachable};
    let mut app = crate::tests::fixture();
    let intent = app.snapshot.as_ref().unwrap().tickets[0].id;
    app.view_intent(intent);
    let request = ready_read(&mut app);
    let key = app.tab_activity.tabs[0];
    let s = app.fixture_snapshot_mut();
    let runner_id = Some(s.runners[0].id);
    s.commands.clear();
    s.tickets.clear();
    for (state, expected) in [
        (TicketState::WaitingRunner, AMBER),
        (TicketState::InProgress, BLUE),
        (TicketState::WaitingAcceptance, PURPLE),
        (TicketState::DispatchBlocked, RED),
        (TicketState::Done, GREEN),
        (TicketState::Cancelled, MUTED),
    ] {
        receive(
            &mut app,
            request,
            vec![(
                key,
                TabStatus {
                    runner_id,
                    intent_status: Some(state),
                    intent_state_changed_unix_ms: 1,
                    awaiting_title: false,
                    session: TabSessionStatus::Working,
                    direct: None,
                },
            )],
        );
        let before = icon(&app, 0);
        assert_eq!(before.1, expected, "{state:?}");
        app.fixture_snapshot_mut().runners[0].connection = Unreachable;
        let offline = icon(&app, 0);
        assert_eq!(
            (offline.0, offline.2, &offline.3),
            (before.0, before.2, &before.3)
        );
        assert_eq!(
            offline.1,
            if state == TicketState::Done {
                GREEN
            } else {
                MUTED
            }
        );
        app.fixture_snapshot_mut().runners[0].connection = Online;
        assert_eq!(icon(&app, 0), before);
        assert_eq!(app.tab_activity.request, request);
    }
}

#[test]
fn foreground_and_background_tabs_keep_the_same_complete_status() {
    let (mut app, project) = crate::tests::project_fixture();
    let first = app.snapshot.as_ref().unwrap().commands[0].id;
    app.open_session(project, first);
    app.push_session_tab(project, CommandId::new(), "Queued".into(), None);
    let snapshot = app.fixture_snapshot_mut();
    let mut queued_ticket = snapshot.tickets[0].clone();
    queued_ticket.id = factory_core::TicketId::new();
    queued_ticket.status = TicketState::Backlog;
    queued_ticket.execution_command = None;
    let queued_id = queued_ticket.id;
    snapshot.tickets.push(queued_ticket);
    app.tabs[1].intent = Some(queued_id);
    let request = ready_read(&mut app);
    let active = target(&app, &app.tabs[0], server(&app));
    let queued = target(&app, &app.tabs[1], server(&app));
    let running = TabStatus {
        session: TabSessionStatus::Working,
        ..idle()
    };
    let waiting = TabStatus {
        intent_status: Some(TicketState::Backlog),
        awaiting_title: true,
        ..idle()
    };
    receive(
        &mut app,
        request,
        vec![(active, running.clone()), (queued, waiting)],
    );
    let before = [icon(&app, 0), icon(&app, 1)];
    assert!(before[0].2);
    assert_eq!(before[1].0, egui_phosphor::regular::CLOCK);
    assert!(!before[1].2);

    // The indexed view can replace both its command and Intent lists when switching tabs.
    let snapshot = app.fixture_snapshot_mut();
    snapshot.commands.clear();
    snapshot.tickets.clear();
    app.active_tab = 1;
    app.tabs[0].selected_execution = Some(CommandId::new());
    let ctx = app.backend.context().clone();
    poll(&mut app, &ctx);
    assert_eq!(app.tab_activity.request, request);
    assert_eq!([icon(&app, 0), icon(&app, 1)], before);

    receive(&mut app, request, Vec::new());
    assert_eq!(
        [icon(&app, 0), icon(&app, 1)],
        before,
        "failed read preserves the last status"
    );
    let done = TabStatus {
        session: TabSessionStatus::Done,
        ..running
    };
    receive(&mut app, request, vec![(active, done)]);
    assert_eq!(icon(&app, 0).0, egui_phosphor::regular::CHECK);
    assert!(!icon(&app, 0).2);
}

#[test]
fn switching_intent_phases_keeps_the_top_tab_status_and_poll_target() {
    use factory_core::{AgentPhase, CommandState, TicketState};

    let mut app = crate::tests::fixture();
    let snapshot = app.fixture_without_questions();
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let implementation = snapshot.commands[0].clone();
    let mut discussion = implementation.clone();
    discussion.id = CommandId::new();
    discussion.state = CommandState::Succeeded;
    discussion.agent_spec.as_mut().unwrap().discussion = true;
    snapshot.commands.push(discussion.clone());
    let intent = snapshot.tickets[0].id;
    app.view_intent(intent);
    let legacy = icon(&app, 0);
    assert!(legacy.2);
    let snapshot = app.snapshot.clone().unwrap();
    app.switch_intent_run(0, &snapshot, intent, &discussion);
    assert_eq!(icon(&app, 0), legacy);

    let request = ready_read(&mut app);
    let status_target = app.tab_activity.tabs[0];
    assert_eq!(status_target.root, CommandId(intent.0));
    let running = TabStatus {
        intent_status: Some(TicketState::InProgress),
        session: TabSessionStatus::Working,
        ..idle()
    };
    receive(&mut app, request, vec![(status_target, running.clone())]);
    let before = icon(&app, 0);
    assert!(before.2);

    let ctx = app.backend.context().clone();
    for run in [&implementation, &discussion, &implementation] {
        app.switch_intent_run(0, &snapshot, intent, run);
        assert_eq!(app.tabs[0].root, run.id);
        poll(&mut app, &ctx);
        assert_eq!(app.tab_activity.request, request);
        assert_eq!(icon(&app, 0), before);
    }

    // A scoped snapshot can temporarily contain only the viewed transcript.
    app.switch_intent_run(0, &snapshot, intent, &discussion);
    app.fixture_snapshot_mut()
        .commands
        .retain(|c| c.id == discussion.id);
    poll(&mut app, &ctx);
    assert_eq!(app.tab_activity.tabs, vec![status_target]);
    assert_eq!(icon(&app, 0), before);

    let done = TabStatus {
        intent_status: Some(TicketState::Done),
        session: TabSessionStatus::Done,
        ..running
    };
    receive(&mut app, request, vec![(status_target, done)]);
    assert_eq!(icon(&app, 0).0, crate::design::status_icon(GREEN));
    assert!(!icon(&app, 0).2);
}

#[test]
fn a_replaced_tab_does_not_inherit_stale_status() {
    let (mut app, project) = crate::tests::project_fixture();
    app.push_session_tab(project, CommandId::new(), "Session".into(), None);
    let old_request = ready_read(&mut app);
    let old = target(&app, &app.tabs[0], server(&app));
    app.tabs[0].root = CommandId::new();
    let current = target(&app, &app.tabs[0], server(&app));
    let ctx = app.backend.context().clone();
    poll(&mut app, &ctx);
    let request = app.tab_activity.request;
    let working = TabStatus {
        session: TabSessionStatus::Working,
        ..idle()
    };
    receive(&mut app, old_request, vec![(old, working.clone())]);
    assert!(app.tab_activity.statuses.is_empty());
    receive(&mut app, request, vec![(current, working)]);
    assert!(icon(&app, 0).2);
}

#[test]
fn indexed_direct_status_tracks_server_responses_not_stale_snapshot_commands() {
    use factory_protocol::directs::Direct;
    let mut app = crate::tests::fixture();
    let s = app.fixture_without_questions();
    let command = &mut s.commands[0];
    command.state = CommandState::Pending;
    let direct = Direct {
        stream_id: Some(command.stream_id),
        release_agent: true,
        ..crate::tests::fixture_chat(s.projects[0].id, Some(command.id))
    };
    s.directs.push(direct.clone());
    app.open_direct(&direct);
    let request = ready_read(&mut app);
    let key = target(&app, &app.tabs[0], server(&app));
    for (session, label, working, color) in [
        (
            TabSessionStatus::Working,
            crate::tr!("Antwort entsteht …"),
            true,
            BLUE,
        ),
        (
            TabSessionStatus::Queued,
            crate::tr!("Antwort wird vorbereitet …"),
            true,
            BLUE,
        ),
        (
            TabSessionStatus::NeedsAnswer,
            crate::tr!("Bereit"),
            false,
            PURPLE,
        ),
        (TabSessionStatus::Idle, crate::tr!("Fertig"), false, GREEN),
        (TabSessionStatus::Done, crate::tr!("Fertig"), false, GREEN),
    ] {
        let state = match session {
            TabSessionStatus::Working => factory_protocol::interactive::InteractiveState::Working,
            TabSessionStatus::Queued => factory_protocol::interactive::InteractiveState::Preparing,
            TabSessionStatus::NeedsAnswer => {
                factory_protocol::interactive::InteractiveState::NeedsInput
            }
            _ => factory_protocol::interactive::InteractiveState::Idle,
        };
        receive(
            &mut app,
            request,
            vec![(
                key,
                TabStatus {
                    direct: Some(factory_protocol::desktop_reads::DirectTabActivity {
                        command_id: direct.current_command_id,
                        state,
                    }),
                    session,
                    ..idle()
                },
            )],
        );
        for selected in [0, 1, 0] {
            app.active_tab = selected;
            let status = icon(&app, 0);
            assert_eq!(status.3.as_deref(), Some(label));
            assert_eq!((status.2, status.1), (working, color));
            if color == PURPLE {
                assert_eq!(status.0, egui_phosphor::regular::CHAT_CIRCLE_TEXT);
            }
            let snapshot = app.snapshot.as_deref().unwrap();
            let composer = app.direct_current_activity(snapshot, &snapshot.directs[0], Some(0));
            assert_eq!((composer.working, composer.color), (working, color));
            let snapshot = app.fixture_snapshot_mut();
            snapshot.session_states.insert(
                direct.current_command_id.unwrap(),
                if working {
                    factory_protocol::interactive::InteractiveState::Idle
                } else {
                    factory_protocol::interactive::InteractiveState::Working
                },
            );
            assert_eq!(
                (icon(&app, 0).2, icon(&app, 0).1),
                (working, color),
                "A view response must not overwrite independently polled activity"
            );
            let ctx = app.backend.context().clone();
            poll(&mut app, &ctx);
            assert_eq!(
                app.tab_activity.request, request,
                "Tab selection must not request another status"
            );
        }
    }
    let snapshot = app.fixture_snapshot_mut();
    snapshot
        .runner_names
        .insert(snapshot.commands[0].runner_id, "Windows".into());
    receive(
        &mut app,
        request,
        vec![(
            key,
            TabStatus {
                direct: Some(factory_protocol::desktop_reads::DirectTabActivity {
                    command_id: direct.current_command_id,
                    state: factory_protocol::interactive::InteractiveState::Preparing,
                }),
                session: TabSessionStatus::WaitingRunner,
                ..idle()
            },
        )],
    );
    assert_eq!(
        icon(&app, 0),
        (
            egui_phosphor::regular::CLOCK,
            AMBER,
            false,
            Some(format!(
                "{}: Windows",
                crate::tr!("Wartet auf Runner-Rückmeldung")
            ))
        )
    );
    for detail in [
        "Wartet auf den laufenden Auftrag in dieser Session",
        "Wartet auf die Workspace-Vorbereitung",
        "Wartet auf die Freigabe des Worktrees",
        "Wartet auf die Freigabe des Git-/Worktree-Zugriffs",
    ] {
        let command = &mut app.fixture_snapshot_mut().commands[0];
        command.agent_progress = Some(factory_protocol::directs::startup_progress(
            command,
            "runner_wait",
            detail,
        ));
        receive(
            &mut app,
            request,
            vec![(
                key,
                TabStatus {
                    direct: Some(factory_protocol::desktop_reads::DirectTabActivity {
                        command_id: direct.current_command_id,
                        state: factory_protocol::interactive::InteractiveState::Paused,
                    }),
                    session: TabSessionStatus::Queued,
                    ..idle()
                },
            )],
        );
        let status = icon(&app, 0);
        assert_eq!(status.3.as_deref(), Some(crate::tr!("Projekt pausiert")));
        assert_eq!((status.2, status.1), (false, AMBER));
    }
    for session in [
        TabSessionStatus::Idle,
        TabSessionStatus::Done,
        TabSessionStatus::Working,
    ] {
        let s = app.fixture_snapshot_mut();
        s.directs[0].queue_wait = Some(factory_protocol::directs::DirectQueueWait::Publication);
        receive(
            &mut app,
            request,
            vec![(
                key,
                TabStatus {
                    direct: Some(factory_protocol::desktop_reads::DirectTabActivity {
                        command_id: direct.current_command_id,
                        state: factory_protocol::interactive::InteractiveState::Finalizing,
                    }),
                    session,
                    ..idle()
                },
            )],
        );
        let status = icon(&app, 0);
        assert_eq!(status.3.as_deref(), Some(crate::tr!("Antwort entsteht …")));
        assert_eq!((status.2, status.1), (true, BLUE));
    }
    let mut question = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    question.command_id = direct.current_command_id.unwrap();
    question.state = factory_core::QuestionState::Pending;
    for (kind, label) in [
        (
            factory_core::QuestionKind::Form,
            crate::tr!("Deine Antwort erforderlich"),
        ),
        (
            factory_core::QuestionKind::Permission,
            crate::tr!("Freigabe erforderlich"),
        ),
    ] {
        question.external.kind = kind;
        app.fixture_snapshot_mut().questions = vec![question.clone()];
        receive(
            &mut app,
            request,
            vec![(
                key,
                TabStatus {
                    direct: Some(factory_protocol::desktop_reads::DirectTabActivity {
                        command_id: direct.current_command_id,
                        state: factory_protocol::interactive::InteractiveState::NeedsInput,
                    }),
                    session: TabSessionStatus::NeedsAnswer,
                    ..idle()
                },
            )],
        );
        assert_eq!(icon(&app, 0).3.as_deref(), Some(label));
    }
    app.fixture_snapshot_mut().questions.clear();
    receive(
        &mut app,
        request,
        vec![(
            key,
            TabStatus {
                direct: Some(factory_protocol::desktop_reads::DirectTabActivity {
                    command_id: None,
                    state: factory_protocol::interactive::InteractiveState::Idle,
                }),
                session: TabSessionStatus::Idle,
                ..idle()
            },
        )],
    );
    assert_eq!(icon(&app, 0).1, MUTED);
    assert_eq!(icon(&app, 0).3.as_deref(), Some(crate::tr!("Neuer Chat")));
    app.fixture_snapshot_mut().directs.clear();
    receive(
        &mut app,
        request,
        vec![(
            key,
            TabStatus {
                session: TabSessionStatus::Done,
                ..idle()
            },
        )],
    );
    assert_eq!(
        icon(&app, 0).1,
        PURPLE,
        "A native stop alone cannot complete a chat"
    );
    assert_eq!(icon(&app, 0).0, egui_phosphor::regular::CHAT_CIRCLE_TEXT);
    prompt_accepted(&mut app, direct.id);
    assert!(direct_status(&app, 0).is_none());
    receive(
        &mut app,
        request,
        vec![(
            key,
            TabStatus {
                runner_id: None,
                intent_state_changed_unix_ms: 0,
                direct: None,
                intent_status: None,
                awaiting_title: false,
                session: TabSessionStatus::Idle,
            },
        )],
    );
    assert!(
        direct_status(&app, 0).is_none(),
        "A pre-write response cannot undo a new prompt receipt"
    );
}

#[test]
fn wait_summary_carries_time_and_stays_a_clock_on_every_selected_tab() {
    let mut app = crate::tests::fixture();
    let intent = app.snapshot.as_ref().unwrap().tickets[0].id;
    app.view_intent(intent);
    let request = ready_read(&mut app);
    let key = app.tab_activity.tabs[0];
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    for &state in factory_core::TicketState::ALL
        .iter()
        .filter(|s| s.pill_status() == "technical")
    {
        for since in [now, 1, now] {
            receive(
                &mut app,
                request,
                vec![(
                    key,
                    TabStatus {
                        intent_status: Some(state),
                        intent_state_changed_unix_ms: since,
                        session: TabSessionStatus::Working,
                        ..idle()
                    },
                )],
            );
            let expected = if since == now || state.wait_yellow_after_ms().is_none() {
                BLUE
            } else {
                AMBER
            };
            let shown = icon(&app, 0);
            assert_eq!(
                (shown.0, shown.1, shown.2),
                (egui_phosphor::regular::CLOCK, expected, false),
                "{state:?}"
            );
            assert_eq!(app.tab_activity.request, request);
        }
    }
}

include!("chat_turn_activity.rs");
