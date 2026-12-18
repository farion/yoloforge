use super::*;
use super::command_storage::AGENT_WITHOUT_USER_INPUT;

impl Store {
    pub fn task_history(&self, id: TicketId, before: Option<u64>) -> Result<TaskHistoryPage> {
        self.history(id, before, "")
    }

    pub fn intent_agent_log(&self, id: TicketId, role: &str, before: Option<u64>) -> Result<TaskHistoryPage> {
        if !matches!(role, "orchestrator" | "integrator") { return Err(StoreError::NotFound); }
        self.history(id, before, role)
    }

    fn history(&self, id: TicketId, before: Option<u64>, role: &str) -> Result<TaskHistoryPage> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let id = id.to_string();
        let exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM tickets WHERE id=$1)", [&id], |r| r.get(0),
        )?;
        if !exists {
            return Err(StoreError::NotFound);
        }
        // Consult the assignment journal, not all commands on a reused session.
        let mut statement = db.prepare(
            &format!("WITH history_start(sequence) AS (
                SELECT COALESCE(MAX(sequence),0) FROM events
                WHERE aggregate_id=$1 AND kind='intent.returned_to_draft'
              ), title_step AS (
                SELECT heading.sequence AS title_sequence, h.intent_title_value,
                       COALESCE(runner.name, c.runner_id) AS title_runner,
                       (SELECT d.decision_reason_value FROM events decision
                        JOIN history_routing_decision_evidence d ON d.event_sequence=decision.sequence
                        WHERE decision.aggregate_id=$1 AND decision.kind='orchestrator.decision'
                          AND decision.command_id=launch.command_id AND decision.sequence>heading.sequence
                        ORDER BY decision.sequence LIMIT 1) AS title_routing_reason
                FROM events heading JOIN history_ticket h ON h.event_sequence=heading.sequence
                JOIN LATERAL (
                    SELECT run.command_id FROM events run
                    WHERE run.aggregate_id=$1 AND run.kind IN ('task.title_run','task.routing_run')
                      AND run.sequence >= (SELECT sequence FROM history_start) AND run.sequence<heading.sequence
                    ORDER BY run.sequence DESC LIMIT 1
                ) launch ON true
                LEFT JOIN commands c ON c.id=launch.command_id
                LEFT JOIN runner_identities runner ON runner.id=c.runner_id
                WHERE $3='orchestrator' AND heading.aggregate_id=$1 AND heading.kind='ticket.updated'
                  AND h.intent_title_present AND heading.sequence >= (SELECT sequence FROM history_start)
                ORDER BY heading.sequence LIMIT 1
              ), assigned_commands(id) AS (
                SELECT r.prepare_id FROM scheduler_runs r WHERE r.ticket_id=$1
                  AND r.rowid=(SELECT MIN(first.rowid) FROM scheduler_runs first WHERE first.prepare_id=r.prepare_id)
                UNION SELECT agent_id FROM scheduler_runs WHERE ticket_id=$1 AND agent_id IS NOT NULL
                  UNION SELECT execution_command FROM tickets WHERE id=$1
                  UNION SELECT command_id FROM events WHERE aggregate_id=$1 AND kind='ticket.updated'
                  UNION SELECT previous_command_id FROM events WHERE aggregate_id=$1 AND kind IN ('task.retried','task.session_recovered','task.merger_recovered','task.workspace_requeued','intent.action','implementation.restart')
                  UNION SELECT previous_root_id FROM events WHERE aggregate_id=$1 AND kind IN ('discussion.restart','discussion.implement')
                  UNION SELECT previous_command_id FROM events WHERE aggregate_id=$1 AND kind IN ('discussion.restart','discussion.implement')
                  UNION SELECT source_id FROM validations WHERE ticket_id=$1
                  UNION SELECT reviewer_id FROM validations WHERE ticket_id=$1
                  UNION SELECT command_id FROM task_routing WHERE ticket_id=$1
                 UNION SELECT command_id FROM events WHERE aggregate_id=$1 AND kind IN ('task.routing_run','task.title_run')
                 UNION SELECT command_id FROM workspace_recoveries WHERE ticket_id=$1
                 UNION SELECT controller_id FROM workspace_recoveries WHERE ticket_id=$1
                UNION SELECT command_id FROM events WHERE aggregate_id=$1 AND kind='intent.draft_reset_requested'
             ), integration_commands(id) AS (
                SELECT i.merger_command FROM project_integrations i
                JOIN tickets t ON t.id=$1 AND t.project_id=i.project_id
                WHERE i.command_id IN (SELECT id FROM assigned_commands) AND i.merger_command IS NOT NULL
              ), related(id) AS (
                SELECT id FROM assigned_commands WHERE id IS NOT NULL
                UNION SELECT id FROM integration_commands WHERE $3='integrator'
                UNION SELECT id FROM questions WHERE command_id IN (SELECT id FROM assigned_commands)
                 UNION SELECT $1
              ), relevant_sequences(event_sequence) AS MATERIALIZED (
                -- Resolve the small set of aggregates before sorting history.
                -- A global descending event scan can otherwise inspect every
                -- unrelated project's events before finding this intent's log.
                SELECT e.sequence FROM related r CROSS JOIN LATERAL (
                    SELECT sequence FROM events WHERE aggregate_id=r.id
                      AND sequence<$2 AND sequence >= (SELECT sequence FROM history_start)
                    OFFSET 0
                ) e
                UNION
                SELECT e.sequence FROM assigned_commands c CROSS JOIN LATERAL (
                    SELECT sequence FROM events WHERE $3='' AND kind='supervisor.evaluation'
                      AND source_command_id=c.id
                      AND sequence<$2 AND sequence >= (SELECT sequence FROM history_start)
                    OFFSET 0
                ) e
              )
               SELECT sequence, kind, created_unix_ms,
                      CASE WHEN kind='publication.recovery_failed' THEN aggregate_id ELSE command_id END,
                      retry_of_command_id,
                     entity_state, command_kind, agent_role, agent_phase, direct_merge,
                      action, outcome,
                       CASE WHEN kind='ticket.updated' THEN ts.intent_title_value
                           WHEN kind='scheduler.assigned' THEN (
                               SELECT convert_to(r.name,'UTF8') FROM history_scheduler_assignment_evidence h
                               JOIN runner_identities r ON r.id=convert_from(h.runner_value,'UTF8')
                               WHERE h.event_sequence=e.sequence)
                           ELSE reason END, bool_flag,
                      CASE WHEN kind='command.created' AND command_kind='run_agent'
                           THEN (SELECT manual_turn FROM command_agents WHERE command_agents.command_id=e.command_id)
                       END,
                       CASE WHEN kind='command.created' AND command_kind='run_agent'
                            THEN (SELECT {AGENT_WITHOUT_USER_INPUT} FROM command_agents WHERE command_agents.command_id=e.command_id)
                        END,
                        CASE WHEN $3='integrator' THEN COALESCE(
                            NULLIF(hc.result_agent_summary_value,''::bytea),
                             NULLIF(hc.agent_progress_summary_value,''::bytea)) END,
                         ts.title_runner, ts.title_routing_reason
                  FROM relevant_sequences relevant JOIN events e ON e.sequence=relevant.event_sequence
                 LEFT JOIN history_runner_command hc ON hc.event_sequence=e.sequence AND $3='integrator'
                 LEFT JOIN title_step ts ON ts.title_sequence=e.sequence
               WHERE sequence<$2
                  AND sequence >= (SELECT sequence FROM history_start)
               AND (($3='' AND kind IN ('ticket.created','ticket.updated','task.saved','task.edit_started',
                    'task.routing','task.retried','task.session_recovered','task.merger_recovered','scheduler.blocked','command.created','command.updated',
                      'question.created','question.updated','validation.snapshot_recovered','validation.rework_queued','validation.approved',
                      'validation.failed','validation.uncertain','validation.limit','validation.retry_queued',
                         'publication.recovered','publication.retry_queued','publication.recovery_failed','intent.action','implementation.restart','publication.manually_approved',
                      'supervisor.evaluation','memory.evaluation','intent.draft_reset_requested','intent.returned_to_draft'))
                 OR ($3='orchestrator' AND (
                     (aggregate_id=$1 AND kind IN ('task.routing','task.routing_run','task.title_run','scheduler.assigned','scheduler.started'))
                      OR ts.title_sequence IS NOT NULL
                      OR (kind IN ('command.updated','command.created') AND (agent_role IN ('orchestrator','orchestrator-question') OR command_kind='prepare_workspace')
                         AND aggregate_id IN (SELECT id FROM assigned_commands))))
                 OR ($3='integrator' AND (
                     (kind IN ('command.updated','command.created') AND agent_role IN ('merger','approved-publication')
                        AND (aggregate_id IN (SELECT id FROM assigned_commands) OR aggregate_id IN (SELECT id FROM integration_commands)))
                     OR kind IN ('publication.recovered','publication.retry_queued','publication.recovery_failed','task.merger_recovered','publication.manually_approved'))))
                AND (e.kind<>'task.routing' OR (e.reason IS NOT NULL AND e.reason <> ALL(
                    ARRAY(SELECT convert_to(note,'UTF8') FROM unnest($4::text[]) AS hidden(note)))))
               ORDER BY sequence DESC NULLS LAST LIMIT 101"),
        )?;
        let rows = statement.query_map(
            params![id, before.unwrap_or(i64::MAX as u64).min(i64::MAX as u64), role,
                super::routing::ROUTINE_NOTES.iter().map(|note| (*note).to_owned()).collect::<Vec<_>>()],
            |row| Ok(HistoryRow {
                sequence: row.get(0)?,
                kind: row.get(1)?,
                created_unix_ms: row.get(2)?,
                command_id: row.get(3)?,
                retry_of_command_id: row.get(4)?,
                entity_state: row.get(5)?,
                command_kind: row.get(6)?,
                agent_role: row.get(7)?,
                agent_phase: row.get(8)?,
                direct_merge: row.get(9)?,
                action: row.get(10)?,
                outcome: row.get(11)?,
                reason: row.get::<_,Option<Vec<u8>>>(12)?
                    .map(String::from_utf8).transpose().map_err(|_|pg::Error::Conversion)?,
                bool_flag: row.get(13)?,
                manual_turn: row.get(14)?,
                without_user_input: row.get(15)?,
                 log: row.get::<_,Option<Vec<u8>>>(16)?
                     .map(String::from_utf8).transpose().map_err(|_|pg::Error::Conversion)?,
                 title_runner: row.get(17)?,
                 title_routing_reason: row.get::<_,Option<Vec<u8>>>(18)?
                     .map(String::from_utf8).transpose().map_err(|_|pg::Error::Conversion)?,
            }),
        )?.collect::<std::result::Result<Vec<_>, _>>()?;
        let next_before = (rows.len() > 100).then(|| rows[99].sequence);
        // A command can publish multiple updates in one state. Collapse adjacent
        // repetitions on the same aggregate while preserving distinct questions.
        let mut entries = Vec::new();
        let mut previous = None;
        for mut row in rows.into_iter().take(100) {
            let log = match role {
                "orchestrator" => title_event_log(&row),
                "integrator" => integration_event_log(&mut row),
                _ => None,
            };
            if let Some((message, level)) = summarize(&row) {
                let command_id = match row.kind.as_str() {
                    "command.created" | "command.updated" |
                    "supervisor.evaluation" | "memory.evaluation" |
                    "validation.rework_queued" | "validation.approved" | "validation.failed" |
                     "validation.uncertain" | "validation.limit" | "validation.retry_queued" |
                      "publication.retry_queued" | "publication.recovery_failed" => row.command_id.as_deref(),
                    _ => None,
                }.and_then(|id| id.parse().ok());
                let dedup = command_id.map(|id| (id, message.clone(), level, log.clone()));
                if dedup.is_some() && dedup == previous && (row.kind == "command.updated"
                    || role == "integrator" && row.kind == "command.created") {
                    continue;
                }
                previous = dedup;
                entries.push(TaskHistoryEntry { sequence: row.sequence, created_unix_ms: row.created_unix_ms,
                    message, level, log,
                    command_id: if role.is_empty() {command_id} else {None},
                    factory_order: factory_order(&row) });
            }
        }
        Ok(TaskHistoryPage { entries, next_before })
    }
}

