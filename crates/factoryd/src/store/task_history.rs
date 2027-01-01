use super::command_storage::AGENT_WITHOUT_USER_INPUT;
use super::*;

// Keep the final event lookup parameterized by the Intent's selected sequence.
// Materializing relevant_sequences alone does not stop PostgreSQL from hashing
// the whole event history on the other side of a join. OFFSET 0 is the same
// pull-up fence used by the aggregate lookups below; it does not skip any rows.
const HISTORY_EVENT_LOOKUP: &str = "FROM relevant_sequences relevant
    CROSS JOIN LATERAL (
        SELECT sequence,kind,created_unix_ms,aggregate_id,command_id,retry_of_command_id,
            entity_state,command_kind,agent_role,agent_phase,direct_merge,action,outcome,reason,bool_flag
        FROM events WHERE sequence=relevant.event_sequence OFFSET 0
    ) e";

// Read the actual predecessor outside the displayed page. Adjacent rendered
// rows can belong to other commands, and a repeated receipt can be on page 2.
const HISTORY_REPEATED_ACCEPTANCE: &str = "CASE
    WHEN e.kind='command.updated' AND e.entity_state='accepted' THEN (
        SELECT prior.entity_state='accepted' FROM events prior
        WHERE prior.aggregate_id=e.aggregate_id
          AND prior.kind IN ('command.created','command.updated')
          AND prior.sequence<e.sequence
        ORDER BY prior.sequence DESC LIMIT 1
    ) ELSE false END";

// Each uninterrupted wait has one start, even across history pages. Older
// journals can contain both an integration receipt and a ticket update after
// the merge result. Prefer the first receipt following that command's success.
const HISTORY_ACCEPTANCE_STARTS: &str = "SELECT DISTINCT ON (phase) sequence
    FROM (
        SELECT sequence, command_id, entity_state,
            count(*) FILTER (WHERE entity_state NOT IN ('target_main_confirmed','waiting_acceptance'))
                OVER (ORDER BY sequence) AS phase
        FROM events WHERE aggregate_id=$1 AND kind='ticket.updated'
            AND sequence >= (SELECT sequence FROM history_start)
    ) ticket
    WHERE entity_state IN ('target_main_confirmed','waiting_acceptance')
    ORDER BY phase, EXISTS (
        SELECT 1 FROM events result WHERE result.aggregate_id=ticket.command_id
            AND result.kind='command.updated' AND result.entity_state='succeeded'
            AND (result.agent_role='approved-publication' OR result.direct_merge)
            AND result.sequence<ticket.sequence
    ) DESC, sequence";

impl Store {
    pub fn task_history(&self, id: TicketId, before: Option<u64>) -> Result<TaskHistoryPage> {
        self.history(id, before, "")
    }

    pub fn intent_agent_log(
        &self,
        id: TicketId,
        role: &str,
        before: Option<u64>,
    ) -> Result<TaskHistoryPage> {
        if !matches!(role, "orchestrator" | "integrator") {
            return Err(StoreError::NotFound);
        }
        self.history(id, before, role)
    }

