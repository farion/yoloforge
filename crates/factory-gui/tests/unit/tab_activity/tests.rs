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
    let mut direct = directs::Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false,
        id: CommandId::new(), project_id: snapshot.projects[0].id,
        state: directs::DirectState::Open, stream_id: Some(command.stream_id), created_unix_ms: 1,
        root_command_id: Some(command.id), current_command_id: Some(command.id), reference: None,
        selection: None, preparation_failed: false, release_agent: false };
    for (phase, summary, label, color, working) in [
        (AgentPhase::Starting, "direct-start:send:", crate::tr!("Antwort wird vorbereitet …"), BLUE, true),
        (AgentPhase::Starting, directs::PROMPT_DELIVERY_WAIT, crate::tr!("Antwort wird vorbereitet …"), BLUE, true),
        (AgentPhase::Starting, directs::PROMPT_QUEUED_WAIT, crate::tr!("Antwort wird vorbereitet …"), BLUE, true),
        (AgentPhase::Running, "OpenCode execution active", crate::tr!("Antwort entsteht …"), BLUE, true),
    ] {
        let command = &mut snapshot.commands[0];
        command.agent_progress = Some(AgentProgress { session_id: command.session_id(),
            message_id: factory_core::agent_message_id(command.id), phase, summary: summary.into() });
        let state = interactive::state(command, false, false);
        for indexed in [false, true] {
            snapshot.session_states.clear();
            if indexed { snapshot.session_states.insert(snapshot.commands[0].id, state.clone()); }
            let status = crate::directs::status(&snapshot, &direct, true, false, false);
            assert_eq!((status.label.as_deref(), status.color, status.working), (Some(label), color, working));
            assert_eq!(status.glyph, crate::design::labeled_status_icon(label, color));
        }
    }
    use crate::runner_status::Offline;
    snapshot.runners[0].connection = factory_core::ConnectionState::Unreachable;
    snapshot.runners[0].name = "Laptop".into();
    let question = interactive_status(&interactive::InteractiveState::NeedsInput);
    let offline = Offline::direct(&snapshot, &direct, &question);
    assert_eq!(offline.name().as_deref(), Some("Laptop (offline)"));
    let shown = offline.tab(question.clone());
    assert_eq!((shown.color, shown.glyph, &shown.label), (MUTED, question.glyph, &question.label));
    let finished = interactive_status(&interactive::InteractiveState::Idle);
    assert!(!Offline::direct(&snapshot, &direct, &finished).is_offline());
    direct.state = directs::DirectState::Archived;
    assert!(!Offline::direct(&snapshot, &direct, &question).is_offline());
    direct.state = directs::DirectState::Open;
    snapshot.runners[0].connection = factory_core::ConnectionState::Online;
    assert_eq!(Offline::direct(&snapshot, &direct, &question).tab(question).color, PURPLE);
}

pub(super) fn ready_read(app: &mut App) -> u64 {
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .server_capabilities.push(TAB_STATUS_CAPABILITY.into());
    let ctx = app.backend.context().clone();
    poll(app, &ctx);
    app.tab_activity.request
}

pub(super) fn icon(app: &App, index: usize) -> (&'static str, egui::Color32, bool, Option<String>) {
    let status = app.top_tab_status(index);
    (status.glyph, status.color, status.working, status.label.map(|label| label.into_owned()))
}

#[test]
fn presence_recolors_background_tabs_without_replacing_glyphs_labels_or_timers() {
    use factory_core::ConnectionState::{Online, Unreachable};
    let mut app = crate::tests::fixture();
    let intent = app.snapshot.as_ref().unwrap().tickets[0].id;
    app.view_intent(intent);
    let request = ready_read(&mut app);
    let key = app.tab_activity.tabs[0];
    let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    let runner_id = Some(s.runners[0].id);
    s.commands.clear();
    s.tickets.clear();
    for (state, expected) in [(TicketState::WaitingRunner, AMBER), (TicketState::InProgress, BLUE),
        (TicketState::WaitingAcceptance, PURPLE), (TicketState::DispatchBlocked, RED),
        (TicketState::Done, GREEN), (TicketState::Cancelled, MUTED)] {
        receive(&mut app, request, vec![(key, TabStatus {
            runner_id, intent_status: Some(state), intent_state_changed_unix_ms: 1,
            awaiting_title: false, session: TabSessionStatus::Working, direct: None,
        })]);
        let before = icon(&app, 0);
        assert_eq!(before.1, expected, "{state:?}");
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection = Unreachable;
        let offline = icon(&app, 0);
        assert_eq!((offline.0, offline.2, &offline.3), (before.0, before.2, &before.3));
        assert_eq!(offline.1, if state == TicketState::Done { GREEN } else { MUTED });
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection = Online;
        assert_eq!(icon(&app, 0), before);
        assert_eq!(app.tab_activity.request, request);
    }
}

