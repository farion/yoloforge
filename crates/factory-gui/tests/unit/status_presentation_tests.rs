use crate::{app::*, design, views};
use factory_core::TicketState;

#[test]
fn fresh_waits_are_blue_clocks_not_running_agents_in_tabs_and_details() {
    let app = crate::tests::fixture();
    let mut ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    for &state in TicketState::ALL
        .iter()
        .filter(|state| state.pill_status() == "technical")
    {
        ticket.status = state;
        ticket.state_changed_unix_ms = now;
        for label in [state.label_de(), state.label_en()] {
            assert_eq!(views::intent_wait_color(state, now), BLUE, "{state:?}");
            assert_eq!(
                design::labeled_status_icon(label, BLUE),
                egui_phosphor::regular::CLOCK
            );
        }
        if state == TicketState::IntegrationQueued {
            let Some(design::RunTabStatus::Glyph(icon, color, _)) =
                app.integration_tab_status(&ticket)
            else {
                panic!("Blue waiting must not animate");
            };
            assert_eq!((icon, color), (egui_phosphor::regular::CLOCK, BLUE));
        }
        let expected = if state.wait_yellow_after_ms().is_some() {
            AMBER
        } else {
            BLUE
        };
        assert_eq!(views::intent_wait_color(state, 1), expected);
    }
}

#[test]
fn concrete_status_tooltips_do_not_reuse_stale_errors_after_completion() {
    let app = crate::tests::fixture();
    let snapshot = app.snapshot.as_ref().unwrap();
    let mut ticket = snapshot.tickets[0].clone();
    for state in [
        TicketState::McpProblem,
        TicketState::ModelProblem,
        TicketState::RunnerIncompatible,
        TicketState::StorageFull,
        TicketState::PermissionDenied,
        TicketState::InternalFailure,
        TicketState::ValidationGitFailure,
        TicketState::ValidationReviewFailed,
        TicketState::IntegrationBug,
    ] {
        ticket.status = state;
        ticket.execution_command = None;
        ticket.routing_note = "Der Zugriff auf /work wurde verweigert.".into();
        assert_eq!(
            crate::model::intent_status_description(snapshot, &ticket),
            ticket.routing_note
        );
        assert_eq!(views::intent_pill_color(state), RED);
        ticket.routing_note.clear();
        assert!(!crate::model::intent_status_description(snapshot, &ticket).is_empty());
    }
    ticket.status = TicketState::WaitingAcceptance;
    ticket.routing_note = "Alter Fehler".into();
    assert_eq!(
        crate::model::intent_status_description(snapshot, &ticket),
        TicketState::WaitingAcceptance.explanation(crate::i18n::is_german())
    );
}

#[test]
fn integrator_uses_intent_state_instead_of_stale_progress() {
    use design::RunTabStatus;
    let mut app = crate::tests::fixture();
    let mut ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
    for (status, working) in [("proposed", true), ("integrated", false)] {
        app.intent_integrations.insert(
            ticket.id,
            std::sync::Arc::new(
                serde_json::from_value(
                    serde_json::json!({"progress":{"integration":1,"status":status,
                "target_confirmed":false,"working":working},"steps":[]}),
                )
                .unwrap(),
            ),
        );
        for state in [
            TicketState::IntegrationQueued,
            TicketState::IntegrationBug,
            TicketState::TargetMainConfirmed,
            TicketState::WaitingAcceptance,
            TicketState::Accepted,
            TicketState::MergerExhausted,
        ] {
            ticket.status = state;
            let RunTabStatus::Glyph(icon, color, label) =
                app.integration_tab_status(&ticket).unwrap()
            else {
                panic!("{} must not appear running", state.code());
            };
            assert_eq!(color, views::intent_pill_color(state));
            assert_eq!(icon, design::labeled_status_icon(label, color));
            assert_eq!(label, crate::model::intent_status_label(state));
        }
        ticket.status = TicketState::TargetMainPending;
        assert!(matches!(
            app.integration_tab_status(&ticket),
            Some(RunTabStatus::Working(BLUE))
        ));
    }
}

