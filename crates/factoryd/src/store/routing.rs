use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Decision {
    Discussion {
        reason: String,
    },
    New {
        reason: String,
    },
    Session {
        session_id: CommandId,
        reason: String,
    },
    Wait {
        reason: String,
        #[serde(default)]
        question: Option<String>,
    },
    Defer {
        reason: String,
    },
    Discard {
        reason: String,
    },
    TargetGit {
        reason: String,
        worktree_prompt: Option<String>,
        git: TargetGitPlan,
    },
}
#[derive(Serialize, Deserialize)]
pub(super) struct Evaluation {
    pub candidates: Vec<CommandId>,
    pub input: String,
    #[serde(default)]
    pub max_parallel: u8,
    pub command: CommandId,
    pub decision: Option<Decision>,
    pub resolved: bool,
    pub after_ms: u64,
    pub attempts: u32,
    #[serde(default)]
    pub question_id: Option<QuestionId>,
}
pub(super) enum Route {
    Discussion,
    New,
    Session(CommandId),
    TargetGit {
        worktree_prompt: Option<String>,
        git: TargetGitPlan,
    },
    Pending,
}
fn clip(s: &str, max: usize) -> String {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].into()
}

fn intent_title(title: &str) -> Option<String> {
    if title.chars().any(|c| c.is_control() && !c.is_whitespace()) {
        return None;
    }
    let title = title
        .split_whitespace()
        .take(5)
        .collect::<Vec<_>>()
        .join(" ");
    let title = clip(&title, 120).trim_end().to_owned();
    (!title.is_empty()).then_some(title)
}

fn response_object(summary: &str) -> Option<serde_json::Map<String, serde_json::Value>> {
    let response = summary.trim();
    // Some models wrap an otherwise valid response in a Markdown code fence.
    let json = if let Some((fence, rest)) = response.split_once('\n') {
        if matches!(fence.trim_end(), "```json" | "```") {
            rest.strip_suffix("\n```")?.trim()
        } else {
            response
        }
    } else {
        response
    };
    serde_json::from_str(json).ok()
}

pub(super) const MCP_TITLE_PREFIX: &str = "title-mcps-v1:";

fn inferred_mcps(
    value: &serde_json::Value,
    choices: &BTreeMap<String, String>,
) -> Option<BTreeSet<String>> {
    let mut ids = BTreeSet::new();
    for item in value.as_array()? {
        let id = item.as_str()?;
        if choices.contains_key(id) {
            ids.insert(id.to_owned());
        }
    }
    Some(ids)
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/routing/support/stateless_title_inference_accepts_only_offered_ids.rs"
));

fn save_title(tx: &Transaction<'_>, ticket: &mut Ticket, title: String) -> Result<()> {
    if ticket.intent_title.is_none() {
        ticket.intent_title = Some(title);
        // A generated heading is not a user edit. In particular it must not
        // invalidate the revision held by an open draft editor.
        tx.execute(
            "UPDATE tickets SET intent_title=$2 WHERE id=$1",
            params![ticket.id.to_string(), ticket.intent_title.as_deref()],
        )?;
        event(tx, "ticket.updated", ticket.id.to_string(), ticket)?;
    }
    Ok(())
}

fn streamed_title(text: &str) -> Option<String> {
    let text = text.trim_start();
    let text = match text.split_once('\n') {
        Some((fence, rest)) if matches!(fence.trim_end(), "```json" | "```") => rest,
        _ => text,
    };
    let text = text.trim_start().strip_prefix('{')?.trim_start();
    let text = text
        .strip_prefix("\"intent_title\"")?
        .trim_start()
        .strip_prefix(':')?
        .trim_start();
    // Parse only the first value: the rest of the routing response may not exist yet.
    let prefix = clip(text, 1024);
    let mut values = serde_json::Deserializer::from_str(&prefix).into_iter::<String>();
    let title = values.next()?.ok()?;
    if !prefix[values.byte_offset()..]
        .trim_start()
        .starts_with([',', '}'])
    {
        return None;
    }
    intent_title(&title)
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/routing/support/streamed_intent_title_requires_a_complete_nonempty_value.rs"
));

