use super::*;

impl Store {
    pub fn task_history(&self, id: TicketId, before: Option<u64>) -> Result<TaskHistoryPage> {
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
            "WITH assigned_commands(id) AS (
                SELECT r.prepare_id FROM scheduler_runs r WHERE r.ticket_id=$1
                  AND r.rowid=(SELECT MIN(first.rowid) FROM scheduler_runs first WHERE first.prepare_id=r.prepare_id)
                UNION SELECT agent_id FROM scheduler_runs WHERE ticket_id=$1 AND agent_id IS NOT NULL
                  UNION SELECT ((data)::jsonb #>> ARRAY['execution_command']) FROM tickets WHERE id=$1
                  UNION SELECT ((payload)::jsonb #>> ARRAY['execution_command']) FROM events WHERE aggregate_id=$1 AND kind='ticket.updated'
                  UNION SELECT ((payload)::jsonb #>> ARRAY['previous_command']) FROM events WHERE aggregate_id=$1 AND kind IN ('task.retried','task.session_recovered','task.merger_recovered','task.workspace_requeued','intent.action')
                  UNION SELECT ((payload)::jsonb #>> ARRAY['previous_root']) FROM events WHERE aggregate_id=$1 AND kind IN ('discussion.restart','discussion.implement')
                  UNION SELECT ((payload)::jsonb #>> ARRAY['previous_command']) FROM events WHERE aggregate_id=$1 AND kind IN ('discussion.restart','discussion.implement')
                  UNION SELECT source_id FROM validations WHERE ticket_id=$1
                  UNION SELECT reviewer_id FROM validations WHERE ticket_id=$1
                  UNION SELECT ((data)::jsonb #>> ARRAY['command']) FROM task_routing WHERE ticket_id=$1
                  UNION SELECT ((payload)::jsonb #>> ARRAY['command_id']) FROM events WHERE aggregate_id=$1 AND kind='task.routing_run'
                  UNION SELECT ((payload)::jsonb #>> ARRAY['command_id']) FROM events WHERE aggregate_id=$1 AND kind='intent.draft_reset_requested'
              ), related(id) AS (
                SELECT id FROM assigned_commands WHERE id IS NOT NULL
                UNION SELECT id FROM questions WHERE command_id IN (SELECT id FROM assigned_commands)
                UNION SELECT $1
             )
              SELECT sequence, kind, created_unix_ms, payload FROM events
               WHERE sequence<$2
                 AND sequence>=COALESCE((SELECT MAX(sequence) FROM events
                    WHERE aggregate_id=$1 AND kind='intent.returned_to_draft'),0)
                 AND (
                   aggregate_id IN (SELECT id FROM related)
                   OR (kind='supervisor.evaluation' AND ((payload)::jsonb #>> ARRAY['target_command_id']) IN (SELECT id FROM assigned_commands))
              )
               AND kind IN ('ticket.created','ticket.updated','task.saved','task.edit_started',
                    'task.routing','task.retried','task.session_recovered','task.merger_recovered','scheduler.blocked','command.created','command.updated',
                      'question.created','question.updated','validation.snapshot_recovered','validation.rework_queued','validation.approved',
                      'validation.failed','validation.uncertain','validation.limit','validation.retry_queued',
                       'publication.recovered','publication.retry_queued','intent.action','publication.manually_approved',
                      'supervisor.evaluation','memory.evaluation','intent.draft_reset_requested','intent.returned_to_draft')
             ORDER BY sequence DESC NULLS LAST LIMIT 101",
        )?;
        let rows = statement.query_map(
            params![id, before.unwrap_or(i64::MAX as u64).min(i64::MAX as u64)],
            |row| Ok((row.get::<_, u64>(0)?, row.get::<_, String>(1)?,
                       row.get::<_, u64>(2)?, row.get::<_, String>(3)?)),
        )?.collect::<std::result::Result<Vec<_>, _>>()?;
        let next_before = (rows.len() > 100).then(|| rows[99].0);
        // A command can publish multiple updates in one state. Collapse adjacent
        // repetitions on the same aggregate while preserving distinct questions.
        let mut entries = Vec::new();
        let mut previous = None;
        for (sequence, kind, created_unix_ms, payload) in rows.into_iter().take(100) {
            let payload: serde_json::Value = serde_json::from_str(&payload)?;
            if let Some((message, level)) = summarize(&kind, &payload) {
                let command_id = match kind.as_str() {
                    "command.created" | "command.updated" => payload["id"].as_str(),
                    "supervisor.evaluation" | "memory.evaluation" |
                    "validation.rework_queued" | "validation.approved" | "validation.failed" |
                     "validation.uncertain" | "validation.limit" | "validation.retry_queued" |
                     "publication.retry_queued" => payload["command_id"].as_str(),
                    _ => None,
                }.and_then(|id| id.parse().ok());
                let dedup = command_id.map(|id| (id, message.clone(), level));
                if dedup.is_some() && dedup == previous && kind == "command.updated" {
                    continue;
                }
                previous = dedup;
                entries.push(TaskHistoryEntry { sequence, created_unix_ms, message, level, command_id });
            }
        }
        Ok(TaskHistoryPage { entries, next_before })
    }
}

fn summarize(kind: &str, data: &serde_json::Value) -> Option<(String, TaskHistoryLevel)> {
    use TaskHistoryLevel::*;
    let line = |text: &str, level| Some((text.to_owned(), level));
    match kind {
        "ticket.created" => line("Aufgabe angelegt", Info),
        "task.saved" if data["draft"] == true => line("Entwurf gespeichert", Info),
        "task.saved" => line("Aufgabe eingereiht", Info),
        "task.retried" => line("Intent erneut eingereiht", Info),
        "intent.action" => line(match data["action"].as_str()? {
            "requeue" => "Intent erneut eingereiht",
            "implement" => "Implementierung ohne Orchestrator eingereiht",
            "validate" => "Validierung manuell eingereiht",
            "merge" => "Manuell freigegebener Stand ist beim Merger eingereiht",
            _ => return None,
        }, Info),
        "publication.manually_approved" if data["retry_of"].is_null() => line("Git-Snapshot ohne Reviewer-Freigabe manuell freigegeben", Warning),
        "task.session_recovered" => line("Factory setzt die gestoppte Session fort", Info),
        "task.merger_recovered" => line("Factory reiht den Merger mit demselben Snapshot erneut ein", Info),
        "publication.recovered" => line("Gesichertes Ergebnis auf dem Zielbranch bestätigt", Success),
        "publication.retry_queued" if data["merger"] == true =>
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
        "supervisor.evaluation" if data["resolved"] == true => line("Supervisor-Auswertung abgeschlossen", Info),
        "supervisor.evaluation" => line("Supervisor prüft die Session", Info),
        "memory.evaluation" if data["outcome"] == "stored_branch_observation" => line("Memorizer hat Wissen für den Branch gespeichert", Success),
        "memory.evaluation" if data["outcome"] == "pending" => line("Memorizer prüft den abgeschlossenen Lauf", Info),
        "memory.evaluation" => line("Memorizer-Auswertung abgeschlossen", Info),
        "task.routing" => {
            let note = data["routing_note"].as_str()?;
            line(note, task_routing_level(note))
        }
        "scheduler.blocked" if data["missing_model"] != true => {
            line(data["reason"].as_str().unwrap_or("Aufgabe blockiert"), Error)
        }
        "ticket.updated" => match data["status"].as_str()? {
            "done" => line("Aufgabe abgeschlossen", Success),
            "review" => line("Ergebnis liegt vor", Success),
            "validating" => line("Intent wartet auf Textprüfung durch den Reviewer", Info),
            "blocked" => line("Aufgabe blockiert", Error),
            "cancelled" => line("Aufgabe abgebrochen", Warning),
            _ => line("Aufgabe aktualisiert", Info),
        },
        "question.created" => line("Rückfrage eingegangen", Warning),
        "question.updated" => match data["state"].as_str()? {
            "answered" => line("Rückfrage beantwortet", Success),
            "answer_queued" => line("Antwort eingereiht", Info),
            "rejected" | "unknown" => line("Antwort nicht bestätigt", Error),
            _ => None,
        },
        "command.created" | "command.updated" => {
            let labels = match data["agent_spec"]["role"].as_str() {
                Some("orchestrator") => Some(("Orchestrator eingereiht", "Orchestrator prüft", "Orchestrator-Lauf abgeschlossen", "Orchestrator-Lauf fehlgeschlagen")),
                Some("reviewer") => Some(("Reviewer eingereiht", "Reviewer prüft", "Reviewer-Lauf abgeschlossen", "Reviewer-Lauf fehlgeschlagen")),
                Some(APPROVED_PUBLICATION_ROLE) => Some(git_merge_labels()),
                Some(MERGER_ROLE) if data["agent_spec"]["prompt"].as_str()
                    .and_then(|prompt| prompt.strip_prefix(DIRECT_MERGE_PREFIX))
                    .is_some_and(|source| source.parse::<CommandId>().is_ok()) => Some(git_merge_labels()),
                Some(MERGER_ROLE) => Some(("Merger eingereiht", "Merger übernimmt das Ergebnis", "Merger-Lauf abgeschlossen", "Merger-Lauf fehlgeschlagen")),
                _ => None,
            };
            if let Some((pending, accepted, succeeded, failed)) = labels {
                return match data["state"].as_str()? {
                    "pending" => line(pending, Info),
                    "accepted" => line(accepted, Info),
                    "succeeded" => line(succeeded, Success),
                    "failed" => line(failed, Error),
                    _ => None,
                };
            }
            match (data["kind"].as_str()?, data["state"].as_str()?) {
                ("prepare_workspace", "pending") => line("Arbeitsbereich wird vorbereitet", Info),
                ("prepare_workspace", "succeeded") => line("Arbeitsbereich vorbereitet", Success),
                ("prepare_workspace", "failed") => {
                    let reason = data["result"]["workspace_error"].as_str().unwrap_or("Unbekannter Fehler");
                    line(&format!("Arbeitsbereich konnte nicht vorbereitet werden: {reason}"), Error)
                }
                ("run_agent", "accepted") if data["agent_progress"]["phase"] == "running" =>
                    line("Bearbeitung läuft", Info),
                ("run_agent", "pending") => line("Bearbeitung an Runner übergeben", Info),
                ("run_agent", "succeeded") => line("Bearbeitung abgeschlossen", Success),
                ("run_agent", "failed") => line("Bearbeitung fehlgeschlagen", Error),
                ("target_git", "pending") => line("Git-Schritte für den Ziel-Checkout eingeplant", Info),
                ("target_git", "succeeded" | "failed") => {
                    let level = if data["state"] == "succeeded" { Success } else { Error };
                    line(data["result"]["git_summary"].as_str().unwrap_or("Git-Schritte beendet"), level)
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

    #[test]
    fn git_merge_history_distinguishes_git_and_agent() {
        let source = CommandId::new();
        let mut event = serde_json::json!({"kind":"run_agent", "state":"failed",
            "agent_spec":{"role":MERGER_ROLE, "prompt":format!("{DIRECT_MERGE_PREFIX}{source}")}});
        assert_eq!(summarize("command.updated", &event).unwrap().0, "Git Merge fehlgeschlagen");
        event["agent_spec"]["prompt"] = serde_json::json!(format!("{MERGE_PARENT_PREFIX}{source}"));
        assert_eq!(summarize("command.updated", &event).unwrap().0, "Merger-Lauf fehlgeschlagen");
    }
}
