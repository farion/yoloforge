use super::*;

#[test]
fn stateless_history_event_lookup_cannot_scan_unrelated_events() {
    let sql = HISTORY_EVENT_LOOKUP.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(sql.starts_with("FROM relevant_sequences relevant CROSS JOIN LATERAL ("));
    assert!(sql.ends_with("FROM events WHERE sequence=relevant.event_sequence OFFSET 0 ) e"),
        "Each lookup must retain its selected-sequence predicate and planner pull-up fence");
    assert!(!sql.contains("SELECT *"), "History reads only its typed event columns");
    for column in ["sequence", "kind", "created_unix_ms", "aggregate_id", "command_id",
        "retry_of_command_id", "entity_state", "command_kind", "agent_role", "agent_phase",
        "direct_merge", "action", "outcome", "reason", "bool_flag"] {
        assert!(sql.split([' ', ',']).any(|token| token == column), "{column}");
    }
}

fn history_row() -> HistoryRow {
    HistoryRow {
        sequence: 1,
        kind: "command.updated".into(),
        created_unix_ms: 1,
        command_id: None,
        retry_of_command_id: None,
        entity_state: Some("failed".into()),
        command_kind: Some("run_agent".into()),
        agent_role: Some(MERGER_ROLE.into()),
        agent_phase: None,
        direct_merge: Some(true),
        action: None,
        outcome: None,
        reason: None,
        bool_flag: None,
        manual_turn: None,
        without_user_input: None,
        log: None,
        title_runner: None,
        title_routing_reason: None,
    }
}

#[test]
fn stateless_acceptance_history_requires_user_action_until_accepted() {
    let mut row = history_row();
    row.kind = "ticket.updated".into();
    for state in ["target_main_confirmed", "waiting_acceptance"] {
        row.entity_state = Some(state.into());
        assert_eq!(summarize(&row), Some(("Warten auf Abnahme".into(), TaskHistoryLevel::UserAction)));
    }
    row.entity_state = Some("accepted".into());
    assert_eq!(summarize(&row), Some(("Aufgabe abgeschlossen".into(), TaskHistoryLevel::Success)));
}

#[test]
fn stateless_orchestrator_history_reports_each_enqueue_once() {
    for role in ["orchestrator", "orchestrator-question"] {
        let mut row = history_row();
        row.agent_role = Some(role.into());
        row.entity_state = Some("pending".into());
        row.kind = "command.created".into();
        assert_eq!(summarize(&row), Some(("Orchestrator eingereiht".into(), TaskHistoryLevel::Info)));

        row.kind = "command.updated".into();
        assert!(summarize(&row).is_none());

        row.entity_state = Some("succeeded".into());
        assert_eq!(summarize(&row), Some(("Orchestrator-Lauf abgeschlossen".into(), TaskHistoryLevel::Success)));
        row.entity_state = Some("failed".into());
        assert_eq!(summarize(&row), Some(("Orchestrator-Lauf fehlgeschlagen".into(), TaskHistoryLevel::Error)));
    }
}

#[test]
fn stateless_history_reports_each_command_enqueue_only_on_creation() {
    let mut row = history_row();
    row.entity_state = Some("pending".into());
    row.manual_turn = Some(false);
    row.without_user_input = Some(true);
    for (kind, role) in [
        ("run_agent", None),
        ("run_agent", Some("orchestrator")),
        ("run_agent", Some("orchestrator-question")),
        ("run_agent", Some("reviewer")),
        ("run_agent", Some(MERGER_ROLE)),
        ("run_agent", Some(APPROVED_PUBLICATION_ROLE)),
        ("prepare_workspace", None),
        ("checkpoint", None),
        ("review_checkpoint", None),
        ("integrate_review", None),
        ("target_git", None),
    ] {
        row.command_kind = Some(kind.into());
        row.agent_role = role.map(str::to_owned);
        row.kind = "command.created".into();
        assert!(summarize(&row).is_some(), "{kind} {role:?}");
        let order = factory_order(&row);
        assert!(order.is_some(), "{kind} {role:?}");
        // A pending update can be interleaved with other events or be on a
        // different history page. It must not depend on adjacent deduplication.
        row.kind = "command.updated".into();
        for reason in [None, Some("Runner ausgewählt"), Some("Metadaten aktualisiert")] {
            row.reason = reason.map(str::to_owned);
            assert_eq!(summarize(&row), None, "{kind} {role:?}");
            assert_eq!(factory_order(&row), None);
        }
        row.reason = None;
    }
}

