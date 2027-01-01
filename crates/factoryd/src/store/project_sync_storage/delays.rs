use super::*;

/// Read existing processing facts in the status transaction. No Git, remote
/// calls, history reconstruction, or per-submission queries.
pub(in crate::store) fn sync_delays(
    db: &Connection,
    project: ProjectId,
) -> Result<Vec<wire::SyncDelay>> {
    let now = crate::unix_ms();
    let mut statement = db.prepare(DELAY_ROWS)?;
    let rows = statement
        .query_map(
            params![project.to_string(), QUESTION_AUTOMATION_PENDING],
            decode_delay,
        )?
        .collect::<pg::Result<Vec<_>>>()?;
    let model_error = if rows
        .iter()
        .any(|row| row.status == "conflict" && row.command.is_none())
    {
        merger_model_error(db, project)?
    } else {
        None
    };
    Ok(rows
        .iter()
        .filter_map(|row| project_delay(row, model_error.as_deref(), now))
        .collect())
}

const DELAY_ROWS: &str =
    "SELECT i.sequence,i.source,i.oid,i.status,i.retry_after_ms,i.processing_failed,
        p.paused,i.processing_until_ms,s.head,
        EXISTS(SELECT 1 FROM project_sync_conflicts sc WHERE sc.project_id=i.project_id),
        c.id,c.state,ce.blocker,ce.retry_after_ms,
        prep.id,prep.state,pe.blocker,pe.retry_after_ms,
        q.command_id,q.id,q.orchestration_note,
        busy.id,busy.state,busy.blocker,busy.retry_after_ms,busy.integration,
        failed.exit_code,failed.spawn_failed,failed.stderr,failed.action,
        substring(COALESCE(result.error_utf8,result.agent_summary_utf8) from 1 for 2048),
        stopped.command_id,stopped.cause,busy.detail,i.base_oid
    FROM project_integrations i JOIN active_projects p ON p.id=i.project_id
    LEFT JOIN project_sync s ON s.project_id=i.project_id
    LEFT JOIN commands c ON c.id=i.merger_command
    LEFT JOIN commands prep ON prep.id=i.merger_prepare
    LEFT JOIN factory_merger_executions ce ON ce.command_id=c.id
    LEFT JOIN factory_merger_executions pe ON pe.command_id=prep.id
    LEFT JOIN command_results result ON result.command_id=COALESCE(c.id,prep.id)
    LEFT JOIN LATERAL (
        SELECT q.command_id,q.id,left(q.orchestration_note,2048) AS orchestration_note FROM questions q
        WHERE q.command_id IN (i.merger_command,i.merger_prepare)
          AND q.state IN ('pending','rejected') AND q.orchestration_note<>$2
        ORDER BY q.rowid LIMIT 1
    ) q ON true
    LEFT JOIN LATERAL (
        SELECT command_id,'session' AS cause FROM session_interrupts
            WHERE command_id IN (i.merger_command,i.merger_prepare)
        UNION ALL SELECT command_id,'policy' FROM agent_policy_stops
            WHERE command_id IN (i.merger_command,i.merger_prepare)
        LIMIT 1
    ) stopped ON true
    LEFT JOIN LATERAL (
        SELECT owner.id,owner.state,e.blocker,e.retry_after_ms,
            substring(COALESCE(owned_result.error_utf8,owned_result.agent_summary_utf8,
                progress.summary_utf8) from 1 for 2048) AS detail,
            (SELECT dep.sequence FROM project_integrations dep
                WHERE dep.project_id=i.project_id
                  AND (dep.merger_command=owner.id OR dep.merger_prepare=owner.id)
                ORDER BY dep.sequence LIMIT 1) AS integration
        FROM project_mergers m JOIN commands owner ON owner.id=m.command_id
        LEFT JOIN factory_merger_executions e ON e.command_id=owner.id
        LEFT JOIN command_results owned_result ON owned_result.command_id=owner.id
        LEFT JOIN command_progress progress ON progress.command_id=owner.id
        WHERE m.project_id=i.project_id AND owner.state IN ('pending','accepted')
          AND i.status='conflict' AND i.merger_command IS NULL AND s.head=i.base_oid
    ) busy ON true
    LEFT JOIN LATERAL (
        SELECT g.exit_code,g.spawn_failed,substring(o.stderr from 1 for 2048) AS stderr,
            ARRAY(SELECT a.value FROM project_merger_git_arguments a
                WHERE a.operation_sequence=g.sequence ORDER BY a.position) AS action
        FROM (SELECT * FROM project_merger_git_operations
            WHERE project_id=i.project_id AND integration_sequence=i.sequence
              AND integration_step IS NULL ORDER BY sequence DESC LIMIT 1) g
        LEFT JOIN project_merger_git_output o ON o.operation_sequence=g.sequence
        WHERE (g.spawn_failed OR g.exit_code IS DISTINCT FROM 0)
          AND (i.processing_failed OR ce.blocker='git_failed' OR pe.blocker='git_failed')
    ) failed ON true
    WHERE i.project_id=$1 AND i.status<>'integrated' AND i.source NOT LIKE 'intent/%'
    ORDER BY i.sequence";