#[test]
fn foreground_and_background_tabs_keep_the_same_complete_status() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let first = app.snapshot.as_ref().unwrap().commands[0].id;
    app.open_session(project, first);
    app.push_session_tab(project, CommandId::new(), "Queued".into(), None);
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut queued_ticket = snapshot.tickets[0].clone();
    queued_ticket.id = factory_core::TicketId::new();
    queued_ticket.status = TicketState::Backlog;
    queued_ticket.execution_command = None;
    app.tabs[1].intent = Some(queued_ticket.id);
    snapshot.tickets.push(queued_ticket);
    let request = ready_read(&mut app);
    let active = target(&app, &app.tabs[0], server(&app));
    let queued = target(&app, &app.tabs[1], server(&app));
    let running = TabStatus { runner_id: None, intent_state_changed_unix_ms: 0, direct: None, intent_status: None, awaiting_title: false, session: TabSessionStatus::Working };
    let waiting = TabStatus { runner_id: None, intent_state_changed_unix_ms: 0, direct: None, intent_status: Some(TicketState::Backlog), awaiting_title: true, session: TabSessionStatus::Idle };
    receive(&mut app, request, vec![(active, running.clone()), (queued, waiting)]);
    let before = [icon(&app, 0), icon(&app, 1)];
    assert!(before[0].2);
    assert_eq!(before[1].0, egui_phosphor::regular::CLOCK);
    assert!(!before[1].2);

    // The indexed view can replace both its command and Intent lists when switching tabs.
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands.clear();
    snapshot.tickets.clear();
    app.active_tab = 1;
    app.tabs[0].selected_execution = Some(CommandId::new());
    let ctx = app.backend.context().clone();
    poll(&mut app, &ctx);
    assert_eq!(app.tab_activity.request, request);
    assert_eq!([icon(&app, 0), icon(&app, 1)], before);

    receive(&mut app, request, Vec::new());
    assert_eq!([icon(&app, 0), icon(&app, 1)], before, "failed read preserves the last status");
    let done = TabStatus { session: TabSessionStatus::Done, ..running };
    receive(&mut app, request, vec![(active, done)]);
    assert_eq!(icon(&app, 0).0, egui_phosphor::regular::CHECK);
    assert!(!icon(&app, 0).2);
}

#[test]
fn switching_intent_phases_keeps_the_top_tab_status_and_poll_target() {
    use factory_core::{AgentPhase, CommandState, TicketState};
    use std::sync::Arc;

    let mut app = crate::tests::fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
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
    let running = TabStatus { runner_id: None, intent_state_changed_unix_ms: 0, direct: None, intent_status: Some(TicketState::InProgress), awaiting_title: false, session: TabSessionStatus::Working };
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
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands.retain(|c| c.id == discussion.id);
    poll(&mut app, &ctx);
    assert_eq!(app.tab_activity.tabs, vec![status_target]);
    assert_eq!(icon(&app, 0), before);

    let done = TabStatus { intent_status: Some(TicketState::Done), session: TabSessionStatus::Done, ..running };
    receive(&mut app, request, vec![(status_target, done)]);
    assert_eq!(icon(&app, 0).0, crate::design::status_icon(GREEN));
    assert!(!icon(&app, 0).2);
}

#[test]
fn a_replaced_tab_does_not_inherit_stale_status() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    app.push_session_tab(project, CommandId::new(), "Session".into(), None);
    let old_request = ready_read(&mut app);
    let old = target(&app, &app.tabs[0], server(&app));
    app.tabs[0].root = CommandId::new();
    let current = target(&app, &app.tabs[0], server(&app));
    let ctx = app.backend.context().clone();
    poll(&mut app, &ctx);
    let request = app.tab_activity.request;
    let working = TabStatus { runner_id: None, intent_state_changed_unix_ms: 0, direct: None, intent_status: None, awaiting_title: false, session: TabSessionStatus::Working };
    receive(&mut app, old_request, vec![(old, working.clone())]);
    assert!(app.tab_activity.statuses.is_empty());
    receive(&mut app, request, vec![(current, working)]);
    assert!(icon(&app, 0).2);
}