pub(super) fn save_streamed_title(
    tx: &Transaction<'_>,
    command: CommandId,
    messages: &[serde_json::Value],
) -> Result<bool> {
    let Some(title) = messages
        .iter()
        .filter(|message| message["type"] == "assistant")
        .filter_map(|message| message["content"].as_array())
        .filter_map(|parts| parts.iter().find(|part| part["type"] == "text"))
        .filter_map(|part| part["text"].as_str())
        .find_map(streamed_title)
    else {
        return Ok(false);
    };
    // Both legacy routing and independent title requests can stream a title.
    // Only the current attempt may write it. The scheduler owns the handoff.
    let ticket = super::relational::select_tickets(
        tx,
        "SELECT t.id FROM intent_input_commands i
         JOIN tickets t ON t.id=i.ticket_id JOIN active_projects p ON p.id=t.project_id
          JOIN command_agents a ON a.command_id=i.command_id
          WHERE i.command_id=$1 AND a.read_only AND a.role='orchestrator'
            AND a.continuation_root IS NULL AND (
              EXISTS(SELECT 1 FROM task_routing r WHERE r.ticket_id=t.id AND r.command_id=$1)
               OR EXISTS(SELECT 1 FROM task_title_runs r WHERE r.ticket_id=t.id AND r.command_id=$1
                   AND NOT starts_with(r.input,$2)))
            AND t.intent_title IS NULL AND (NOT t.draft OR t.title_input_event IS NOT NULL)
           AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
        params![command.to_string(), MCP_TITLE_PREFIX],
    )?
    .pop();
    if let Some(mut ticket) = ticket {
        save_title(tx, &mut ticket, title)?;
        return Ok(true);
    }
    Ok(false)
}

pub(super) const OLD_SYNC_WAIT_NOTE: &str =
    "Kein Runner mit bestätigtem Projektstand: Online-Runner und Git-Quelle prüfen.";

// Match only former Factory-generated boilerplate, never arbitrary log text.
pub(super) const ROUTINE_NOTES: &[&str] = &[
    "",
    OLD_SYNC_WAIT_NOTE,
    "Der gewählte Runner hat den bestätigten Projektstand noch nicht. Git-Synchronisation des Runners prüfen.",
    "Wartet auf einen kompatiblen Runner für den bestätigten Projektstand.",
    "Wartet auf einen verfügbaren Runner mit Projektstand.",
    "Wartet auf eine nutzbare Projektquelle auf einem passenden Runner.",
    "Wartet auf den für Claude Agent ausgewählten Runner mit den benötigten Modellen und dem Projektstand.",
    "Wartet auf den gewählten Runner.",
    "Auto: Neuer Auftrag verwendet den letzten bestätigten Projektstand aus der Factory.",
    "Dieser Intent erhält eine eigene OpenCode-Session.",
    "Orchestrator kann noch nicht starten; Projektprofil, Runner-Zuordnung und Steuerung pruefen",
];

pub(super) fn visible_note(text: &str) -> Option<&str> {
    (!ROUTINE_NOTES.contains(&text.trim())).then_some(text)
}

pub(super) fn note(tx: &Transaction<'_>, t: &mut Ticket, text: &str) -> Result<()> {
    let text = clip(text, 1024);
    let unchanged: bool = tx.query_row(
        "SELECT status=$2 FROM tickets WHERE id=$1",
        params![t.id.to_string(), t.status.code()],
        |r| r.get(0),
    )?;
    if t.routing_note == text && unchanged {
        return Ok(());
    }
    t.routing_note = text;
    t.revision.0 += 1;
    t.updated_unix_ms = super::super::unix_ms();
    super::relational::save_ticket_header(tx, t)?;
    event(tx, "task.routing", t.id.to_string(), t)
}
fn save(tx: &Transaction<'_>, id: TicketId, e: &Evaluation) -> Result<()> {
    super::input_purges::remember(tx, id, e.command)?;
    super::workflow_storage::save_routing_evaluation(tx, id, e, false)
}

fn save_evaluation(
    tx: &Transaction<'_>,
    id: TicketId,
    e: &Evaluation,
    title_only: bool,
) -> Result<()> {
    if !title_only {
        return save(tx, id, e);
    }
    super::input_purges::remember(tx, id, e.command)?;
    super::workflow_storage::save_routing_evaluation(tx, id, e, true)
}