struct HistoryRow {
    sequence: u64,
    kind: String,
    created_unix_ms: u64,
    command_id: Option<String>,
    retry_of_command_id: Option<String>,
    entity_state: Option<String>,
    command_kind: Option<String>,
    agent_role: Option<String>,
    agent_phase: Option<String>,
    direct_merge: Option<bool>,
    action: Option<String>,
    outcome: Option<String>,
    reason: Option<String>,
    bool_flag: Option<bool>,
    manual_turn: Option<bool>,
    without_user_input: Option<bool>,
    log: Option<String>,
    title_runner: Option<String>,
    title_routing_reason: Option<String>,
}

fn title_event_log(row: &HistoryRow) -> Option<String> {
    if row.kind != "ticket.updated" { return None; }
    let title = row.reason.as_deref()?;
    let mut details = format!("Titel: {title}");
    if let Some(runner) = row.title_runner.as_deref().filter(|name| !name.trim().is_empty()) {
        details.push_str(&format!("\nRunner: {runner}"));
    }
    if let Some(reason) = row.title_routing_reason.as_deref().filter(|reason| !reason.trim().is_empty()) {
        details.push_str(&format!("\nRouting-Grund: {reason}"));
    }
    Some(details)
}

fn integration_event_log(row: &mut HistoryRow) -> Option<String> {
    let log = row.log.take().filter(|log| !log.trim().is_empty());
    if matches!(row.kind.as_str(), "command.created" | "command.updated") {
        // Keep historical failure output out of the collapsed headline. The
        // structured reason may contain information not in the agent summary.
        let reason = row.reason.take().filter(|reason| !reason.trim().is_empty());
        return match (reason, log) {
            (Some(reason), Some(log)) if reason != log => Some(format!("{reason}\n\n{log}")),
            (reason, log) => log.or(reason),
        };
    }
    log.or_else(|| row.reason.clone().filter(|reason| !reason.trim().is_empty()))
}