#[test]
fn indexed_direct_status_tracks_server_responses_not_stale_snapshot_commands() {
    use factory_protocol::directs::{Direct, DirectState};
    let mut app = crate::tests::fixture();
    let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    let command = &mut s.commands[0];
    command.state = CommandState::Pending;
    let direct = Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false, id: CommandId::new(), project_id: s.projects[0].id,
        state: DirectState::Open, stream_id: Some(command.stream_id), created_unix_ms: 1,
        root_command_id: Some(command.id), current_command_id: Some(command.id), reference: None,
        selection: None, preparation_failed: false, release_agent: true };
    s.directs.push(direct.clone());
    app.open_direct(&direct);
    let request = ready_read(&mut app);
    let key = target(&app, &app.tabs[0], server(&app));
    for (session, label, working, color) in [
        (TabSessionStatus::Working, crate::tr!("Antwort entsteht …"), true, BLUE),
        (TabSessionStatus::Queued, crate::tr!("Antwort wird vorbereitet …"), true, BLUE),
        (TabSessionStatus::NeedsAnswer, crate::tr!("Bereit"), false, PURPLE),
        (TabSessionStatus::Idle, crate::tr!("Fertig"), false, GREEN),
        (TabSessionStatus::Done, crate::tr!("Fertig"), false, GREEN),
    ] {
        let state=match session {
            TabSessionStatus::Working=>factory_protocol::interactive::InteractiveState::Working,
            TabSessionStatus::Queued=>factory_protocol::interactive::InteractiveState::Preparing,
            TabSessionStatus::NeedsAnswer=>factory_protocol::interactive::InteractiveState::NeedsInput,
            _=>factory_protocol::interactive::InteractiveState::Idle,
        };
        receive(&mut app, request, vec![(key, TabStatus {
            runner_id: None, intent_state_changed_unix_ms: 0,
            direct: Some(factory_protocol::desktop_reads::DirectTabActivity {command_id:direct.current_command_id,state}),
            intent_status: None,
            awaiting_title: false, session })]);
        for selected in [0,1,0] {
            app.active_tab=selected;
            let status = icon(&app, 0);
            assert_eq!(status.3.as_deref(), Some(label));
            assert_eq!((status.2, status.1), (working, color));
            if color == PURPLE {
                assert_eq!(status.0, egui_phosphor::regular::CHAT_CIRCLE_TEXT);
            }
            let snapshot=app.snapshot.as_deref().unwrap();
            let composer=app.direct_current_activity(snapshot,&snapshot.directs[0],Some(0));
            assert_eq!((composer.working,composer.color),(working,color));
            let snapshot=std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.session_states.insert(direct.current_command_id.unwrap(),
                if working {factory_protocol::interactive::InteractiveState::Idle}
                else {factory_protocol::interactive::InteractiveState::Working});
            assert_eq!((icon(&app,0).2,icon(&app,0).1),(working,color),
                "A view response must not overwrite independently polled activity");
            let ctx=app.backend.context().clone();
            poll(&mut app,&ctx);
            assert_eq!(app.tab_activity.request,request,"Tab selection must not request another status");
        }
    }
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.runner_names.insert(snapshot.commands[0].runner_id, "Windows".into());
    receive(&mut app, request, vec![(key, TabStatus {
        runner_id: None, intent_state_changed_unix_ms: 0, direct: Some(factory_protocol::desktop_reads::DirectTabActivity {
            command_id: direct.current_command_id, state: factory_protocol::interactive::InteractiveState::Preparing,
        }), intent_status: None, awaiting_title: false, session: TabSessionStatus::WaitingRunner,
    })]);
    assert_eq!(icon(&app, 0), (egui_phosphor::regular::CLOCK, AMBER, false,
        Some(format!("{}: Windows", crate::tr!("Wartet auf Runner-Rückmeldung")))));
    for detail in [
        "Wartet auf den laufenden Auftrag in dieser Session",
        "Wartet auf die Workspace-Vorbereitung",
        "Wartet auf die Freigabe des Worktrees",
        "Wartet auf die Freigabe des Git-/Worktree-Zugriffs",
    ] {
        let command = &mut std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0];
        command.agent_progress = Some(factory_protocol::directs::startup_progress(command,
            "runner_wait", detail));
        receive(&mut app, request, vec![(key, TabStatus {
            runner_id: None, intent_state_changed_unix_ms: 0,
            direct: Some(factory_protocol::desktop_reads::DirectTabActivity {
                command_id:direct.current_command_id,
                state:factory_protocol::interactive::InteractiveState::Paused,
            }), intent_status: None, awaiting_title: false, session: TabSessionStatus::Queued })]);
        let status = icon(&app, 0);
        assert_eq!(status.3.as_deref(), Some(crate::tr!("Projekt pausiert")));
        assert_eq!((status.2, status.1), (false, AMBER));
    }
    for session in [TabSessionStatus::Idle,TabSessionStatus::Done,TabSessionStatus::Working] {
        let s=std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.directs[0].queue_wait=Some(factory_protocol::directs::DirectQueueWait::Publication);
        receive(&mut app,request,vec![(key,TabStatus {
            runner_id: None, intent_state_changed_unix_ms: 0,
            direct:Some(factory_protocol::desktop_reads::DirectTabActivity {command_id:direct.current_command_id,
                state:factory_protocol::interactive::InteractiveState::Finalizing}),
            intent_status:None,awaiting_title:false,session})]);
        let status=icon(&app,0);
        assert_eq!(status.3.as_deref(),Some(crate::tr!("Antwort entsteht …")));
        assert_eq!((status.2,status.1),(true,BLUE));
    }
    let mut question = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    question.command_id = direct.current_command_id.unwrap();
    question.state = factory_core::QuestionState::Pending;
    for (kind, label) in [
        (factory_core::QuestionKind::Form, crate::tr!("Deine Antwort erforderlich")),
        (factory_core::QuestionKind::Permission, crate::tr!("Freigabe erforderlich")),
    ] {
        question.external.kind = kind;
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).questions = vec![question.clone()];
        receive(&mut app, request, vec![(key, TabStatus {
            runner_id: None, intent_state_changed_unix_ms: 0, direct: Some(factory_protocol::desktop_reads::DirectTabActivity {
                command_id: direct.current_command_id, state: factory_protocol::interactive::InteractiveState::NeedsInput,
            }), intent_status: None, awaiting_title: false, session: TabSessionStatus::NeedsAnswer,
        })]);
        assert_eq!(icon(&app, 0).3.as_deref(), Some(label));
    }
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).questions.clear();
    receive(&mut app, request, vec![(key, TabStatus {
        runner_id: None, intent_state_changed_unix_ms: 0, direct: Some(factory_protocol::desktop_reads::DirectTabActivity {
            command_id: None, state: factory_protocol::interactive::InteractiveState::Idle,
        }), intent_status: None, awaiting_title: false, session: TabSessionStatus::Idle,
    })]);
    assert_eq!(icon(&app, 0).1, MUTED);
    assert_eq!(icon(&app, 0).3.as_deref(), Some(crate::tr!("Neuer Chat")));
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).directs.clear();
    receive(&mut app, request, vec![(key, TabStatus {
        runner_id: None, intent_state_changed_unix_ms: 0, direct: None, intent_status: None,
        awaiting_title: false, session: TabSessionStatus::Done,
    })]);
    assert_eq!(icon(&app, 0).1, PURPLE, "A native stop alone cannot complete a chat");
    assert_eq!(icon(&app, 0).0, egui_phosphor::regular::CHAT_CIRCLE_TEXT);
    prompt_accepted(&mut app,direct.id);
    assert!(direct_status(&app,0).is_none());
    receive(&mut app,request,vec![(key,TabStatus {runner_id: None, intent_state_changed_unix_ms:0,direct:None,intent_status:None,
        awaiting_title:false,session:TabSessionStatus::Idle})]);
    assert!(direct_status(&app,0).is_none(),"A pre-write response cannot undo a new prompt receipt");
}