#[test]
fn all_intent_pills_use_the_shared_six_status_palette_in_both_languages() {
    let mut used = std::collections::BTreeSet::new();
    for &state in TicketState::ALL {
        let expected = match state.pill_status() {
            "ready" => GREEN,
            "working" => BLUE,
            "technical" if state.wait_yellow_after_ms().is_none() => BLUE,
            "technical" => AMBER,
            "user" => PURPLE,
            "error" => RED,
            "inactive" => MUTED,
            value => panic!("Invalid status {value}"),
        };
        used.insert(state.pill_status());
        assert_eq!(
            views::intent_pill_color(state),
            expected,
            "{}",
            state.code()
        );
        for label in [state.label_de(), state.label_en()] {
            assert_eq!(views::pill_status_color(label), expected, "{label}");
        }
    }
    assert_eq!(used.len(), 6);
    for (state, color) in [
        (TicketState::Ready, GREEN),
        (TicketState::Accepted, GREEN),
        (TicketState::InProgress, BLUE),
        (TicketState::WaitingRunner, AMBER),
        (TicketState::WaitingAcceptance, PURPLE),
        (TicketState::MergerExhausted, PURPLE),
        (TicketState::ExecutionModelMissing, RED),
        (TicketState::Cancelled, MUTED),
    ] {
        assert_eq!(views::intent_pill_color(state), color);
    }
}

#[test]
fn every_pill_status_has_one_distinct_phosphor_icon() {
    use egui_phosphor::regular as icons;
    for (color, icon) in [
        (GREEN, icons::CHECK_CIRCLE),
        (BLUE, icons::GEAR_SIX),
        (AMBER, icons::CLOCK),
        (PURPLE, icons::QUESTION),
        (RED, icons::WARNING_CIRCLE),
        (MUTED, icons::MINUS),
    ] {
        assert_eq!(design::status_icon(color), icon);
    }
}

#[test]
fn acceptance_uses_a_purple_checkmark_in_both_languages() {
    for (state, icon) in [
        (TicketState::WaitingAcceptance, design::ACCEPTANCE_ICON),
        (TicketState::TargetMainConfirmed, design::ACCEPTANCE_ICON),
        (
            TicketState::ImplementationNeedsReply,
            egui_phosphor::regular::QUESTION,
        ),
    ] {
        for label in [state.label_de(), state.label_en()] {
            assert_eq!(design::labeled_status_icon(label, PURPLE), icon, "{label}");
        }
    }
}

#[test]
fn technical_pills_do_not_recolor_logs_or_native_opencode_statuses() {
    assert_eq!(views::pill_status_color(crate::tr!("In Bearbeitung")), BLUE);
    assert_eq!(views::status_color(crate::tr!("In Bearbeitung")), GREEN);
    assert_eq!(
        views::pill_status_color(crate::tr!("Wartet auf Runner")),
        AMBER
    );
    assert_eq!(views::status_color(crate::tr!("Wartet auf Runner")), AMBER);
    assert_eq!(
        views::status_color(crate::tr!("Antwort erforderlich")),
        PURPLE
    );
    for label in [
        crate::tr!("Wartet auf Eingabe"),
        crate::tr!("Eingabe nötig"),
    ] {
        assert_eq!(views::pill_status_color(label), PURPLE);
        assert_eq!(views::status_color(label), PURPLE);
    }
    assert_eq!(
        design::history_color(factory_protocol::TaskHistoryLevel::Warning, BLUE),
        AMBER
    );
    assert_eq!(AMBER, egui::Color32::from_rgb(244, 190, 84));
    assert_eq!(PURPLE, egui::Color32::from_rgb(180, 143, 235));
    assert_eq!(
        views::pill_status_color(crate::tr!("Runner offline")),
        MUTED
    );
    assert_eq!(views::pill_status_color(crate::tr!("Abgebrochen")), MUTED);
}

#[test]
fn automatic_project_activity_never_uses_an_open_user_action_status() {
    use factory_core::{AgentPhase, CommandState};
    let app = crate::tests::fixture();
    let mut command = app.snapshot.as_ref().unwrap().commands[0].clone();
    let spec = command.agent_spec.as_mut().unwrap();
    spec.role = "orchestrator".into();
    spec.read_only = true;
    for (state, phase, color) in [
        (CommandState::Pending, AgentPhase::Starting, AMBER),
        (CommandState::Accepted, AgentPhase::Running, BLUE),
        (CommandState::Accepted, AgentPhase::Unknown, AMBER),
        (CommandState::Accepted, AgentPhase::WaitingInput, AMBER),
        (CommandState::Succeeded, AgentPhase::Succeeded, GREEN),
        (CommandState::Failed, AgentPhase::Failed, MUTED),
        (CommandState::Failed, AgentPhase::Interrupted, MUTED),
    ] {
        command.state = state;
        command.agent_progress.as_mut().unwrap().phase = phase;
        let (label, actual) = views::project_activity_pill(&command);
        assert_eq!(actual, color);
        assert_ne!(label, crate::tr!("Offen"));
        assert_ne!(actual, PURPLE);
        assert_eq!(
            crate::model::session_archived_for_page(
                app.snapshot.as_ref().unwrap(),
                &command,
                crate::model::Page::Orchestrator,
                0,
                &Default::default()
            ),
            matches!(state, CommandState::Succeeded | CommandState::Failed)
        );
    }
}