fn factory_order(row: &HistoryRow) -> Option<FactoryOrderKind> {
    use FactoryOrderKind::*;
    if row.command_id.is_some() && (row.kind == "supervisor.evaluation" && row.bool_flag == Some(false)
        || row.kind == "memory.evaluation" && row.outcome.as_deref() == Some("pending")) {
        return Some(Prompt);
    }
    if row.kind != "command.created" || row.entity_state.as_deref() != Some("pending") {
        return None;
    }
    match row.command_kind.as_deref()? {
        "run_agent" if row.manual_turn == Some(false) && row.without_user_input != Some(false)
            && (row.direct_merge == Some(true)
                || row.agent_role.as_deref() == Some(APPROVED_PUBLICATION_ROLE)) => Some(Deterministic),
        "run_agent" if row.manual_turn == Some(false) && is_factory_generated_prompt(
            row.agent_role.as_deref().unwrap_or_default(), false, row.without_user_input.map(|value| !value),
        ) => Some(Prompt),
        "prepare_workspace" | "checkpoint" | "review_checkpoint" | "integrate_review" | "target_git" => Some(Deterministic),
        _ => None,
    }
}

fn summarize(row: &HistoryRow) -> Option<(String, TaskHistoryLevel)> {
    use TaskHistoryLevel::*;
    let line = |text: &str, level| Some((text.to_owned(), level));
    match row.kind.as_str() {
        "ticket.created" => line("Aufgabe angelegt", Info),
        "task.saved" if row.bool_flag == Some(true) => line("Entwurf gespeichert", Info),
        "task.saved" => line("Aufgabe eingereiht", Info),
        "task.retried" => line("Intent erneut eingereiht", Info),
        "implementation.restart" => line("Folgeprompt zur Umsetzung eingereiht.", Info),
        "intent.action" => line(match row.action.as_deref()? {
            "requeue" => "Intent erneut eingereiht",
            "implement" => "Implementierung ohne Orchestrator eingereiht",
            "validate" => "Validierung manuell eingereiht",
            "merge" => "Manuell freigegebener Stand ist beim Merger eingereiht",
            _ => return None,
        }, Info),
        "publication.manually_approved" if row.retry_of_command_id.is_none() => line("Git-Snapshot ohne Reviewer-Freigabe manuell freigegeben", Warning),
        "task.session_recovered" => line("Factory setzt die gestoppte Session fort", Info),
        "task.merger_recovered" => line("Factory reiht den Merger mit demselben Snapshot erneut ein", Info),
        "publication.recovered" => line("Gesichertes Ergebnis auf dem Zielbranch bestätigt", Success),
        "publication.recovery_failed" => line(row.reason.as_deref()?, Error),
        "publication.retry_queued" if row.bool_flag == Some(true) =>
            line("Factory reiht den Merger gegen den aktuellen Zielstand ein", Info),
        "publication.retry_queued" => line("Factory versucht die Integration des geprüften Snapshots erneut", Info),
        "task.edit_started" => line("Aufgabe zur Bearbeitung geöffnet", Info),
        "intent.draft_reset_requested" => line("Wartet auf das Verwerfen von Session und Worktree", Warning),
        "intent.returned_to_draft" => line("Entwurf gespeichert", Info),
        "validation.rework_queued" => line("Reviewer hat Nacharbeit mit Vorrang eingereiht", Warning),
        "validation.snapshot_recovered" => line("Review-Snapshot nachträglich gesichert", Success),
        "validation.retry_queued" => line("Factory wiederholt den Review automatisch", Info),
        "validation.approved" => line("Reviewer hat die Erfüllung anhand des Textes bestätigt", Success),
        "validation.failed" => line("Reviewer konnte kein gültiges Urteil abgeben", Error),
        "validation.uncertain" => line("Reviewer konnte die Erfüllung anhand des Textes nicht beurteilen", Warning),
        "validation.limit" => line("Limit für automatische Nacharbeit erreicht", Warning),
        "supervisor.evaluation" if row.bool_flag == Some(true) => line("Supervisor-Auswertung abgeschlossen", Info),
        "supervisor.evaluation" => line("Supervisor prüft die Session", Info),
        "memory.evaluation" if row.outcome.as_deref() == Some("stored_branch_observation") => line("Memorizer hat Wissen für den Branch gespeichert", Success),
        "memory.evaluation" if row.outcome.as_deref() == Some("pending") => line("Memorizer prüft den abgeschlossenen Lauf", Info),
        "memory.evaluation" => line("Memorizer-Auswertung abgeschlossen", Info),
        "task.routing" => {
            let note = super::routing::visible_note(row.reason.as_deref()?)?;
            line(note, task_routing_level(note))
        }
        "task.routing_run" => line("Intent zur Analyse und Auswahl des nächsten Schritts vorgelegt", Info),
        "task.title_run" => line("Titelerstellung für diesen Intent gestartet", Info),
        "scheduler.assigned" => match row.reason.as_deref() {
            Some(name) => line(&format!("Runner ausgewählt ({name}); Arbeitsbereich beauftragt"), Success),
            None => line("Runner ausgewählt und Arbeitsbereich beauftragt", Success),
        },
        "scheduler.started" if row.agent_role.as_deref().is_none_or(str::is_empty) =>
            line("Intent zur Ausführung an den Implementer übergeben", Success),
        "scheduler.started" => line("Intent zur Ausführung an den Runner übergeben", Success),
        "scheduler.blocked" if row.bool_flag != Some(true) => {
            line(row.reason.as_deref().unwrap_or("Aufgabe blockiert"), Error)
        }
        "ticket.updated" if row.reason.is_some() => line(&format!("Titel erzeugt: {}", row.reason.as_deref()?), Success),
        "ticket.updated" => match row.entity_state.as_deref()? {
            "done" | "accepted" => line("Aufgabe abgeschlossen", Success),
            "target_main_confirmed" | "waiting_acceptance" => line("Warten auf Abnahme", Info),
            "review" => line("Ergebnis liegt vor", Success),
            "validating" => line("Intent wartet auf Textprüfung durch den Reviewer", Info),
            "blocked" => line("Aufgabe blockiert", Error),
            "cancelled" => line("Aufgabe abgebrochen", Warning),
            _ => line("Aufgabe aktualisiert", Info),
        },
        "question.created" => line("Rückfrage eingegangen", Warning),
        "question.updated" => match row.entity_state.as_deref()? {
            "answered" => line("Rückfrage beantwortet", Success),
            "answer_queued" => line("Antwort eingereiht", Info),
            "rejected" | "unknown" => line("Antwort nicht bestätigt", Error),
            _ => None,
        },
        "command.created" | "command.updated" => {
            // Runner acceptance alone says nothing about what the Orchestrator checked.
            if matches!(row.agent_role.as_deref(), Some("orchestrator" | "orchestrator-question")) {
                return match row.entity_state.as_deref()? {
                    // Routing can update a pending command without enqueueing it again.
                    "pending" if row.kind == "command.created" => line("Orchestrator eingereiht", Info),
                    "succeeded" => line("Orchestrator-Lauf abgeschlossen", Success),
                    "failed" => match row.reason.as_deref() {
                        Some(reason) => line(&format!("Orchestrator-Lauf fehlgeschlagen: {reason}"), Error),
                        None => line("Orchestrator-Lauf fehlgeschlagen", Error),
                    },
                    _ => None,
                };
            }
            let labels = match row.agent_role.as_deref() {
                Some("reviewer") => Some(("Reviewer eingereiht", "Reviewer prüft", "Reviewer-Lauf abgeschlossen", "Reviewer-Lauf fehlgeschlagen")),
                Some(APPROVED_PUBLICATION_ROLE) => Some(git_merge_labels()),
                Some(MERGER_ROLE) if row.direct_merge == Some(true) => Some(git_merge_labels()),
                Some(MERGER_ROLE) => Some(("Integrator eingereiht", "Integrator übernimmt das Ergebnis", "Integrator-Lauf abgeschlossen", "Integrator-Lauf fehlgeschlagen")),
                _ => None,
            };
            if let Some((pending, accepted, succeeded, failed)) = labels {
                return match row.entity_state.as_deref()? {
                    "pending" => line(pending, Info),
                    "accepted" => line(accepted, Info),
                    "succeeded" => line(succeeded, Success),
                    "failed" => match row.reason.as_deref() {
                        Some(reason) => line(&format!("{failed}: {reason}"), Error),
                        None => line(failed, Error),
                    },
                    _ => None,
                };
            }
            match (row.command_kind.as_deref()?, row.entity_state.as_deref()?) {
                ("prepare_workspace", "pending") => line("Arbeitsbereich wird vorbereitet", Info),
                ("prepare_workspace", "succeeded") => line("Arbeitsbereich vorbereitet", Success),
                ("prepare_workspace", "failed") => {
                    let reason = row.reason.as_deref().unwrap_or("Unbekannter Fehler");
                    line(&format!("Arbeitsbereich konnte nicht vorbereitet werden: {reason}"), Error)
                }
                ("run_agent", "accepted") if row.agent_phase.as_deref() == Some("running") =>
                    line("Bearbeitung läuft", Info),
                ("run_agent", "pending") => line("Bearbeitung an Runner übergeben", Info),
                ("run_agent", "succeeded") => line("Bearbeitung abgeschlossen", Success),
                ("run_agent", "failed") => line("Bearbeitung fehlgeschlagen", Error),
                ("target_git", "pending") => line("Git-Schritte für den Ziel-Checkout eingeplant", Info),
                ("checkpoint", "pending") => line("Snapshot zur Sicherung eingereiht", Info),
                ("review_checkpoint", "pending") => line("Snapshot zur Prüfung eingereiht", Info),
                ("integrate_review", "pending") => line("Geprüften Snapshot zur Integration eingereiht", Info),
                ("target_git", state @ ("succeeded" | "failed")) => {
                    let level = if state == "succeeded" { Success } else { Error };
                    line(row.reason.as_deref().unwrap_or("Git-Schritte beendet"), level)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn git_merge_labels() -> (&'static str, &'static str, &'static str, &'static str) {
    ("Git Merge eingereiht", "Git Merge läuft", "Git Merge abgeschlossen", "Git Merge fehlgeschlagen")
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