pub(super) fn close_clarification(tx: &Transaction<'_>, ticket: TicketId) -> Result<()> {
    if let Some(id) = super::workflow_storage::load_routing_evaluation(tx, ticket, false)?
        .and_then(|e| e.question_id)
    {
        let mut question = super::questions::load(tx, id)?;
        if question.state == QuestionState::Pending {
            question.state = QuestionState::Unknown;
            super::questions::save(tx, &mut question)?;
        }
        tx.execute(
            "DELETE FROM task_routing WHERE ticket_id=$1",
            [ticket.to_string()],
        )?;
    }
    Ok(())
}

/// Detach the superseded evaluation so late results cannot dispatch the old input.
/// The controller owns its command and historical output independently.
pub(super) fn invalidate_for_edit(tx: &Transaction<'_>, ticket: TicketId) -> Result<()> {
    close_clarification(tx, ticket)?;
    tx.execute(
        "DELETE FROM task_routing WHERE ticket_id=$1",
        [ticket.to_string()],
    )?;
    Ok(())
}

pub(super) fn answer_clarification(
    tx: &Transaction<'_>,
    value: &mut Question,
    body: &AnswerQuestion,
) -> Result<bool> {
    let ticket = super::relational::select_tickets(
        tx,
        "SELECT t.id FROM task_routing r JOIN tickets t ON t.id=r.ticket_id
         JOIN active_projects p ON p.id=t.project_id
         WHERE r.question_id=$1 AND r.command_id=$2
         AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
        params![value.id.to_string(), value.command_id.to_string()],
    )?
    .pop();
    let Some(mut ticket) = ticket else {
        return Ok(false);
    };
    if value.state != QuestionState::Pending
        || ticket.draft
        || ticket.execution_command.is_some()
        || ticket.requested_session.is_some()
        || !matches!(
            ticket.status.lifecycle(),
            TicketState::Backlog | TicketState::Ready
        )
    {
        return Err(StoreError::WorkConflict);
    }
    let answer = super::questions::clarification_text(body)?;
    let prompt = ticket.prompt.as_mut().ok_or(StoreError::WorkConflict)?;
    *prompt = embedded_prompt!(
        "orchestrator/routing-answer.md",
        prompt = prompt,
        answer = answer,
        question = value.external.payload["fields"][0]["title"]
            .as_str()
            .unwrap_or(embedded_prompt!("orchestrator/routing-default-question.md"))
    );
    ticket.description.clone_from(prompt);
    ticket.routing_note = "Rückfrage beantwortet — wartet auf Orchestrator".into();
    super::scheduler::save_ticket(tx, &mut ticket)?;
    tx.execute(
        "DELETE FROM task_routing WHERE ticket_id=$1",
        [ticket.id.to_string()],
    )?;
    value.answer = Some(body.answer.clone());
    value.answer_request = Some(body.request_id);
    value.state = QuestionState::Answered;
    super::questions::save(tx, value)?;
    Ok(true)
}
fn candidates(tx: &Transaction<'_>, project: ProjectId) -> Result<Vec<RunnerCommand>> {
    // Two set-based metadata reads replace two queries for every historical
    // stream. Exclude retired/moved workspaces before fetching execution bodies.
    let published = super::work::published_worktrees(tx, project)?
        .into_iter()
        .collect::<Vec<_>>();
    let changed = changed_locations(tx, project)?
        .into_iter()
        .map(|(stream, root)| format!("{stream}/{root}"))
        .collect::<Vec<_>>();
    super::command_storage::select(
        tx,
        "SELECT c.id FROM commands c
         JOIN streams s ON s.id=c.stream_id
         LEFT JOIN command_agents ca ON ca.command_id=c.id
         WHERE s.project_id=$1 AND c.kind='run_agent' AND NOT COALESCE(ca.read_only,false)
           AND c.rowid=(SELECT MAX(c2.rowid) FROM commands c2
               LEFT JOIN command_agents ca2 ON ca2.command_id=c2.id
               LEFT JOIN command_results cr2 ON cr2.command_id=c2.id
               WHERE c2.stream_id=c.stream_id AND c2.kind='run_agent'
                 AND NOT ((COALESCE(ca2.role,'')=$2 OR COALESCE(ca2.direct_merge_prompt,false))
                     AND c2.state='succeeded' AND COALESCE(cr2.publication_confirmed_prefix,false)))
           AND NOT (c.stream_id=ANY($3::text[]))
           AND NOT ((c.stream_id || '/' || COALESCE(ca.continuation_root,c.id))=ANY($4::text[]))
         ORDER BY c.rowid DESC NULLS LAST",
        params![
            project.to_string(),
            APPROVED_PUBLICATION_ROLE,
            published,
            changed
        ],
    )
}