#[derive(Default)]
struct ExecutionEvidence {
    command: Option<CommandId>,
    state: Option<String>,
    blocker: Option<String>,
    retry_at_ms: Option<u64>,
}

#[derive(Default)]
struct DelayEvidence {
    integration: u64,
    source: String,
    oid: String,
    status: String,
    retry_at_ms: u64,
    git_failed: bool,
    paused: bool,
    processing_until_ms: u64,
    head: Option<String>,
    base: Option<String>,
    head_conflicted: bool,
    command: Option<CommandId>,
    execution: ExecutionEvidence,
    preparation: ExecutionEvidence,
    question: Option<(CommandId, String, String)>,
    busy: ExecutionEvidence,
    busy_integration: Option<u64>,
    busy_detail: Option<String>,
    git_exit: Option<i32>,
    git_spawn_failed: bool,
    git_stderr: Option<String>,
    git_action: Option<String>,
    command_error: Option<String>,
    stopped: Option<(CommandId, String)>,
}

fn decode_execution(row: &pg::Row, offset: usize) -> pg::Result<ExecutionEvidence> {
    Ok(ExecutionEvidence {
        command: row
            .get::<_, Option<String>>(offset)?
            .map(|id| id.parse().map_err(|_| pg::Error::Conversion))
            .transpose()?,
        state: row.get(offset + 1)?,
        blocker: row.get(offset + 2)?,
        retry_at_ms: row.get(offset + 3)?,
    })
}