    fn history(&self, id: TicketId, before: Option<u64>, role: &str) -> Result<TaskHistoryPage> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM tickets WHERE id=$1)",
            [id.to_string()],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(StoreError::NotFound);
        }
        Self::history_in(&db, id, before, role, false)
    }

    // Both callers already checked ticket visibility in this transaction.
    pub(super) fn history_in(
        db: &Transaction<'_>,
        id: TicketId,
        before: Option<u64>,
        role: &str,
        complete: bool,
    ) -> Result<TaskHistoryPage> {
        let id = id.to_string();
        // Consult the assignment journal, not all commands on a reused session.
        let mut statement = db.prepare(
            &format!("WITH history_start(sequence) AS (
                SELECT COALESCE(MAX(sequence),0) FROM events
                WHERE aggregate_id=$1 AND kind='intent.returned_to_draft'
              ), acceptance_starts AS ({HISTORY_ACCEPTANCE_STARTS}), title_step AS (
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
                        CASE WHEN $3='integrator' OR e.entity_state='failed' THEN COALESCE(
                            NULLIF(hc.result_agent_summary_value,''::bytea),
                             NULLIF(hc.agent_progress_summary_value,''::bytea)) END,
                          ts.title_runner, ts.title_routing_reason,
                          {HISTORY_REPEATED_ACCEPTANCE},
                            hq.external_kind_value, hq.external_payload_action_value,
                            CASE WHEN e.kind='ticket.updated' AND e.entity_state IN ('target_main_confirmed','waiting_acceptance')
                                THEN e.sequence NOT IN (SELECT sequence FROM acceptance_starts)
                                ELSE false END
                    {HISTORY_EVENT_LOOKUP}
                  LEFT JOIN history_runner_command hc ON hc.event_sequence=e.sequence
                    AND ($3='integrator' OR (e.kind='command.updated' AND e.entity_state='failed'
                         AND e.command_kind='run_agent'))
                  LEFT JOIN history_question hq ON hq.event_sequence=e.sequence
                  LEFT JOIN title_step ts ON ts.title_sequence=e.sequence
               WHERE sequence<$2
                  AND sequence >= (SELECT sequence FROM history_start)
               AND (($3='' AND kind IN ('chat.admin.mutated','ticket.created','ticket.updated','task.saved','task.edit_started',
                     'task.routing','task.workspace_requeued','task.retried','task.session_recovered','task.merger_recovered','scheduler.blocked','command.created','command.updated',
                      'question.created','question.updated','validation.snapshot_recovered','validation.rework_queued','validation.approved',
                      'validation.failed','validation.uncertain','validation.limit','validation.retry_queued',
                         'publication.recovered','publication.retry_queued','publication.recovery_failed','intent.action','implementation.restart','publication.manually_approved',
                      'supervisor.evaluation','memory.evaluation','intent.draft_reset_requested','intent.returned_to_draft'))
                 OR ($3='orchestrator' AND (
                     (aggregate_id=$1 AND kind IN ('task.routing','task.workspace_requeued','task.routing_run','task.title_run','scheduler.assigned','scheduler.started'))
                      OR ts.title_sequence IS NOT NULL
                      OR (kind IN ('command.updated','command.created') AND (agent_role IN ('orchestrator','orchestrator-question') OR command_kind='prepare_workspace')
                         AND aggregate_id IN (SELECT id FROM assigned_commands))))
                 OR ($3='integrator' AND (
                     (kind IN ('command.updated','command.created') AND agent_role IN ('merger','approved-publication')
                        AND (aggregate_id IN (SELECT id FROM assigned_commands) OR aggregate_id IN (SELECT id FROM integration_commands)))
                     OR kind IN ('publication.recovered','publication.retry_queued','publication.recovery_failed','task.merger_recovered','publication.manually_approved'))))
                AND (e.kind<>'task.routing' OR (e.reason IS NOT NULL AND e.reason <> ALL(
                    ARRAY(SELECT convert_to(note,'UTF8') FROM unnest($4::text[]) AS hidden(note)))))
               ORDER BY sequence DESC NULLS LAST LIMIT $5"),
        )?;
        let rows = statement
            .query_map(
                params![
                    id,
                    before.unwrap_or(i64::MAX as u64).min(i64::MAX as u64),
                    role,
                    super::routing::ROUTINE_NOTES
                        .iter()
                        .map(|note| (*note).to_owned())
                        .collect::<Vec<_>>(),
                    if complete { i64::MAX } else { 101 }
                ],
                |row| {
                    Ok(HistoryRow {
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
                        reason: row
                            .get::<_, Option<Vec<u8>>>(12)?
                            .map(String::from_utf8)
                            .transpose()
                            .map_err(|_| pg::Error::Conversion)?,
                        bool_flag: row.get(13)?,
                        manual_turn: row.get(14)?,
                        without_user_input: row.get(15)?,
                        log: row
                            .get::<_, Option<Vec<u8>>>(16)?
                            .map(String::from_utf8)
                            .transpose()
                            .map_err(|_| pg::Error::Conversion)?,
                        title_runner: row.get(17)?,
                        title_routing_reason: row
                            .get::<_, Option<Vec<u8>>>(18)?
                            .map(String::from_utf8)
                            .transpose()
                            .map_err(|_| pg::Error::Conversion)?,
                        repeated_acceptance: row.get::<_, Option<bool>>(19)?.unwrap_or(false),
                        question_kind: row
                            .get::<_, Option<Vec<u8>>>(20)?
                            .map(String::from_utf8)
                            .transpose()
                            .map_err(|_| pg::Error::Conversion)?,
                        question_action: row
                            .get::<_, Option<Vec<u8>>>(21)?
                            .map(String::from_utf8)
                            .transpose()
                            .map_err(|_| pg::Error::Conversion)?,
                        repeated_wait: row.get(22)?,
                    })
                },
            )?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let next_before = (!complete && rows.len() > 100).then(|| rows[99].sequence);
        // A command can publish multiple updates in one state. Collapse adjacent
        // repetitions on the same aggregate while preserving distinct questions.
        let mut entries = Vec::new();
        let mut previous = None;
        for mut row in rows
            .into_iter()
            .take(if complete { usize::MAX } else { 100 })
        {
            let log = match role {
                "orchestrator" => title_event_log(&row),
                "integrator" => integration_event_log(&mut row),
                _ => None,
            };
            if let Some(mut entry) = history_entry(&row, log) {
                let dedup = entry
                    .command_id
                    .map(|id| (id, entry.message.clone(), entry.level, entry.log.clone()));
                if dedup.is_some()
                    && dedup == previous
                    && (row.kind == "command.updated"
                        || role == "integrator" && row.kind == "command.created")
                {
                    continue;
                }
                previous = dedup;
                if !role.is_empty() {
                    entry.command_id = None;
                }
                entries.push(entry);
            }
        }
        Ok(TaskHistoryPage {
            entries,
            next_before,
        })
    }
}