fn changed_locations(
    tx: &Transaction<'_>,
    project: ProjectId,
) -> Result<std::collections::BTreeSet<(StreamId, CommandId)>> {
    let mut statement = tx.prepare(&super::structured_storage::archive_header_query(
        "SELECT DISTINCT c.stream_id,COALESCE(ca.continuation_root,c.id)
        FROM archive_messages a
        JOIN commands c ON c.id=a.command_id
        LEFT JOIN command_agents ca ON ca.command_id=c.id
        JOIN streams s ON s.id=c.stream_id
        WHERE s.project_id=$1 AND a.location_switched",
    ))?;
    let mut changed = std::collections::BTreeSet::new();
    for row in statement.query_map([project.to_string()], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        let (stream, root) = row?;
        changed.insert((
            stream.parse().map_err(|_| StoreError::Internal)?,
            root.parse().map_err(|_| StoreError::Internal)?,
        ));
    }
    Ok(changed)
}

// An OpenCode location switch does not update Factory's pinned workspace.
// Until the runner can attest a new binding, keep that session out of routing.
#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/routing/support/session_location_changed.rs"
));

#[cfg(test)]
#[path = "../../tests/unit/store/routing/native_archive_tests.rs"]
mod native_archive_tests;

fn cannot_continue(command: &RunnerCommand) -> bool {
    command.agent_spec.as_ref().is_some_and(|spec| {
        matches!(spec.role.as_str(), MERGER_ROLE | APPROVED_PUBLICATION_ROLE)
            || factory_protocol::directs::is_manual_role(&spec.role)
    }) || command_publication_blocked(command)
        || (command.state == CommandState::Failed
            && !matches!(&command.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Interrupted))
}

pub(super) fn route(tx: &Transaction<'_>, t: &mut Ticket) -> Result<Route> {
    let restart: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM events e
        WHERE e.aggregate_id=$1 AND e.kind='task.workspace_requeued'
        AND NOT EXISTS(SELECT 1 FROM events n WHERE n.aggregate_id=e.aggregate_id
            AND n.kind IN ('scheduler.started','intent.action') AND n.sequence>e.sequence))",
        [t.id.to_string()],
        |row| row.get(0),
    )?;
    if restart {
        return Ok(Route::New);
    }
    let explicit = super::manual_sessions::pending_discussion_action(tx, t.id)?;
    if explicit.as_deref() == Some("implementation.restart") {
        t.status = TicketState::ImplementationQueued;
        return Ok(Route::New);
    }
    if explicit.as_deref() == Some("discussion.restart") {
        t.status = TicketState::DiscussionQueued;
        note(tx, t, DISCUSSION_OPEN_NOTE)?;
        return Ok(Route::Discussion);
    }
    if explicit.as_deref() == Some("discussion.implement") {
        t.status = TicketState::ImplementationQueued;
        note(tx, t, IMPLEMENT_DISCUSSION)?;
        return Ok(Route::New);
    }
    Ok(initial_route(
        t.requested_session,
        t.session_prompt_request.is_some(),
    ))
}