fn decode_text(row: &pg::Row, offset: usize) -> pg::Result<Option<String>> {
    Ok(row
        .get::<_, Option<Vec<u8>>>(offset)?
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
}

fn decode_delay(row: &pg::Row) -> pg::Result<DelayEvidence> {
    let execution = decode_execution(row, 10)?;
    let preparation = decode_execution(row, 14)?;
    Ok(DelayEvidence {
        integration: row.get(0)?,
        source: row.get(1)?,
        oid: row.get(2)?,
        status: row.get(3)?,
        retry_at_ms: row.get(4)?,
        git_failed: row.get(5)?,
        paused: row.get(6)?,
        processing_until_ms: row.get(7)?,
        head: row.get(8)?,
        base: row.get(34)?,
        head_conflicted: row.get(9)?,
        command: execution.command.or(preparation.command),
        execution,
        preparation,
        question: row
            .get::<_, Option<String>>(18)?
            .map(|id| {
                Ok::<_, pg::Error>((
                    id.parse().map_err(|_| pg::Error::Conversion)?,
                    row.get(19)?,
                    row.get(20)?,
                ))
            })
            .transpose()?,
        busy: decode_execution(row, 21)?,
        busy_integration: row.get(25)?,
        busy_detail: decode_text(row, 33)?,
        git_exit: row.get(26)?,
        git_spawn_failed: row.get::<_, Option<bool>>(27)?.unwrap_or(false),
        git_stderr: decode_text(row, 28)?,
        git_action: row
            .get::<_, Option<Vec<String>>>(29)?
            .and_then(|arguments| git_subcommand(&arguments).map(str::to_owned)),
        command_error: decode_text(row, 30)?,
        stopped: row
            .get::<_, Option<String>>(31)?
            .map(|id| {
                Ok::<_, pg::Error>((id.parse().map_err(|_| pg::Error::Conversion)?, row.get(32)?))
            })
            .transpose()?,
    })
}

fn merger_model_error(db: &Connection, project: ProjectId) -> Result<Option<String>> {
    match super::super::models::role_selection(db, project, MERGER_ROLE).and_then(|selection| {
        if let Some(model) = selection {
            super::super::models::require_available(db, &model)?;
            Ok(None)
        } else {
            Ok(Some(
                "Für die Konfliktlösung ist kein Integrator-Modell ausgewählt.".into(),
            ))
        }
    }) {
        Ok(value) => Ok(value),
        Err(StoreError::Invalid(reason)) => Ok(Some(reason.into())),
        Err(error) => Err(error),
    }
}

fn project_delay(
    row: &DelayEvidence,
    model_error: Option<&str>,
    now: u64,
) -> Option<wire::SyncDelay> {
    if row.status == "integrated" || row.source.starts_with("intent/") {
        return None;
    }
    let mut command = row.command;
    let mut retry_at_ms = (row.retry_at_ms > now).then_some(row.retry_at_ms);
    let action = format!("Commit {} in Factory-main zusammenführen", row.oid);
    let cause = if row.paused {
        command = None;
        retry_at_ms = None;
        "Das Projekt ist pausiert; die Factory darf die Zusammenführung erst nach dem Fortsetzen ausführen.".into()
    } else if let Some((owner, question, note)) = &row.question {
        command = Some(*owner);
        retry_at_ms = None;
        format!(
            "Die Konfliktlösung wartet auf die Antwort auf Frage {question}: {}",
            safe_detail(note)
        )
    } else if let Some((owner, cause)) = &row.stopped {
        command = Some(*owner);
        retry_at_ms = None;
        if cause == "session" {
            "Die Session wurde ausdrücklich unterbrochen. Die Factory startet die Git-Konfliktlösung erst nach dem Fortsetzen erneut.".into()
        } else {
            "Die Agentenrichtlinie hat den Auftrag gestoppt. Dieser Auftrag darf die Git-Konfliktlösung nicht weiter ausführen.".into()
        }
    } else if let Some(execution) = [&row.execution, &row.preparation]
        .into_iter()
        .find(|execution| execution.blocker.is_some())
    {
        command = execution.command;
        retry_at_ms = execution.retry_at_ms.filter(|at| *at > now);
        let code = execution.blocker.as_deref().expect("selected blocker");
        let mut detail = if code == "git_failed" {
            git_failure(row)
        } else {
            super::super::factory_merger::blocker_reason(code).into()
        };
        if code != "git_failed" {
            if let Some(recorded) = &row.command_error {
                detail.push_str(" Letzte Auftragsmeldung: ");
                detail.push_str(&safe_detail(recorded));
            }
        }
        detail
    } else if row.git_failed {
        command = None;
        git_failure(row)
    } else if row.head_conflicted {
        command = None;
        "Die gemeinsame Factory-Git-Basis enthält noch Konflikte; vor dieser Zusammenführung muss die Factory diese Basis auflösen.".into()
    } else if row.head.is_none() {
        command = None;
        "Der erste gemeinsame Factory-Git-Stand ist noch nicht bereit; die Zusammenführung benötigt diesen Basis-Commit.".into()
    } else if row.status == "queued" && row.processing_until_ms > now {
        return None;
    } else if waits_for_integrator(row) && row.busy.command.is_some() {
        command = row.busy.command;
        retry_at_ms = row.busy.retry_at_ms.filter(|at| *at > now);
        let dependency = row
            .busy_integration
            .map(|id| format!(" durch Einreichung {id}"))
            .unwrap_or_default();
        let mut detail = row
            .busy
            .blocker
            .as_deref()
            .map(super::super::factory_merger::blocker_reason)
            .unwrap_or(if row.busy.state.as_deref() == Some("accepted") {
                "Die Factory führt diesen Auftrag im gemeinsamen Integrator-Arbeitsbereich aus."
            } else {
                "Der Auftrag ist für den gemeinsamen Integrator-Arbeitsbereich eingereiht."
            })
            .to_owned();
        if let Some(recorded) = &row.busy_detail {
            detail.push_str(" Letzte Auftragsmeldung: ");
            detail.push_str(&safe_detail(recorded));
        }
        format!("Der benötigte gemeinsame Integrator-Arbeitsbereich ist{dependency} belegt. {detail} Danach kann die Factory diese Git-Konfliktlösung starten.")
    } else if [&row.execution, &row.preparation]
        .into_iter()
        .any(|execution| execution.state.as_deref() == Some("failed"))
    {
        let detail = row
            .command_error
            .as_deref()
            .unwrap_or("Der zugeordnete Integrator-Auftrag wurde als fehlgeschlagen beendet.");
        let detail = safe_detail(detail);
        format!("Die zugeordnete Konfliktlösung ist fehlgeschlagen: {detail} Die Factory setzt dieselbe Konfliktlösung automatisch fort.")
    } else if row.status == "conflict" && row.command.is_none() {
        let error = model_error?;
        retry_at_ms = None;
        format!(
            "Die Factory kann die Git-Konfliktlösung nicht starten: {}",
            safe_detail(error)
        )
    } else {
        return None;
    };
    Some(wire::SyncDelay {
        source: row.source.clone(),
        integration: row.integration,
        command,
        blocker: format!("{action}. {cause}"),
        retry_at_ms,
    })
}

fn waits_for_integrator(row: &DelayEvidence) -> bool {
    row.status == "conflict"
        && row.execution.command.is_none()
        && row.head.is_some()
        && row.base == row.head
}

/// Interpret only Git's global option prefix, not any subcommand arguments.
fn git_subcommand(arguments: &[String]) -> Option<&str> {
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "-c" | "-C" | "--git-dir" | "--work-tree" | "--namespace" | "--config-env"
            | "--super-prefix" => {
                arguments.next()?;
            }
            "--" => return arguments.next().map(String::as_str),
            value if value.starts_with('-') => {}
            value => return Some(value),
        }
    }
    None
}

