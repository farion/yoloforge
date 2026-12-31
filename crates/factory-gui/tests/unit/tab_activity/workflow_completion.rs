use super::*;
use factory_core::TicketState;

#[test]
fn completed_agent_turn_cannot_complete_an_active_intent_tab() {
    let mut app = crate::tests::fixture();
    let intent = app.snapshot.as_ref().unwrap().tickets[0].id;
    app.view_intent(intent);
    let request = super::tests::ready_read(&mut app);
    let key = app.tab_activity.tabs[0];
    for state in TicketState::ALL
        .iter()
        .copied()
        .filter(|state| state.pill_status() == "working")
    {
        for session in [
            TabSessionStatus::Done,
            TabSessionStatus::Idle,
            TabSessionStatus::Working,
        ] {
            receive(
                &mut app,
                request,
                vec![(
                    key,
                    TabStatus {
                        intent_status: Some(state),
                        runner_id: None,
                        intent_state_changed_unix_ms: 0,
                        awaiting_title: false,
                        session,
                        direct: None,
                    },
                )],
            );
            let status = app.top_tab_status(0);
            assert_eq!(
                (status.color, status.working),
                (BLUE, true),
                "{state:?}: {session:?}"
            );
            assert_eq!(status.glyph, crate::design::status_icon(BLUE));
            assert_eq!(
                status.label.as_deref(),
                Some(crate::model::intent_status_label(state))
            );
        }
    }
    for (state, color, working) in [
        (TicketState::IntegrationQueued, BLUE, false),
        (TicketState::WaitingAcceptance, PURPLE, false),
        (TicketState::Accepted, GREEN, false),
        (TicketState::Done, GREEN, false),
    ] {
        receive(
            &mut app,
            request,
            vec![(
                key,
                TabStatus {
                    intent_status: Some(state),
                    runner_id: None,
                    intent_state_changed_unix_ms: crate::overview::now_ms(),
                    awaiting_title: false,
                    session: TabSessionStatus::Done,
                    direct: None,
                },
            )],
        );
        let status = app.top_tab_status(0);
        assert_eq!(
            (status.color, status.working),
            (color, working),
            "{state:?}"
        );
    }
}

#[test]
fn active_workflow_keeps_real_session_interruptions_visible() {
    let mut app = crate::tests::fixture();
    let intent = app.snapshot.as_ref().unwrap().tickets[0].id;
    app.view_intent(intent);
    let request = super::tests::ready_read(&mut app);
    let key = app.tab_activity.tabs[0];
    for session in [
        TabSessionStatus::NeedsAnswer,
        TabSessionStatus::Failed,
        TabSessionStatus::WaitingRunner,
        TabSessionStatus::Paused,
    ] {
        receive(
            &mut app,
            request,
            vec![(
                key,
                TabStatus {
                    intent_status: Some(TicketState::InProgress),
                    runner_id: None,
                    intent_state_changed_unix_ms: 0,
                    awaiting_title: false,
                    session,
                    direct: None,
                },
            )],
        );
        assert_eq!(super::tests::icon(&app, 0), {
            let status = session_status(session, app.online);
            (
                status.glyph,
                status.color,
                status.working,
                status.label.map(|label| label.into_owned()),
            )
        });
    }
}

#[test]
fn fallback_header_keeps_workflow_active_after_implementation_finishes() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase =
        factory_core::AgentPhase::Succeeded;
    let intent = snapshot.tickets[0].id;
    app.view_intent(intent);
    for state in [
        TicketState::InProgress,
        TicketState::Validating,
        TicketState::IntegrationAgentMerge,
        TicketState::IntegrationRetry,
        TicketState::TargetMainPending,
    ] {
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = state;
        let status = app.top_tab_status(0);
        assert_eq!((status.color, status.working), (BLUE, true), "{state:?}");
        assert_eq!(
            status.label.as_deref(),
            Some(crate::model::intent_status_label(state))
        );
    }
    app.online = false;
    let status = app.top_tab_status(0);
    assert!(!status.working);
    assert_ne!(
        status.color, GREEN,
        "A disconnected Factory cannot imply workflow completion"
    );
}