// Ordinary intents never inherit another intent's conversation. Only the
// explicit session-prompt flow may continue an existing native session.
fn initial_route(requested: Option<CommandId>, session_prompt: bool) -> Route {
    match requested.filter(|_| session_prompt) {
        Some(root) => Route::Session(root),
        None => Route::New,
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/routing/support/stateless_new_intents_are_fresh_unless_explicitly_submitted_to_a_session.rs"));

/// Naming is Factory control-plane metadata, not an implementation admission
/// gate. Failures stay in history; no Runner or project checkout is required.
pub(super) fn advance_queued_titles(tx: &Transaction<'_>, p: &SchedulerPolicy) -> Result<()> {
    let now = super::super::unix_ms();
    let candidates=super::relational::select_tickets(tx,"SELECT t.id FROM tickets t WHERE t.project_id=$1
        AND t.prompt IS NOT NULL AND t.intent_title IS NULL
        AND (t.status<>'done' OR NOT EXISTS(SELECT 1 FROM direct_result_intents d WHERE d.ticket_id=t.id))
        AND (NOT t.draft OR t.title_input_event IS NOT NULL)
        AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
        AND (t.draft OR NOT EXISTS(SELECT 1 FROM task_edits e WHERE e.ticket_id=t.id AND e.expires_ms>$2))
        ORDER BY t.rowid",params![p.project_id.to_string(),now])?;
    for mut ticket in candidates {
        tx.execute_batch("SAVEPOINT intent_title")?;
        if title_needs_rollback(evaluate(tx, p, &mut ticket, None, Vec::new(), true))? {
            tx.execute_batch("ROLLBACK TO intent_title")?;
        }
        tx.execute_batch("RELEASE intent_title")?;
    }
    Ok(())
}

pub(super) fn title_input_event(db: &Connection, id: TicketId) -> Result<Option<u64>> {
    Ok(db.query_row(
        "SELECT title_input_event FROM tickets WHERE id=$1",
        [id.to_string()],
        |r| r.get(0),
    )?)
}

pub(super) fn saved_title_input(db: &Connection, sequence: u64) -> Result<Ticket> {
    let value = super::structured_storage::event_payloads_by_sequences(db, &[sequence])?
        .remove(&sequence)
        .ok_or(StoreError::Internal)?;
    Ok(serde_json::from_value(value)?)
}

pub(super) fn assigned_git(tx: &Transaction<'_>, id: TicketId) -> Result<Option<TargetGitPlan>> {
    Ok(
        match super::workflow_storage::load_routing_evaluation(tx, id, false)?
            .and_then(|e| e.decision)
        {
            Some(Decision::TargetGit {
                git,
                worktree_prompt: Some(_),
                ..
            }) => Some(git),
            _ => None,
        },
    )
}

pub(super) fn continue_task(
    tx: &Transaction<'_>,
    t: &mut Ticket,
    root: CommandId,
    prompt: &str,
) -> Result<Option<RunnerId>> {
    let all = candidates(tx, t.project_id)?;
    let Some(previous) = all.iter().find(|c| c.session_root() == root) else {
        unusable_session(tx, t, root)?;
        return Ok(None);
    };
    let owner = super::work::stream(tx, previous.stream_id)?;
    if owner.ticket_ids.as_slice() != [t.id] {
        // A pre-upgrade queued prompt is already a separate Intent. Keep its
        // input, but do not append it to another Intent's native history.
        t.requested_session = None;
        t.session_prompt_request = None;
        t.status = TicketState::Ready;
        note(tx, t, "")?;
        return Ok(None);
    }
    if retired_session(tx, root, owner.id)? || cannot_continue(previous) {
        unusable_session(tx, t, root)?;
        return Ok(None);
    }
    if super::models::ticket_requires_local(tx, t)?
        && !super::models::claude_ticket_ready(tx, t, owner.runner_id)?
    {
        t.status = TicketState::WaitingSession;
        note(
            tx,
            t,
            "Wartet auf den für Claude Agent ausgewählten Runner und die benötigten Modelle.",
        )?;
        return Ok(None);
    }
    if previous.state != CommandState::Succeeded
        && !(previous.state == CommandState::Failed
            && matches!(&previous.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Interrupted))
    {
        note(
            tx,
            t,
            "Wartet auf erfolgreichen Abschluss der ausgewaehlten Session",
        )?;
        return Ok(None);
    }
    let busy:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted'))",[owner.id.to_string()],|r|r.get(0))?;
    if busy {
        return Ok(None);
    }
    tx.execute_batch("SAVEPOINT routed_continue")?;
    let pins = super::models::ticket(tx, t.id)?;
    let repo_skills = super::skills::for_ticket(tx, t.id, t.project_id)?;
    let local_mcps = super::mcp::for_ticket(tx, t.id, t.project_id)?;
    match Store::enqueue_with_pins(
        tx,
        owner.id,
        &EnqueueCommand {
            request_id: RequestId::new(),
            expected_revision: owner.revision,
            kind: CommandKind::RunAgent,
            prompt: Some(prompt.into()),
        },
        Some(previous.id),
        "",
        pins.as_ref().and_then(|m| m.implementer.as_ref()),
        Some((&repo_skills, &local_mcps)),
        None,
        t.session_prompt_request.is_some(),
        Some(&t.key),
    ) {
        Ok(mut c) => {
            super::validation::defer_publication(tx, &mut c)?;
            c.agent_spec.as_mut().ok_or(StoreError::Internal)?.images = t.images.clone();
            c.agent_spec.as_mut().ok_or(StoreError::Internal)?.files = t.files.clone();
            super::work::save_command(tx, &c, "pending")?;
            let prepare:String=tx.query_row("SELECT id FROM commands WHERE stream_id=$1 AND state='succeeded' AND kind='prepare_workspace' ORDER BY rowid DESC NULLS LAST LIMIT 1",[owner.id.to_string()],|r|r.get(0))?;
            tx.execute("INSERT INTO scheduler_runs(ticket_id,stream_id,prepare_id,prompt,agent_id) VALUES($1,$2,$3,$4,$5)
                ON CONFLICT(ticket_id) DO UPDATE SET stream_id=excluded.stream_id,prepare_id=excluded.prepare_id,
                    prompt=excluded.prompt,agent_id=excluded.agent_id",params![t.id.to_string(),owner.id.to_string(),prepare,prompt,c.id.to_string()])?;
            t.execution_command = Some(c.id);
            t.status = TicketState::ImplementationStarting;
            note(tx, t, "Prompt an ausgewaehlte Session uebergeben")?;
            tx.execute_batch("RELEASE routed_continue")?;
            Ok(Some(owner.runner_id))
        }
        Err(StoreError::Invalid(reason)) if super::token_budgets::budget_reason(reason) => {
            tx.execute_batch("ROLLBACK TO routed_continue; RELEASE routed_continue")?;
            t.status = TicketState::TokenLimit;
            note(tx, t, reason)?;
            Ok(None)
        }
        Err(StoreError::WorkConflict | StoreError::Invalid(_)) => {
            tx.execute_batch("ROLLBACK TO routed_continue; RELEASE routed_continue")?;
            note(tx,t,"Session wartet auf Abschluss/Archiv oder ist nicht mehr kompatibel bzw. geschlossen")?;
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

fn retired_session(tx: &Transaction<'_>, root: CommandId, stream: StreamId) -> Result<bool> {
    Ok(super::sessions::closed(tx, root)? || super::draft_resets::retired(tx, stream)?
        || super::work::published_worktree(tx, stream)?
        || tx.query_row("SELECT EXISTS(SELECT 1 FROM runtime_terminations WHERE stream_id=$1 AND state='stopped')",
            [stream.to_string()], |row| row.get(0))?)
}

fn unusable_session(tx: &Transaction<'_>, ticket: &mut Ticket, root: CommandId) -> Result<()> {
    if ticket.requested_session == Some(root) {
        ticket.status = TicketState::WaitingSession;
        let reason = "Die gewählte Session kann nicht mehr fortgesetzt werden. Der Orchestrator kann eine andere Session wählen.";
        note(tx, ticket, reason)?;
        super::desktop::report_intent_problem(
            tx,
            ticket,
            reason,
            Some(IntentSolution::ReassignSession),
        )
    } else {
        if let Some(mut evaluation) =
            super::workflow_storage::load_routing_evaluation(tx, ticket.id, false)?
        {
            evaluation.decision = Some(Decision::New {
                reason: "Previous session is no longer reusable".into(),
            });
            save(tx, ticket.id, &evaluation)?;
        }
        note(tx, ticket, "Orchestrator wechselt auf eine neue Session.")
    }
}

mod evaluation;
use evaluation::*;

fn title_needs_rollback(result: Result<Route>) -> Result<bool> {
    match result {
        Ok(_) => Ok(false),
        Err(
            StoreError::WorkConflict | StoreError::Invalid(_) | StoreError::RevisionConflict(_),
        ) => Ok(true),
        Err(error) => Err(error),
    }
}