#[test]
fn stateless_history_omits_generic_ticket_updates_but_keeps_lifecycle_events() {
    let mut row = history_row();
    row.kind = "ticket.updated".into();
    for state in ["draft", "open", "queued", "running", "waiting", "unknown"] {
        row.entity_state = Some(state.into());
        assert_eq!(summarize(&row), None, "{state}");
    }
    for (state, message, level) in [
        ("done", "Aufgabe abgeschlossen", TaskHistoryLevel::Success),
        ("accepted", "Aufgabe abgeschlossen", TaskHistoryLevel::Success),
        ("waiting_acceptance", "Warten auf Abnahme", TaskHistoryLevel::UserAction),
        ("review", "Ergebnis liegt vor", TaskHistoryLevel::Success),
        ("validating", "Intent wartet auf Textprüfung durch den Reviewer", TaskHistoryLevel::Info),
        ("blocked", "Aufgabe blockiert", TaskHistoryLevel::Error),
        ("cancelled", "Aufgabe abgebrochen", TaskHistoryLevel::Warning),
    ] {
        row.entity_state = Some(state.into());
        assert_eq!(summarize(&row), Some((message.into(), level)), "{state}");
    }
    row.reason = Some("Neuer Titel".into());
    assert_eq!(summarize(&row).unwrap().0, "Titel erzeugt: Neuer Titel");
}

#[test]
fn stateless_history_preserves_actual_execution_and_question_transitions() {
    let mut row = history_row();
    row.agent_role = None;
    for (state, phase, message) in [
        ("accepted", Some("running"), "Bearbeitung läuft"),
        ("succeeded", None, "Bearbeitung abgeschlossen"),
        ("failed", None, "Bearbeitung fehlgeschlagen"),
    ] {
        row.entity_state = Some(state.into());
        row.agent_phase = phase.map(str::to_owned);
        assert_eq!(summarize(&row).unwrap().0, message);
    }
    row.kind = "question.created".into();
    assert_eq!(summarize(&row), None, "The native question must not receive a redundant creation notice");
    row.kind = "question.updated".into();
    row.entity_state = Some("answer_queued".into());
    assert_eq!(summarize(&row), None, "The question already displays its saved answer");
    row.entity_state = Some("answered".into());
    assert_eq!(summarize(&row), None, "The question already displays its completed answer");
}

#[test]
fn stateless_integrator_command_keeps_failure_detail_and_output_out_of_the_heading() {
    let mut row = history_row();
    row.reason = Some("Git exited with code 1".into());
    row.log = Some("First line\nLast line".into());
    assert_eq!(integration_event_log(&mut row).as_deref(), Some("Git exited with code 1\n\nFirst line\nLast line"));
    assert_eq!(summarize(&row).unwrap(), ("Git Merge fehlgeschlagen".into(), TaskHistoryLevel::Error));
}

#[test]
fn stateless_workspace_failure_history_keeps_the_storage_cause() {
    let mut row = history_row();
    row.command_kind = Some("prepare_workspace".into());
    row.agent_role = None;
    row.reason = Some("Cannot create the linked Git worktree: No space left on device".into());
    let (message, level) = summarize(&row).unwrap();
    assert!(message.contains("No space left on device"));
    assert_eq!(level, TaskHistoryLevel::Error);
}

#[test]
fn recovery_failure_history_preserves_concrete_error() {
    let mut row = history_row();
    row.kind = "publication.recovery_failed".into();
    row.reason = Some("Git add timed out after 5s in /workspace; automatic retry follows".into());
    let (message, level) = summarize(&row).unwrap();
    assert_eq!(message, row.reason.unwrap());
    assert_eq!(level, TaskHistoryLevel::Error);
}

#[test]
fn stateless_git_merge_history_distinguishes_git_and_agent() {
    let mut row = history_row();
    assert_eq!(summarize(&row).unwrap().0, "Git Merge fehlgeschlagen");
    row.direct_merge = Some(false);
    assert_eq!(summarize(&row).unwrap().0, "Integrator-Lauf fehlgeschlagen");
}

#[test]
fn stateless_runner_assignment_history_shows_name_when_available() {
    let mut row = history_row();
    row.kind = "scheduler.assigned".into();
    row.reason = Some("Büro-Runner".into());
    assert_eq!(summarize(&row).unwrap(), (
        "Runner ausgewählt (Büro-Runner); Arbeitsbereich beauftragt".into(),
        TaskHistoryLevel::Success,
    ));

    row.reason = None;
    assert_eq!(summarize(&row).unwrap(), (
        "Runner ausgewählt und Arbeitsbereich beauftragt".into(),
        TaskHistoryLevel::Success,
    ));
}