#[test]
fn wait_summary_carries_time_and_stays_a_clock_on_every_selected_tab() {
    let mut app = crate::tests::fixture();
    let intent = app.snapshot.as_ref().unwrap().tickets[0].id;
    app.view_intent(intent);
    let request = ready_read(&mut app);
    let key = app.tab_activity.tabs[0];
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    for &state in factory_core::TicketState::ALL.iter().filter(|s| s.pill_status() == "technical") {
        for since in [now, 1, now] {
            receive(&mut app, request, vec![(key, TabStatus {
                intent_status: Some(state), runner_id: None, intent_state_changed_unix_ms: since,
                awaiting_title: false, session: TabSessionStatus::Working, direct: None,
            })]);
            let expected = if since == now || state.wait_yellow_after_ms().is_none() { BLUE } else { AMBER };
            let shown = icon(&app, 0);
            assert_eq!((shown.0, shown.1, shown.2),
                (egui_phosphor::regular::CLOCK, expected, false), "{state:?}");
            assert_eq!(app.tab_activity.request, request);
        }
    }
}

#[test]
fn direct_decision_updates_menu_list_and_tab_without_opening_or_reloading() {
    use factory_protocol::directs::{Direct, DirectState};
    use std::sync::Arc;
    let mut app = crate::tests::fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    s.server_capabilities.retain(|cap| cap != factory_protocol::desktop_reads::CAPABILITY);
    let command = &mut s.commands[0];
    command.state = CommandState::Succeeded;
    command.agent_progress.as_mut().unwrap().phase = factory_core::AgentPhase::Succeeded;
    let direct = Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false, id: CommandId::new(),
        project_id: s.projects[0].id, state: DirectState::Open, reference: None,
        stream_id: Some(command.stream_id), root_command_id: Some(command.id),
        current_command_id: Some(command.id), created_unix_ms: 1, selection: None,
        preparation_failed: false, release_agent: false };
    s.directs.push(direct.clone());
    let check_menu = |s: &factory_protocol::Snapshot, pending: bool| {
        assert_eq!(crate::directs::navigation_indicator(s, direct.project_id, true, None).is_some(), pending);
        let mut indexed = s.clone();
        indexed.server_capabilities.push(factory_protocol::desktop_reads::CAPABILITY.into());
        let counts = factory_protocol::desktop_reads::NavigationCounts {
            project_id: direct.project_id,
            directs_attention: Some(if pending { factory_protocol::desktop_reads::DirectsAttention::NeedsInput }
                else { factory_protocol::desktop_reads::DirectsAttention::Idle }),
            ..Default::default()
        };
        let menu = crate::directs::navigation_indicator(&indexed, direct.project_id, true, Some(&counts));
        assert_eq!(menu.is_some(), pending);
        if pending {
            assert!(matches!(menu, Some(crate::design::RowIndicator::Status(
                egui_phosphor::regular::CHAT_CIRCLE_TEXT, crate::app::PURPLE, _))));
        }
    };

    // The list uses the same decision even before any tab/archive exists.
    for pending in [false, true, false, true] {
        Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0].decision_pending = pending;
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
    for session in [TabSessionStatus::Idle, TabSessionStatus::Done, TabSessionStatus::Working] {
        receive(&mut app, request, vec![(key, TabStatus { runner_id: None, intent_state_changed_unix_ms: 0, direct: None, intent_status: None,
            awaiting_title: false, session })]);
        for pending in [true, false, true] {
            Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0].decision_pending = pending;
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
    use factory_protocol::directs::{Direct, DirectState};
    use std::sync::Arc;
    let mut app = crate::tests::fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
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
        root_command_id: root, previous_command_id: root,
    });
    let direct = Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false, id: CommandId::new(),
        project_id: s.projects[0].id, state: DirectState::Open, stream_id: Some(command.stream_id),
        created_unix_ms: 1, root_command_id: Some(root), current_command_id: Some(root),
        reference: None, selection: None, preparation_failed: false, release_agent: false };
    s.directs.push(direct.clone());
    app.open_direct(&direct);
    let request = ready_read(&mut app);
    let key = target(&app, &app.tabs[0], server(&app));
    let check = |app: &mut App, label, color, working| {
        let status = app.direct_current_activity(app.snapshot.as_ref().unwrap(),
            &app.snapshot.as_ref().unwrap().directs[0], Some(0));
        assert_eq!((status.label.as_deref(), status.color, status.working), (Some(label), color, working));
        let ctx = app.backend.context().clone();
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx));
        assert_eq!(ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-opencode-working"))).unwrap().1, working);
    };
    check(&mut app, crate::tr!("Fertig"), GREEN, false);
    app.queued_session_prompts.insert((direct.id, 1), (None, Some(next.id),
        crate::conversation::SubmittedPrompt::new("Hallo erneut", std::iter::empty())));
    for session in [TabSessionStatus::Idle, TabSessionStatus::Done] {
        receive(&mut app, request, vec![(key, TabStatus { runner_id: None, intent_state_changed_unix_ms: 0, direct: None, intent_status: None, awaiting_title: false, session })]);
        check(&mut app, crate::tr!("Antwort wird vorbereitet …"), BLUE, true);
    }
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.directs[0].current_command_id = Some(next.id);
    s.commands.push(next.clone());
    check(&mut app, crate::tr!("Antwort entsteht …"), BLUE, true);
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let command = s.commands.iter_mut().find(|c| c.id == next.id).unwrap();
    command.state = CommandState::Succeeded;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    receive(&mut app, request, vec![(key, TabStatus { runner_id: None, intent_state_changed_unix_ms: 0, direct: None, intent_status: None,
        awaiting_title: false, session: TabSessionStatus::Working })]);
    check(&mut app, crate::tr!("Fertig"), GREEN, false);
}