fn history_entry(row: &HistoryRow, log: Option<String>) -> Option<TaskHistoryEntry> {
    let (message, level) = summarize(row)?;
    let command_id = match row.kind.as_str() {
        "command.created"
        | "command.updated"
        | "supervisor.evaluation"
        | "memory.evaluation"
        | "validation.rework_queued"
        | "validation.approved"
        | "validation.failed"
        | "validation.uncertain"
        | "validation.limit"
        | "validation.retry_queued"
        | "publication.retry_queued"
        | "publication.recovery_failed" => row.command_id.as_deref(),
        _ => None,
    }
    .and_then(|id| id.parse().ok());
    Some(TaskHistoryEntry {
        sequence: row.sequence,
        created_unix_ms: row.created_unix_ms,
        message,
        level,
        log,
        command_id,
        review_rework: row.kind == "validation.rework_queued",
        factory_order: factory_order(row),
        command_state: command_event_state(row),
    })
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
    repeated_acceptance: bool,
    repeated_wait: bool,
    question_kind: Option<String>,
    question_action: Option<String>,
}

fn command_event_state(row: &HistoryRow) -> Option<CommandState> {
    if !matches!(row.kind.as_str(), "command.created" | "command.updated") {
        return None;
    }
    match row.entity_state.as_deref()? {
        "pending" => Some(CommandState::Pending),
        "accepted" => Some(CommandState::Accepted),
        "succeeded" => Some(CommandState::Succeeded),
        "failed" => Some(CommandState::Failed),
        _ => None,
    }
}