#[test]
fn stateless_title_history_details_show_the_runner_and_only_a_recorded_reason() {
    let mut row = history_row();
    assert_eq!(title_event_log(&row), None);
    row.kind = "ticket.updated".into();
    assert_eq!(title_event_log(&row), None);
    row.reason = Some("Build reparieren".into());
    assert_eq!(title_event_log(&row).as_deref(), Some("Titel: Build reparieren"));
    row.title_runner = Some("Büro-Runner".into());
    row.title_routing_reason = Some("  ".into());
    assert_eq!(title_event_log(&row).as_deref(), Some("Titel: Build reparieren\nRunner: Büro-Runner"));
    row.title_routing_reason = Some("Keine passende Session".into());
    assert_eq!(title_event_log(&row).as_deref(), Some("Titel: Build reparieren\nRunner: Büro-Runner\nRouting-Grund: Keine passende Session"));
}

#[test]
fn stateless_orchestrator_history_omits_runner_acceptance_but_keeps_concrete_outcomes() {
    let mut row = history_row();
    for role in ["orchestrator", "orchestrator-question"] {
        row.agent_role = Some(role.into());
        row.entity_state = Some("accepted".into());
        for kind in ["command.created", "command.updated"] {
            row.kind = kind.into();
            for phase in [None, Some("running"), Some("succeeded")] {
                row.agent_phase = phase.map(str::to_owned);
                assert_eq!(summarize(&row), None);
            }
        }
        row.entity_state = Some("failed".into());
        row.reason = Some("Runner nicht erreichbar".into());
        assert_eq!(summarize(&row), Some((
            "Orchestrator-Lauf fehlgeschlagen: Runner nicht erreichbar".into(),
            TaskHistoryLevel::Error,
        )));
    }
    row.kind = "task.routing".into();
    row.reason = Some("Orchestrator: neue Session. Keine passende Session vorhanden.".into());
    assert_eq!(summarize(&row).unwrap().0, row.reason.unwrap());
}

#[test]
fn stateless_routing_history_omits_boilerplate_but_preserves_concrete_blockers() {
    let mut row = history_row();
    row.kind = "task.routing".into();
    for &note in super::super::routing::ROUTINE_NOTES {
        row.reason = Some(note.into());
        assert!(summarize(&row).is_none(), "{note}");
    }
    for note in [
        "Kein gemeinsamer Projektstand: Git-Konflikt in der Projektsynchronisierung auflösen.",
        "Projektquelle für den gewählten Runner fehlt. Runner in den Projekteinstellungen anbinden oder eine andere Zuordnung wählen.",
    ] {
        row.reason = Some(note.into());
        assert_eq!(summarize(&row).unwrap().0, note);
    }
    // The same text in a real command failure must not be discarded.
    row.kind = "command.updated".into();
    let note = super::super::routing::OLD_SYNC_WAIT_NOTE;
    row.reason = Some(note.into());
    assert!(summarize(&row).unwrap().0.contains(note));
}

#[test]
fn stateless_role_log_summarizes_title_handoff_and_errors() {
    let mut row = history_row();
    row.kind = "ticket.updated".into();
    row.reason = Some("Build reparieren".into());
    assert_eq!(summarize(&row).unwrap().0, "Titel erzeugt: Build reparieren");
    row.kind = "scheduler.started".into();
    assert_eq!(summarize(&row).unwrap().1, TaskHistoryLevel::Success);
    row.kind = "command.updated".into();
    row.direct_merge = Some(false);
    row.reason = Some("Git-Checkout nicht erreichbar".into());
    assert_eq!(summarize(&row).unwrap().0, "Integrator-Lauf fehlgeschlagen: Git-Checkout nicht erreichbar");
}

#[test]
fn stateless_factory_order_marks_only_dispatch_and_distinguishes_manual_prompts() {
    let mut row = history_row();
    row.entity_state = Some("pending".into());
    assert_eq!(factory_order(&row), None);
    row.kind = "command.created".into();
    row.manual_turn = Some(false);
    row.without_user_input = Some(true);
    assert_eq!(factory_order(&row), Some(FactoryOrderKind::Deterministic));
    row.direct_merge = Some(false);
    assert_eq!(factory_order(&row), Some(FactoryOrderKind::Prompt));
    row.without_user_input = Some(false);
    assert_eq!(factory_order(&row), None, "user prompt to the Merger");
    row.agent_role = None;
    assert_eq!(factory_order(&row), None, "intent with appended Factory instructions");
    row.without_user_input = None;
    assert_eq!(factory_order(&row), None, "legacy user intent without explicit origin");
    row.without_user_input = Some(true);
    assert_eq!(factory_order(&row), Some(FactoryOrderKind::Prompt), "automatic Implementer follow-up");
    row.manual_turn = Some(true);
    assert_eq!(factory_order(&row), None);
    row.command_kind = Some("target_git".into());
    assert_eq!(factory_order(&row), Some(FactoryOrderKind::Deterministic));
    assert!(summarize(&row).is_some());
}