#[test]
fn confirmed_chat_retry_retires_only_the_matching_failed_placeholder() {
    use factory_core::{CommandState, SessionContinuation};
    use factory_protocol::directs::{Direct, DirectState};
    use crate::conversation::SubmittedPrompt;
    let mut app = crate::tests::fixture();
    let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    let failed = &mut s.commands[0];
    failed.state = CommandState::Failed;
    failed.agent_spec.as_mut().unwrap().role = factory_protocol::directs::ROLE.into();
    let root = failed.id;
    let mut retry = failed.clone();
    retry.id = CommandId::new();
    retry.state = CommandState::Pending;
    retry.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: root, previous_command_id: root,
    });
    let direct = Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None,
        queue_wait: None, decision_pending: false, id: CommandId::new(), project_id: s.projects[0].id,
        state: DirectState::Open, stream_id: Some(retry.stream_id), created_unix_ms: 1,
        root_command_id: Some(root), current_command_id: Some(retry.id), reference: None,
        selection: None, preparation_failed: false, release_agent: false };
    s.directs.push(direct.clone());
    s.commands.push(retry.clone());
    app.open_direct(&direct);
    for (n, id, text) in [(1,root,"alt"),(2,root,"nochmal"),(3,retry.id,"nochmal")] {
        app.queued_session_prompts.insert((direct.id,n),(None,Some(id),SubmittedPrompt::new(text,std::iter::empty())));
    }
    assert_eq!(app.submitted_session_prompts(0)[&2].1, crate::app::RED);
    app.tabs[0].archives.entry(root).or_default().push(std::sync::Arc::new(factory_core::ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: serde_json::json!({"id":factory_core::agent_message_id(retry.id),"type":"user","text":"nochmal"}),
    }));
    assert_eq!(app.submitted_session_prompts(0).into_keys().collect::<Vec<_>>(), [1]);
    assert_eq!(app.queued_session_prompts.len(), 1);
}