fn title_event_log(row: &HistoryRow) -> Option<String> {
    if row.kind != "ticket.updated" {
        return None;
    }
    let title = row.reason.as_deref()?;
    let mut details = format!("Titel: {title}");
    if let Some(runner) = row
        .title_runner
        .as_deref()
        .filter(|name| !name.trim().is_empty())
    {
        details.push_str(&format!("\nRunner: {runner}"));
    }
    if let Some(reason) = row
        .title_routing_reason
        .as_deref()
        .filter(|reason| !reason.trim().is_empty())
    {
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
    log.or_else(|| {
        row.reason
            .clone()
            .filter(|reason| !reason.trim().is_empty())
    })
}

fn factory_order(row: &HistoryRow) -> Option<FactoryOrderKind> {
    use FactoryOrderKind::*;
    if row.command_id.is_some()
        && (row.kind == "supervisor.evaluation" && row.bool_flag == Some(false)
            || row.kind == "memory.evaluation" && row.outcome.as_deref() == Some("pending"))
    {
        return Some(Prompt);
    }
    if row.kind != "command.created" || row.entity_state.as_deref() != Some("pending") {
        return None;
    }
    match row.command_kind.as_deref()? {
        "run_agent"
            if row.manual_turn == Some(false)
                && row.without_user_input != Some(false)
                && (row.direct_merge == Some(true)
                    || row.agent_role.as_deref() == Some(APPROVED_PUBLICATION_ROLE)) =>
        {
            Some(Deterministic)
        }
        "run_agent"
            if row.manual_turn == Some(false)
                && is_factory_generated_prompt(
                    row.agent_role.as_deref().unwrap_or_default(),
                    false,
                    row.without_user_input.map(|value| !value),
                ) =>
        {
            Some(Prompt)
        }
        "prepare_workspace" | "checkpoint" | "review_checkpoint" | "integrate_review"
        | "target_git" => Some(Deterministic),
        _ => None,
    }
}

fn summarize(row: &HistoryRow) -> Option<(String, TaskHistoryLevel)> {
    use TaskHistoryLevel::*;
    let line = |text: &str, level| Some((text.to_owned(), level));
    match row.kind.as_str() {
        "chat.admin.mutated" => line(
            &format!(
                "Chat · {}: {}",
                row.action.as_deref().unwrap_or("Aktion"),
                row.reason.as_deref()?
            ),
            Info,
        ),
        "ticket.created" => line("Aufgabe angelegt", Info),
        "task.saved" if row.bool_flag == Some(true) => line("Entwurf gespeichert", Info),
        "task.saved" => line("Aufgabe eingereiht", Info),
        "task.retried" => line("Intent erneut eingereiht", Info),
        "implementation.restart" => line("Folgeprompt zur Umsetzung eingereiht.", Info),
        "intent.action" => line(
            match row.action.as_deref()? {
                "requeue" => "Intent erneut eingereiht",
                "unarchive" => "Intent aus dem Archiv geholt",
                "archive" => "Intent archiviert",
                "implement" => "Implementierung ohne Orchestrator eingereiht",
                "validate" => "Validierung manuell eingereiht",
                "merge" => "Manuell freigegebener Stand ist beim Merger eingereiht",
                _ => return None,
            },
            Info,
        ),
        "publication.manually_approved" if row.retry_of_command_id.is_none() => line(
            "Git-Snapshot ohne Reviewer-Freigabe manuell freigegeben",
            Warning,
        ),
        "task.session_recovered" => line("Factory setzt die gestoppte Session fort", Info),
        "task.merger_recovered" => line(
            "Factory reiht den Merger mit demselben Snapshot erneut ein",
            Info,
        ),
        "publication.recovered" => {
            line("Gesichertes Ergebnis auf dem Zielbranch bestätigt", Success)
        }
        "publication.recovery_failed" => line(row.reason.as_deref()?, Error),
        "publication.retry_queued" if row.bool_flag == Some(true) => line(
            "Factory reiht den Merger gegen den aktuellen Zielstand ein",
            Info,
        ),
        "publication.retry_queued" => line(
            "Factory versucht die Integration des geprüften Snapshots erneut",
            Info,
        ),
        "task.edit_started" => line("Aufgabe zur Bearbeitung geöffnet", Info),
        "intent.draft_reset_requested" => {
            line("Wartet auf das Verwerfen von Session und Worktree", Warning)
        }
        "intent.returned_to_draft" => line("Entwurf gespeichert", Info),
        "validation.rework_queued" => {
            line("Reviewer hat Nacharbeit mit Vorrang eingereiht", Warning)
        }
        "validation.snapshot_recovered" => line("Review-Snapshot nachträglich gesichert", Success),
        "validation.retry_queued" => line("Factory wiederholt den Review automatisch", Info),
        // The native review response owns the verdict. Processing that verdict
        // is internal bookkeeping, not a second successful review.
        "validation.approved" => None,
        "validation.failed" => line("Reviewer konnte kein gültiges Urteil abgeben", Error),
        "validation.uncertain" => line(
            "Reviewer konnte die Erfüllung anhand des Textes nicht beurteilen",
            Warning,
        ),
        "validation.limit" => line("Limit für automatische Nacharbeit erreicht", Warning),
        "supervisor.evaluation" if row.bool_flag == Some(true) => {
            line("Supervisor-Auswertung abgeschlossen", Info)
        }
        "supervisor.evaluation" => line("Supervisor prüft die Session", Info),
        "memory.evaluation" if row.outcome.as_deref() == Some("stored_branch_observation") => {
            line("Memorizer hat Wissen für den Branch gespeichert", Success)
        }
        "memory.evaluation" if row.outcome.as_deref() == Some("pending") => {
            line("Memorizer prüft den abgeschlossenen Lauf", Info)
        }
        "memory.evaluation" => line("Memorizer-Auswertung abgeschlossen", Info),
        "task.workspace_requeued" => line(row.reason.as_deref()?, Info),
        "task.routing" => {
            let note = super::routing::visible_note(row.reason.as_deref()?)?;
            line(note, task_routing_level(note))
        }
        "task.routing_run" => line(
            "Intent zur Analyse und Auswahl des nächsten Schritts vorgelegt",
            Info,
        ),
        "task.title_run" => line("Titelerstellung für diesen Intent gestartet", Info),
        "scheduler.assigned" => match row.reason.as_deref() {
            Some(name) => line(
                &format!("Runner ausgewählt ({name}); Arbeitsbereich beauftragt"),
                Success,
            ),
            None => line("Runner ausgewählt und Arbeitsbereich beauftragt", Success),
        },
        "scheduler.started" if row.agent_role.as_deref().is_none_or(str::is_empty) => line(
            "Intent zur Ausführung an den Implementer übergeben",
            Success,
        ),
        "scheduler.started" => line("Intent zur Ausführung an den Runner übergeben", Success),
        "scheduler.blocked" if row.bool_flag != Some(true) => {
            line(row.reason.as_deref().unwrap_or("Aufgabe blockiert"), Error)
        }
        "ticket.updated" if row.reason.is_some() => line(
            &format!("Titel erzeugt: {}", row.reason.as_deref()?),
            Success,
        ),
        "ticket.updated" if row.repeated_wait => None,
        "ticket.updated" => match row.entity_state.as_deref()? {
            "done" | "accepted" => line("Aufgabe abgeschlossen", Success),
            "target_main_confirmed" | "waiting_acceptance" => {
                line("Warten auf Abnahme", UserAction)
            }
            "review" => line("Ergebnis liegt vor", Success),
            // The review command reports the actual start once.
            "validating" => None,
            "blocked" => line("Aufgabe blockiert", Error),
            "cancelled" => line("Aufgabe abgebrochen", Warning),
            // Internal bookkeeping is not a user-visible lifecycle event.
            // Commands and questions report their own concrete transitions.
            _ => None,
        },
        "question.created" | "question.updated" => question_event(row),
        "command.created" | "command.updated" => {
            // Enqueueing is represented by creation, not by later metadata
            // updates while the same command is still pending. This also keeps
            // its original Factory prompt/order and works across history pages.
            if row.kind == "command.updated" && row.entity_state.as_deref() == Some("pending") {
                return None;
            }
            let failure_reason = row
                .reason
                .as_deref()
                .filter(|reason| !reason.trim().is_empty())
                .or_else(|| {
                    row.log
                        .as_deref()
                        .filter(|summary| !summary.trim().is_empty())
                });
            // The section and native Factory prompt already identify this run.
            // Its visible lifecycle starts when the reviewer actually checks.
            if row.agent_role.as_deref() == Some("reviewer")
                && row.entity_state.as_deref() == Some("pending")
            {
                return None;
            }
            // Runner acceptance alone says nothing about what the Orchestrator checked.
            if matches!(
                row.agent_role.as_deref(),
                Some("orchestrator" | "orchestrator-question")
            ) {
                return match row.entity_state.as_deref()? {
                    // Routing can update a pending command without enqueueing it again.
                    "pending" if row.kind == "command.created" => {
                        line("Orchestrator eingereiht", Info)
                    }
                    "succeeded" => line("Orchestrator-Lauf abgeschlossen", Success),
                    "failed" => match failure_reason {
                        Some(reason) => line(
                            &format!("Orchestrator-Lauf fehlgeschlagen: {reason}"),
                            Error,
                        ),
                        None => line("Orchestrator-Lauf fehlgeschlagen", Error),
                    },
                    _ => None,
                };
            }
            let labels = match row.agent_role.as_deref() {
                Some("reviewer") => Some((
                    "Reviewer eingereiht",
                    "Reviewer prüft",
                    "Reviewer-Lauf abgeschlossen",
                    "Reviewer-Lauf fehlgeschlagen",
                )),
                Some(APPROVED_PUBLICATION_ROLE) => Some(git_merge_labels()),
                Some(MERGER_ROLE) if row.direct_merge == Some(true) => Some(git_merge_labels()),
                Some(MERGER_ROLE) => Some((
                    "Integrator eingereiht",
                    "Integrator übernimmt das Ergebnis",
                    "Integrator-Lauf abgeschlossen",
                    "Integrator-Lauf fehlgeschlagen",
                )),
                _ => None,
            };
            if let Some((pending, accepted, succeeded, failed)) = labels {
                // Compare with the actual preceding command event, not the
                // adjacent displayed row. Metadata updates, interleaved events
                // and history page boundaries do not start a second review.
                if row.repeated_acceptance {
                    return None;
                }
                return match row.entity_state.as_deref()? {
                    "pending" => line(pending, Info),
                    "accepted" => line(accepted, Info),
                    "succeeded" => line(succeeded, Success),
                    "failed" => match failure_reason {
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
                    line(
                        &format!("Arbeitsbereich konnte nicht vorbereitet werden: {reason}"),
                        Error,
                    )
                }
                ("run_agent", "accepted") if row.agent_phase.as_deref() == Some("running") => {
                    line("Bearbeitung läuft", Info)
                }
                ("run_agent", "pending") => line("Bearbeitung an Runner übergeben", Info),
                ("run_agent", "succeeded") => line("Bearbeitung abgeschlossen", Success),
                ("run_agent", "failed") => match failure_reason {
                    Some(reason) => line(&format!("Bearbeitung fehlgeschlagen: {reason}"), Error),
                    None => line("Bearbeitung fehlgeschlagen", Error),
                },
                ("target_git", "pending") => {
                    line("Git-Schritte für den Ziel-Checkout eingeplant", Info)
                }
                ("checkpoint", "pending") => line("Snapshot zur Sicherung eingereiht", Info),
                ("review_checkpoint", "pending") => line("Snapshot zur Prüfung eingereiht", Info),
                ("integrate_review", "pending") => {
                    line("Geprüften Snapshot zur Integration eingereiht", Info)
                }
                ("target_git", state @ ("succeeded" | "failed")) => {
                    let level = if state == "succeeded" { Success } else { Error };
                    line(
                        row.reason.as_deref().unwrap_or("Git-Schritte beendet"),
                        level,
                    )
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn question_event(row: &HistoryRow) -> Option<(String, TaskHistoryLevel)> {
    use TaskHistoryLevel::*;
    // Classify the original event, not the current question or a translated
    // message. The same delivery protocol carries three different meanings.
    let permission = row.question_kind.as_deref() == Some("permission");
    let handoff = permission && row.question_action.as_deref() == Some(FACTORY_HANDOFF_ACTION);
    let state = row.entity_state.as_deref()?;
    let message = if handoff {
        match state {
            "pending" if row.kind == "question.created" => {
                "Übergabe an Factory zum Review durch den Reviewer angefordert"
            }
            "answer_queued" => {
                "Factory-Bestätigung der Review-Übergabe wartet auf Zustellung an OpenCode"
            }
            "answered" => "Factory-Bestätigung der Review-Übergabe an OpenCode zugestellt",
            "rejected" => "OpenCode hat die Factory-Bestätigung der Review-Übergabe zurückgewiesen",
            "unknown" => "Zustellabgleich der Factory-Bestätigung mit OpenCode erforderlich",
            _ => return None,
        }
    } else if permission {
        match state {
            "pending" if row.kind == "question.created" => "Freigabe angefordert",
            "answer_queued" => "Freigabeentscheidung wartet auf Zustellung an OpenCode",
            "answered" => "Freigabeentscheidung an OpenCode zugestellt",
            "rejected" => "OpenCode hat die Freigabeentscheidung zurückgewiesen",
            "unknown" => "Zustellabgleich der Freigabeentscheidung mit OpenCode erforderlich",
            _ => return None,
        }
    } else {
        // The native form displays the question, answer and delivery state.
        // Do not add a redundant notice, or invent a question without a form.
        return match (row.question_kind.as_deref(), state) {
            (Some("form"), "rejected") => {
                Some(("OpenCode hat die Antwort zurückgewiesen".into(), Error))
            }
            (Some("form"), "unknown") => Some((
                "Zustellabgleich der Antwort mit OpenCode erforderlich".into(),
                Info,
            )),
            _ => None,
        };
    };
    Some((
        message.into(),
        if state == "rejected" { Error } else { Info },
    ))
}

fn git_merge_labels() -> (&'static str, &'static str, &'static str, &'static str) {
    (
        "Git Merge eingereiht",
        "Git Merge läuft",
        "Git Merge abgeschlossen",
        "Git Merge fehlgeschlagen",
    )
}

#[cfg(test)]
#[path = "../../tests/unit/store/task_history/tests.rs"]
mod tests;