fn git_failure(row: &DelayEvidence) -> String {
    if row.git_action.is_none() && row.git_exit.is_none() && !row.git_spawn_failed {
        let detail = row.command_error.as_deref().map(safe_detail);
        return format!(
            "Die Factory-Verarbeitung dieser Git-Zusammenführung ist fehlgeschlagen. {} Die Factory versucht dieselbe Einreichung automatisch erneut.",
            detail.as_deref().unwrap_or("Der Verarbeitungsschritt hat keinen Fehlertext gespeichert.")
        );
    }
    let action = safe_detail(row.git_action.as_deref().unwrap_or("Zusammenführung"));
    let detail = row
        .git_stderr
        .as_deref()
        .filter(|text| !text.trim().is_empty())
        .or(row.command_error.as_deref());
    let outcome = if row.git_spawn_failed {
        "konnte nicht gestartet werden".into()
    } else if let Some(exit) = row.git_exit {
        format!("endete mit Exit-Code {exit}")
    } else {
        "wurde von der Verarbeitung als fehlgeschlagen gespeichert".into()
    };
    format!(
        "Letzte gespeicherte Factory-Git-Aktion {action} {outcome}. {} Die Factory versucht dieselbe Zusammenführung automatisch erneut.",
        safe_detail(detail.unwrap_or("Die Verarbeitung hat keinen zusätzlichen Fehlertext gespeichert."))
    )
}

fn safe_detail(text: &str) -> String {
    let mut detail = text
        .lines()
        .map(factory_platform::sync_cli::redact)
        .collect::<Vec<_>>()
        .join("\n");
    if text.len() >= 2048 {
        detail.push_str(" …");
    }
    detail
}

#[cfg(test)]
#[path = "../../../tests/unit/store/project_sync_storage/delays.rs"]
mod tests;