#[test]
fn direct_tab_list_composer_and_prompt_follow_the_same_turn() {
    use factory_core::{AgentPhase, CommandState};
    use factory_protocol::directs::{Direct, DirectState};
    use serde_json::json;
    use std::sync::Arc;

    let mut app = crate::tests::fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    let command = &mut s.commands[0];
    command.state = CommandState::Accepted;
    command.agent_spec.as_mut().unwrap().role = factory_protocol::directs::ROLE.into();
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let root = command.id;
    let direct = Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false, id: CommandId::new(), project_id: s.projects[0].id,
        state: DirectState::Open, stream_id: Some(command.stream_id), created_unix_ms: 1,
        root_command_id: Some(root), current_command_id: Some(root), reference: None,
        selection: None, preparation_failed: false, release_agent: false };
    s.directs.push(direct.clone());
    app.open_direct(&direct);
    // Exercise the snapshot/archive fallback without an indexed status
    // response. Indexed servers own their current-turn status; a cached
    // Working response must not be used to simulate changing snapshots.

    let ctx = app.backend.context().clone();
    let runner_wait = format!("{}: Windows", crate::tr!("Wartet auf Runner-Rückmeldung"));
    let check = |app: &mut App, label: &str, working| {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = vec![];
        for shape in &output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|line| line.starts_with(label)), "{label:?}: {text:?}");
        if label == runner_wait {
            assert!(text.iter().filter(|line| line.starts_with(label)).all(|line| line.matches("Windows").count() == 1));
        }
        let dots = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-opencode-working"))).unwrap();
        assert_eq!(dots.1, working);
        assert_eq!(icon(app, 0).2, working);
        assert_eq!(icon(app, 0).3.as_deref(), Some(label));
        assert_eq!(icon(app, 0).1, if working { BLUE } else if label == runner_wait { AMBER }
            else if label == crate::tr!("Fertig") { GREEN } else { PURPLE });
    };
    app.queued_session_prompts.insert((direct.id, 1), (None, Some(root),
        crate::conversation::SubmittedPrompt::new("Hallo", std::iter::empty())));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Pending;
    let sending = crate::directs::status(app.snapshot.as_ref().unwrap(), &direct, true, true, false);
    assert_eq!((sending.label.as_deref(), sending.color, sending.working), (Some(crate::tr!("Wird gesendet …")), BLUE, true));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0].root_command_id = None;
    check(&mut app, crate::tr!("Antwort wird vorbereitet …"), true);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0].root_command_id = Some(root);
    check(&mut app, crate::tr!("Antwort wird vorbereitet …"), true);
    assert_eq!(app.submitted_session_prompts(0)[&1].1, crate::conversation::PENDING_PROMPT_MARKER);
    {
        let command = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0];
        let previous = command.agent_progress.clone();
        command.agent_progress = Some(factory_protocol::directs::startup_progress(command,
            "runner_wait", "Wartet auf die Freigabe des Git-/Worktree-Zugriffs"));
        let status = crate::directs::status(app.snapshot.as_ref().unwrap(), &direct, true, false, false);
        assert_eq!(status.label.as_deref(), Some("Wartet auf die Freigabe des Git-/Worktree-Zugriffs"));
        assert!(!status.working);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].agent_progress = previous;
    }
    let command = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0];
    command.state = CommandState::Accepted;
    let running = command.agent_progress.take();
    check(&mut app, crate::tr!("Antwort wird vorbereitet …"), true);
    {
        let mut missing = app.snapshot.as_ref().unwrap().as_ref().clone();
        missing.commands.clear();
        assert_eq!(crate::directs::status(&missing, &direct, true, false, false).label.as_deref(),
            Some(crate::tr!("Antwort wird vorbereitet …")));
    }
    for (summary, label) in [
        ("direct-start:worktree:", crate::tr!("Lege Worktree an")),
        ("OpenCode lädt den Skill-Katalog", "OpenCode lädt den Skill-Katalog"),
        ("direct-start:new_step:Details", "direct-start:new_step:Details"),
        ("", crate::tr!("Antwort wird vorbereitet …")),
    ] {
        let command = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0];
        let mut progress = running.clone().unwrap();
        progress.phase = AgentPhase::Starting;
        progress.summary = summary.into();
        command.agent_progress = Some(progress);
        check(&mut app, label, true);
    }
    let command = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0];
    command.agent_progress = Some(factory_protocol::directs::startup_progress(command, "mcp_wait", "GitHub"));
    check(&mut app, &crate::tr!("Warte auf MCP: {}", "GitHub"), true);
    let request = ready_read(&mut app);
    let active = target(&app, &app.tabs[0], server(&app));
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let runner = snapshot.commands[0].runner_id;
    snapshot.runners.iter_mut().find(|r| r.id == runner).unwrap().name = "Windows".into();
    snapshot.runner_names.insert(runner, "Windows".into());
    receive(&mut app, request, vec![(active, TabStatus {
        runner_id: None, intent_state_changed_unix_ms: 0,
        direct: Some(factory_protocol::desktop_reads::DirectTabActivity {command_id:Some(root),
            state:factory_protocol::interactive::InteractiveState::Preparing}),
        intent_status: None, awaiting_title: false, session: TabSessionStatus::WaitingRunner,
    })]);
    check(&mut app, &runner_wait, false);
    receive(&mut app, request, vec![(active, TabStatus {
        runner_id: None, intent_state_changed_unix_ms: 0,
        direct: Some(factory_protocol::desktop_reads::DirectTabActivity {command_id:Some(root),
            state:factory_protocol::interactive::InteractiveState::Working}),
        intent_status: None, awaiting_title: false, session: TabSessionStatus::Working,
    })]);
    check(&mut app, crate::tr!("Antwort entsteht …"), true);
    assert_eq!(app.submitted_session_prompts(0)[&1].1, BLUE);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].agent_progress = running;
    check(&mut app, crate::tr!("Antwort entsteht …"), true);
    assert_eq!(app.submitted_session_prompts(0)[&1].1, BLUE);
    let mut queued = crate::conversation::SubmittedPrompt::new("Nächster Prompt", std::iter::empty());
    queued.native_message_id = Some("msg_factory_queue_test".into());
    app.queued_session_prompts.insert((root, 2), (None, Some(root), queued));
    check(&mut app, crate::tr!("Antwort entsteht …"), true);
    assert_eq!(app.submitted_session_prompts(0)[&2].1, crate::conversation::PENDING_PROMPT_MARKER);
    app.tabs[0].message_positions.insert("msg_factory_queue_test".into(), 1);
    check(&mut app, crate::tr!("Antwort entsteht …"), true);
    app.queued_session_prompts.remove(&(root, 2));
    app.tab_activity.statuses.clear();
    let list = crate::directs::status(app.snapshot.as_ref().unwrap(), &direct, true, false, false);
    assert_eq!((list.label.as_deref(), list.color, list.working), (Some(crate::tr!("Antwort entsteht …")), BLUE, true));
    let message = |sequence, message| Arc::new(factory_core::ArchivedMessage {
        sequence, message, captured_unix_ms: sequence, sample_revision: 1,
    });
    app.tabs[0].archives.insert(root, vec![message(1, json!({"type":"idle","outcome":"succeeded"}))]);
    // Loading terminal transcript content is not a live status update.
    check(&mut app, crate::tr!("Antwort entsteht …"), true);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state=CommandState::Succeeded;
    check(&mut app, crate::tr!("Fertig"), false);
    receive(&mut app, request, vec![(active, TabStatus {
        runner_id: None, intent_state_changed_unix_ms: 0,
        direct: None, intent_status: None, awaiting_title: false, session: TabSessionStatus::WaitingRunner,
    })]);
    check(&mut app, crate::tr!("Fertig"), false);
    app.tab_activity.statuses.clear();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Unknown;
    check(&mut app, crate::tr!("Fertig"), false);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state=CommandState::Accepted;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::WaitingInput;
    check(&mut app, crate::tr!("Deine Antwort erforderlich"), false);
    let mut answered = crate::tests::fixture().snapshot.as_ref().unwrap().questions[0].clone();
    answered.command_id = root;
    answered.state = factory_core::QuestionState::Answered;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions.push(answered);
    check(&mut app, crate::tr!("Deine Antwort erforderlich"), false);
    assert!(crate::directs::navigation_indicator(app.snapshot.as_ref().unwrap(),
        direct.project_id, true, None).is_some());
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    app.tabs[0].archives.get_mut(&root).unwrap().push(message(2, json!({"type":"user","id":factory_core::agent_message_id(root),"text":"Nächster Prompt"})));
    check(&mut app, crate::tr!("Antwort entsteht …"), true);
    assert!(app.submitted_session_prompts(0).is_empty());
    app.tabs[0].archives.clear();
    let command = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0];
    command.state = CommandState::Succeeded;
    command.agent_spec.as_mut().unwrap().manual_turn = true;
    app.queued_session_prompts.insert((direct.id, 2), (None, Some(root),
        crate::conversation::SubmittedPrompt::new("Hallo", std::iter::empty())));
    assert_eq!(app.submitted_session_prompts(0)[&2].1, BLUE);
    check(&mut app, crate::tr!("Fertig"), false);
    let list = crate::directs::status(app.snapshot.as_ref().unwrap(), &direct, true, false, false);
    assert_eq!((list.label.as_deref(), list.color, list.working), (Some(crate::tr!("Fertig")), GREEN, false));
    assert!(crate::directs::navigation_indicator(app.snapshot.as_ref().unwrap(),
        direct.project_id, true, None).is_none());
}
