use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Decision {
    Discussion { reason: String },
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
struct Evaluation {
    candidates: Vec<CommandId>,
    input: String,
    context: String,
    command: CommandId,
    decision: Option<Decision>,
    resolved: bool,
    after_ms: u64,
    attempts: u32,
    #[serde(default)]
    question_id: Option<QuestionId>,
}
pub(super) enum Route {
    Discussion,
    New,
    Session(CommandId),
    TargetGit { worktree_prompt: Option<String>, git: TargetGitPlan },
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
    let title = title.split_whitespace().take(5).collect::<Vec<_>>().join(" ");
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

fn save_title(tx: &Transaction<'_>, ticket: &mut Ticket, title: String) -> Result<()> {
    if ticket.intent_title.is_none() {
        ticket.intent_title = Some(title);
        super::scheduler::save_ticket(tx, ticket)?;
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
    let text = text.strip_prefix("\"intent_title\"")?.trim_start().strip_prefix(':')?.trim_start();
    // Parse only the first value: the rest of the routing response may not exist yet.
    let prefix = clip(text, 1024);
    let mut values = serde_json::Deserializer::from_str(&prefix).into_iter::<String>();
    let title = values.next()?.ok()?;
    if !prefix[values.byte_offset()..].trim_start().starts_with([',', '}']) {
        return None;
    }
    intent_title(&title)
}

pub(super) fn save_streamed_title(
    tx: &Transaction<'_>, command: &RunnerCommand, messages: &[serde_json::Value],
) -> Result<()> {
    if command.state != CommandState::Accepted || !command.agent_spec.as_ref()
        .is_some_and(|spec| spec.read_only && spec.role == "orchestrator" && spec.continuation.is_none())
    {
        return Ok(());
    }
    let Some(title) = messages.iter().filter(|message| message["type"] == "assistant")
        .filter_map(|message| message["content"].as_array())
        .filter_map(|parts| parts.iter().find(|part| part["type"] == "text"))
        .filter_map(|part| part["text"].as_str())
        .find_map(streamed_title)
    else { return Ok(()); };
    // Match the current routing attempt, not merely a historical command that
    // once saw this intent. Ordinary routing also locks the intent against edits.
    let raw: Option<String> = tx.query_row(
        "SELECT t.data FROM intent_input_commands i JOIN task_routing r ON r.ticket_id=i.ticket_id
         JOIN tickets t ON t.id=i.ticket_id JOIN active_projects p ON p.id=t.project_id
         WHERE i.command_id=$1 AND r.data::jsonb ->> 'command'=$1
           AND t.data::jsonb ->> 'intent_title' IS NULL
           AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
        [command.id.to_string()], |row| row.get(0),
    ).optional()?;
    if let Some(raw) = raw {
        let mut ticket = serde_json::from_str(&raw)?;
        save_title(tx, &mut ticket, title)?;
    }
    Ok(())
}

fn project_path_access_denied(error: &str) -> bool {
    // Older runners report these failures as text. Match the operation and
    // OS code, not the localized message or the user-controlled path.
    error.split_once("; path:").is_some_and(|(reason, _)| {
        reason.starts_with("Cannot create project parent folder on the runner:")
            && (reason.ends_with("(os error 13)") || reason.ends_with("(os error 5)"))
    })
}

pub(super) fn note(tx: &Transaction<'_>, t: &mut Ticket, text: &str) -> Result<()> {
    let text = clip(text, 1024);
    if t.routing_note == text {
        return Ok(());
    }
    t.routing_note = text;
    t.revision.0 += 1;
    t.updated_unix_ms = super::super::unix_ms();
    tx.execute(
        "UPDATE tickets SET revision=$1,data=$2 WHERE id=$3",
        params![t.revision.0, serde_json::to_string(t)?, t.id.to_string()],
    )?;
    event(tx, "task.routing", t.id.to_string(), t)
}
fn save(tx: &Transaction<'_>, id: TicketId, e: &Evaluation) -> Result<()> {
    super::input_purges::remember(tx, id, e.command)?;
    tx.execute("INSERT INTO task_routing(ticket_id,data) VALUES($1,$2) ON CONFLICT(ticket_id) DO UPDATE SET data=excluded.data",params![id.to_string(),serde_json::to_string(e)?])?;
    Ok(())
}

fn save_evaluation(tx: &Transaction<'_>, id: TicketId, e: &Evaluation, title_only: bool) -> Result<()> {
    if !title_only { return save(tx, id, e); }
    super::input_purges::remember(tx, id, e.command)?;
    tx.execute("INSERT INTO task_title_runs(ticket_id,data) VALUES($1,$2) ON CONFLICT(ticket_id) DO UPDATE SET data=excluded.data",
        params![id.to_string(), serde_json::to_string(e)?])?;
    Ok(())
}

pub(super) fn close_clarification(tx: &Transaction<'_>, ticket: TicketId) -> Result<()> {
    let raw: Option<String> = tx.query_row("SELECT data FROM task_routing WHERE ticket_id=$1",
        [ticket.to_string()], |r| r.get(0)).optional()?;
    if let Some(id) = raw.map(|s| serde_json::from_str::<Evaluation>(&s)).transpose()?.and_then(|e| e.question_id) {
        let mut question = super::questions::load(tx, id)?;
        if question.state == QuestionState::Pending {
            question.state = QuestionState::Unknown;
            super::questions::save(tx, &mut question)?;
        }
        tx.execute("DELETE FROM task_routing WHERE ticket_id=$1", [ticket.to_string()])?;
    }
    Ok(())
}

pub(super) fn answer_clarification(
    tx: &Transaction<'_>, value: &mut Question, body: &AnswerQuestion,
) -> Result<bool> {
    let raw: Option<String> = tx.query_row(
        "SELECT t.data FROM task_routing r JOIN tickets t ON t.id=r.ticket_id
         JOIN active_projects p ON p.id=t.project_id
         WHERE ((r.data)::jsonb #>> ARRAY['question_id'])=$1 AND ((r.data)::jsonb #>> ARRAY['command'])=$2
         AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
        params![value.id.to_string(), value.command_id.to_string()], |r| r.get(0),
    ).optional()?;
    let Some(raw) = raw else { return Ok(false); };
    let mut ticket: Ticket = serde_json::from_str(&raw)?;
    if value.state != QuestionState::Pending || ticket.draft || ticket.execution_command.is_some()
        || ticket.requested_session.is_some()
        || !matches!(ticket.status, TicketState::Backlog | TicketState::Ready)
    {
        return Err(StoreError::WorkConflict);
    }
    let answer = super::questions::clarification_text(body)?;
    let prompt = ticket.prompt.as_mut().ok_or(StoreError::WorkConflict)?;
    *prompt = embedded_prompt!("orchestrator/routing-answer.md", prompt = prompt, answer = answer,
        question = value.external.payload["fields"][0]["title"].as_str()
            .unwrap_or(embedded_prompt!("orchestrator/routing-default-question.md")));
    ticket.description.clone_from(prompt);
    ticket.routing_note = "Rückfrage beantwortet — wartet auf Orchestrator".into();
    super::scheduler::save_ticket(tx, &mut ticket)?;
    tx.execute("DELETE FROM task_routing WHERE ticket_id=$1", [ticket.id.to_string()])?;
    value.answer = Some(body.answer.clone());
    value.answer_request = Some(body.request_id);
    value.state = QuestionState::Answered;
    super::questions::save(tx, value)?;
    Ok(true)
}
fn candidates(tx: &Transaction<'_>, project: ProjectId) -> Result<Vec<RunnerCommand>> {
    let mut stmt=tx.prepare("SELECT c.data FROM commands c JOIN streams s ON s.id=c.stream_id WHERE s.project_id=$1 AND ((c.data)::jsonb #>> ARRAY['kind'])='run_agent' AND COALESCE((((c.data)::jsonb #>> ARRAY['agent_spec','read_only'])::boolean::integer),0)=0 AND c.rowid=(SELECT MAX(c2.rowid) FROM commands c2 WHERE c2.stream_id=c.stream_id AND ((c2.data)::jsonb #>> ARRAY['kind'])='run_agent'
        AND NOT ((COALESCE(((c2.data)::jsonb #>> ARRAY['agent_spec','role']),'')=$2
            OR COALESCE(strpos(((c2.data)::jsonb #>> ARRAY['agent_spec','prompt']),$4),0)=1) AND c2.state='succeeded'
                 AND COALESCE(strpos(((c2.data)::jsonb #>> ARRAY['result','agent','summary']),$3),0)=1)) ORDER BY c.rowid DESC NULLS LAST")?;
    let rows = stmt.query_map(params![project.to_string(), APPROVED_PUBLICATION_ROLE, PUBLICATION_CONFIRMED_PREFIX, DIRECT_MERGE_PREFIX], |r| r.get::<_, String>(0))?;
    let mut result = Vec::new();
    for row in rows {
        let command: RunnerCommand = serde_json::from_str(&row?)?;
        if !super::work::published_worktree(tx, command.stream_id)?
            && !session_location_changed(tx, &command)?
        {
            result.push(command);
        }
    }
    Ok(result)
}

// An OpenCode location switch does not update Factory's pinned workspace.
// Until the runner can attest a new binding, keep that session out of routing.
fn session_location_changed(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<bool> {
    let root = command.session_root().to_string();
    // Native tool output can contain JSON-escaped NULs. PostgreSQL jsonb rejects
    // those even when extracting an unrelated field. Filter via the small,
    // write-time usage projection, then parse only actual location events in Rust.
    let mut statement = tx.prepare(
        "SELECT a.data FROM commands c JOIN archive_messages a ON a.command_id=c.id
            JOIN archive_message_usage m ON m.sequence=a.sequence
            WHERE c.stream_id=$1
              AND COALESCE(((c.data)::jsonb #>> ARRAY['agent_spec','continuation','root_command_id']),c.id)=$2
              AND m.data->>'type'='location-switched'")?;
    for raw in statement.query_map(params![command.stream_id.to_string(), root], |row| row.get::<_, String>(0))? {
        let value: serde_json::Value = serde_json::from_str(&raw?)?;
        let previous = value.pointer("/previous/location/directory").filter(|value| !value.is_null());
        if previous.is_some() && value.pointer("/location/directory") != previous {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod native_archive_tests {
    use super::*;

    #[test]
    fn location_routing_preserves_native_nuls_and_detects_real_location_changes() {
        let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
        let mut db = store.0.get().unwrap();
        let tx = db.transaction().unwrap();
        tx.execute_batch("SET CONSTRAINTS ALL DEFERRED").unwrap();
        let command = RunnerCommand {
            id: CommandId::new(), stream_id: StreamId::new(), runner_id: RunnerId::new(),
            intent_key: None, ownership_epoch: 1, kind: CommandKind::RunAgent,
            state: CommandState::Succeeded, result: None, workspace_spec: None,
            agent_spec: None, agent_progress: None, created_unix_ms: 1,
        };
        tx.execute("INSERT INTO commands(id,stream_id,runner_id,state,data) VALUES($1,$2,$3,'succeeded',$4)",
            params![command.id.to_string(), command.stream_id.to_string(), command.runner_id.to_string(),
                serde_json::to_string(&command).unwrap()]).unwrap();
        for (index, (message, changed)) in [
            (serde_json::json!({"type":"assistant","content":[{"text":"U\u{0000}T\u{0000}F\u{0000}"}]}), false),
            (serde_json::json!({"type":"location-switched","previous":{"location":{"directory":"C:\\work"}},
                "location":{"directory":"C:\\work"},"note":"\u{0000}"}), false),
            (serde_json::json!({"type":"location-switched","previous":{"location":{"directory":"C:\\work"}},
                "location":{"directory":"C:\\other"},"note":"\u{0000}"}), true),
        ].into_iter().enumerate() {
            let raw = message.to_string();
            let id = format!("message-{index}");
            tx.execute("INSERT INTO archive_messages(command_id,message_id,fingerprint,sample_revision,captured_unix_ms,data)
                VALUES($1,$2,'test',1,1,$3)", params![command.id.to_string(), id, &raw]).unwrap();
            assert_eq!(session_location_changed(&tx, &command).unwrap(), changed);
            let retained: String = tx.query_row("SELECT data FROM archive_messages WHERE command_id=$1 AND message_id=$2",
                params![command.id.to_string(), id], |row| row.get(0)).unwrap();
            assert_eq!(retained, raw);
        }
    }
}

fn cannot_continue(command: &RunnerCommand) -> bool {
    command.agent_spec.as_ref().is_some_and(|spec|
        matches!(spec.role.as_str(), MERGER_ROLE | APPROVED_PUBLICATION_ROLE) || factory_protocol::directs::is_manual_role(&spec.role))
        || command_publication_blocked(command)
        || (command.state == CommandState::Failed
            && !matches!(&command.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Interrupted))
}

pub(super) fn route(
    tx: &Transaction<'_>, p: &SchedulerPolicy, t: &mut Ticket, seed: Option<&CheckpointImport>,
) -> Result<Route> {
    let restart: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM events e
        WHERE e.aggregate_id=$1 AND e.kind='task.workspace_requeued'
        AND NOT EXISTS(SELECT 1 FROM events n WHERE n.aggregate_id=e.aggregate_id
            AND n.kind IN ('scheduler.started','intent.action') AND n.sequence>e.sequence))",
        [t.id.to_string()], |row| row.get(0))?;
    if restart { return Ok(Route::New); }
    let fresh_retry: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM events e
        WHERE e.aggregate_id=$1 AND e.kind='task.retried' AND (((e.payload)::jsonb #>> ARRAY['fresh_session'])::boolean::integer)=1
        AND NOT EXISTS(SELECT 1 FROM events n WHERE n.aggregate_id=e.aggregate_id
            AND n.kind IN ('scheduler.started','intent.action') AND n.sequence>e.sequence))",
        [t.id.to_string()], |row| row.get(0))?;
    let explicit = super::manual_sessions::pending_discussion_action(tx, t.id)?;
    if explicit.as_deref() == Some("discussion.restart") {
        note(tx, t, DISCUSSION_OPEN_NOTE)?;
        return Ok(Route::Discussion);
    }
    if explicit.as_deref() == Some("discussion.implement") {
        note(tx, t, IMPLEMENT_DISCUSSION)?;
        return Ok(Route::New);
    }
    if let Some(root) = t.requested_session {
        return Ok(Route::Session(root));
    }
    // Legacy technical tickets retain their explicit scheduler workflow.
    if t.prompt.is_none() && !fresh_retry {
        return Ok(Route::New);
    }
    let available = if fresh_retry { Vec::new() } else { candidates(tx, t.project_id)? };
    evaluate(tx, p, t, seed, available, false)
}

/// Let ordinary routing supply the title first. If it is skipped, delayed or
/// returns no title, ask separately without changing the execution decision.
pub(super) fn backfill_titles(tx: &Transaction<'_>, p: &SchedulerPolicy) -> Result<()> {
    let now = super::super::unix_ms();
    let mut stmt = tx.prepare("SELECT t.data FROM tickets t WHERE t.project_id=$1
        AND ((t.data)::jsonb #>> ARRAY['prompt']) IS NOT NULL
        AND ((t.data)::jsonb #>> ARRAY['draft']) IS DISTINCT FROM 'true'
        AND ((t.data)::jsonb #>> ARRAY['intent_title']) IS NULL
        AND (NOT $3 OR EXISTS(SELECT 1 FROM task_title_runs r WHERE r.ticket_id=t.id))
        AND (t.data::jsonb ->> 'requested_session' IS NOT NULL OR
             COALESCE(t.data::jsonb ->> 'intent_title_requested_unix_ms',
                      t.data::jsonb ->> 'created_unix_ms')::bigint <= $4)
        AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
        AND NOT EXISTS(SELECT 1 FROM task_edits e WHERE e.ticket_id=t.id AND e.expires_ms>$2)
        ORDER BY t.rowid")?;
    let candidates = stmt.query_map(params![p.project_id.to_string(), now, p.runner_ids.is_empty(), now.saturating_sub(10_000)],
        |row| row.get::<_, String>(0))?.collect::<pg::Result<Vec<_>>>()?;
    for raw in candidates {
        let mut ticket: Ticket = serde_json::from_str(&raw)?;
        tx.execute_batch("SAVEPOINT intent_title")?;
        match evaluate(tx, p, &mut ticket, None, Vec::new(), true) {
            Ok(_) => {},
            Err(StoreError::WorkConflict | StoreError::Invalid(_) | StoreError::RevisionConflict(_)) =>
                tx.execute_batch("ROLLBACK TO intent_title")?,
            Err(error) => return Err(error),
        }
        tx.execute_batch("RELEASE intent_title")?;
    }
    Ok(())
}

fn evaluate(
    tx: &Transaction<'_>, p: &SchedulerPolicy, t: &mut Ticket, seed: Option<&CheckpointImport>,
    available: Vec<RunnerCommand>, title_only: bool,
) -> Result<Route> {
    let note = |tx: &Transaction<'_>, t: &mut Ticket, text: &str| {
        if title_only { Ok(()) } else { note(tx, t, text) }
    };
    let project_data: String = tx.query_row(
        "SELECT data FROM active_projects WHERE id=$1",
        [t.project_id.to_string()],
        |r| r.get(0),
    )?;
    let project: Project = serde_json::from_str(&project_data)?;
    let pins = super::models::ticket(tx, t.id)?;
    let repo_skills = super::skills::for_ticket(tx, t.id, t.project_id)?;
    let local_mcps = super::mcp::for_ticket(tx, t.id, t.project_id)?;
    let mut implementer_profile = project.profile.clone();
    if let Some(model) = pins.as_ref().and_then(|m| m.implementer.as_ref()).filter(|_| !title_only) {
        match super::models::require_available(tx, model) {
            Err(StoreError::Invalid(reason)) => {
                note(tx, t, reason)?;
                return Ok(Route::Pending);
            }
            result => result?,
        }
        super::models::apply(&mut implementer_profile, model);
    }
    let title_model = if title_only && pins.as_ref().is_none_or(|m| m.orchestrator.is_none()) {
        super::models::role_selection(tx, t.project_id, "orchestrator")?
    } else { None };
    let orchestrator = pins.as_ref().and_then(|m| m.orchestrator.as_ref()).or(title_model.as_ref());
    if let Some(model) = orchestrator {
        match super::models::require_available(tx, model) {
            Err(StoreError::Invalid(reason)) => {
                note(tx, t, reason)?;
                return Ok(Route::Pending);
            }
            result => result?,
        }
    }
    let mut catalog = Vec::new();
    let mut offered = Vec::new();
    for c in available.iter().filter(|c| !cannot_continue(c)).take(16) {
        if c.agent_spec
            .as_ref()
            .is_none_or(|a| a.profile != implementer_profile || !repo_skills.matches(a) || !local_mcps.matches(a))
        {
            continue;
        }
        let owner = super::work::stream(tx, c.stream_id)?;
        if super::manual_sessions::held(tx, owner.id)? || super::validation::awaiting(tx, owner.id)? {
            continue;
        }
        if !super::mcp::runner_ready(tx, owner.runner_id, &local_mcps)? {
            continue;
        }
        if super::sessions::closed(tx, c.session_root())?
            || super::termination::load(tx, c.id)?.is_some()
        {
            continue;
        }
        let knowledge = Store::select_knowledge(
            tx,
            t.project_id,
            &owner.ticket_ids,
            Some(&owner.branch),
            4096,
        )?;
        let knowledge = knowledge
            .notes
            .iter()
            .take(2)
            .map(|n| serde_json::json!({"note_id":n.id,"content_prefix":clip(&n.content,350)}))
            .collect::<Vec<_>>();
        let summary = c
            .agent_progress
            .as_ref()
            .map(|a| a.summary.as_str())
            .or(match &c.result {
                Some(CommandOutput::Agent { agent }) => Some(agent.summary.as_str()),
                _ => None,
            })
            .unwrap_or("");
        catalog.push(serde_json::json!({"session_id":c.session_root(),"state":c.state,"goal":clip(&owner.goal,180),"summary":clip(summary,300),"scoped_knowledge":knowledge}));
        if serde_json::to_vec(&catalog)?.len() > 6000 {
            catalog.pop();
            break;
        }
        offered.push(c.session_root());
    }
    let evidence = (&t.prompt, &t.description, &t.images, &t.files, &implementer_profile);
    let serialized = match (orchestrator, repo_skills.repo.as_ref()) {
        (Some(model), Some(skills)) => serde_json::to_vec(&(evidence, model, skills))?,
        (None, Some(skills)) => serde_json::to_vec(&(evidence, skills))?,
        (Some(model), None) => serde_json::to_vec(&(evidence, model))?,
        (None, None) => serde_json::to_vec(&evidence)?,
    };
    let input = if local_mcps.is_empty() && repo_skills.factory.is_empty() {
        format!("{:x}", Sha256::digest(serialized))
    } else if repo_skills.factory.is_empty() {
        format!("{:x}", Sha256::digest(serde_json::to_vec(&(serialized, &local_mcps))?))
    } else {
        format!("{:x}", Sha256::digest(serde_json::to_vec(&(serialized, &local_mcps, &repo_skills.factory))?))
    };
    // Give already waiting intents one evaluation under the new discard policy.
    let input = if title_only {
        format!("title-only:{}:{input}", t.intent_title_requested_unix_ms.unwrap_or_default())
    } else { format!("routing-v2:{input}") };
    let context = serde_json::to_string(&(&catalog, p.max_parallel))?;
    let now = super::super::unix_ms();
    let table = if title_only { "task_title_runs" } else { "task_routing" };
    let raw: Option<String> = tx
        .query_row(
            &format!("SELECT data FROM {table} WHERE ticket_id=$1"),
            [t.id.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    let mut previous = raw
        .map(|s| serde_json::from_str::<Evaluation>(&s))
        .transpose()?;
    if previous.as_ref().is_some_and(|e| e.input != input) {
        if !title_only { close_clarification(tx, t.id)?; }
        previous = None;
    }
    let mut failed_workspace = None;
    if let Some(e) = &mut previous {
        let data: String = tx.query_row(
            "SELECT data FROM commands WHERE id=$1",
            [e.command.to_string()],
            |r| r.get(0),
        )?;
        let c: RunnerCommand = serde_json::from_str(&data)?;
        failed_workspace = matches!(&c.result, Some(CommandOutput::Agent { agent })
            if workspace_identity_failure(&agent.summary)).then_some(c.stream_id);
        if matches!(c.state, CommandState::Pending | CommandState::Accepted) {
            return Ok(Route::Pending);
        }
        if !e.resolved {
            if let Some(CommandOutput::Agent { agent }) = &c.result {
                if agent.phase == AgentPhase::Succeeded {
                    if let Some(mut result) = response_object(&agent.summary) {
                        if let Some(title) = result.remove("intent_title").as_ref()
                            .and_then(serde_json::Value::as_str).and_then(intent_title)
                        {
                            save_title(tx, t, title)?;
                        }
                        if !title_only {
                            e.decision = serde_json::from_value(serde_json::Value::Object(result)).ok();
                        }
                    }
                }
            }
            e.resolved = true;
            e.after_ms = now + 15_000;
            save_evaluation(tx, t.id, e, title_only)?;
            event(
                tx,
                if title_only { "orchestrator.title_result" } else { "orchestrator.decision" },
                t.id.to_string(),
                &serde_json::json!({"command_id":e.command,"decision":e.decision}),
            )?;
        }
        if title_only && t.intent_title.is_some() { return Ok(Route::Pending); }
        match &e.decision {
            _ if title_only => {},
            Some(Decision::Session { session_id, .. })
                if e.candidates.contains(session_id) && available.iter()
                    .find(|c| c.session_root() == *session_id).is_none_or(cannot_continue) =>
            {
                e.decision = Some(Decision::New { reason: "Die bisherige Session kann nicht fortgesetzt werden.".into() });
                save(tx, t.id, e)?;
                note(tx, t, "Orchestrator wechselt auf eine neue Session.")?;
                return Ok(Route::New);
            }
            Some(Decision::Discussion { .. }) => {
                note(tx, t, DISCUSSION_OPEN_NOTE)?;
                return Ok(Route::Discussion);
            }
            Some(Decision::New { reason }) => {
                note(tx, t, &format!("Orchestrator: neue Session. {reason}"))?;
                return Ok(Route::New);
            }
            Some(Decision::Session { session_id, reason })
                if e.candidates.contains(session_id) && offered.contains(session_id) =>
            {
                note(
                    tx,
                    t,
                    &format!("Orchestrator: vorhandene Session. {reason}"),
                )?;
                return Ok(Route::Session(*session_id));
            }
            Some(Decision::Wait { .. }) => {
                // Older prompts/results created a controller-owned clarification.
                // Retire that form and give the original intent to an Implementer,
                // who can ask the user in the ordinary work session.
                close_clarification(tx, t.id)?;
                e.question_id = None;
                e.decision = Some(Decision::New {
                    reason: "Rückfragen zum Auftrag klärt der Implementer in seiner Session.".into(),
                });
                save(tx, t.id, e)?;
                note(tx, t, "Orchestrator: Übergabe an Implementer; Rückfragen erfolgen in dessen Session.")?;
                return Ok(Route::New);
            }
            Some(Decision::Defer { reason }) => {
                note(tx, t, &format!("Orchestrator wartet: {reason}"))?;
                return Ok(Route::Pending);
            }
            Some(Decision::Discard { reason }) if !reason.trim().is_empty()
                && reason.len() <= 768 && !reason.chars().any(char::is_control) =>
            {
                // Called only for unassigned queued intents. Cancellation retains
                // the original contents and history without starting a worker.
                t.status = TicketState::Cancelled;
                t.routing_note.clear(); // Persist the status even if the same reason was recorded before.
                note(tx, t, &format!("Orchestrator: Intent verworfen. {reason}"))?;
                return Ok(Route::Pending);
            }
            Some(Decision::TargetGit { worktree_prompt, git, .. })
                if git.valid() && !git.resume && worktree_prompt.as_ref().is_none_or(|prompt|
                    !prompt.trim().is_empty()
                        && !prompt.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))) =>
            {
                return Ok(Route::TargetGit { worktree_prompt: worktree_prompt.clone(), git: git.clone() });
            }
            Some(Decision::TargetGit { worktree_prompt, git, .. })
                if git.valid() && worktree_prompt.as_ref().is_none_or(|prompt|
                    !prompt.trim().is_empty() && prompt.len() <= 15900
                        && !prompt.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))) =>
            {
                return Ok(Route::TargetGit { worktree_prompt: worktree_prompt.clone(), git: git.clone() });
            }
            _ => {
                let reason = if failed_workspace.is_some() {
                    "Orchestrator: Arbeitsbereich konnte nicht geprüft werden. Neuer Arbeitsbereich wird vorbereitet."
                } else if c.state == CommandState::Failed {
                    "Orchestrator: Lauf fehlgeschlagen; wird erneut versucht. Details im Runner-Log."
                } else {
                    "Orchestrator: Ungültige Entscheidung; wird erneut angefragt."
                };
                note(tx, t, reason)?;
            }
        }
        if now < e.after_ms {
            return Ok(Route::Pending);
        }
    }
    if title_only && p.runner_ids.is_empty() { return Ok(Route::Pending); }
    let controller: Option<String> = tx
        .query_row(
            "SELECT stream_id FROM orchestrators WHERE project_id=$1",
            [t.project_id.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    let controller = controller
        .map(|id| super::work::stream(tx, id.parse().map_err(|_| StoreError::Internal)?))
        .transpose()?;
    if let Some(owner) = controller.as_ref().filter(|owner| Some(owner.id) == failed_workspace) {
        let busy: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted'))",
            [owner.id.to_string()], |row| row.get(0),
        )?;
        if busy {
            return Ok(Route::Pending);
        }
    }
    let owner = if let Some(owner) = controller.filter(|owner|
        p.runner_ids.contains(&owner.runner_id) && (title_only || owner.checkpoint.as_ref() == seed)
        && Some(owner.id) != failed_workspace
    ) {
        owner
    } else {
        let runner = *p.runner_ids.first().ok_or(StoreError::WorkConflict)?;
        let mut owner = Store::create_stream_in(
            tx,
            &CreateStream {
                request_id: RequestId::new(),
                project_id: t.project_id,
                runner_id: runner,
                goal: "Orchestrator".into(),
                ticket_ids: vec![],
            },
        )?;
        super::checkpoints::seed_stream(tx, &mut owner, seed)?;
        tx.execute(
            "INSERT INTO orchestrators(project_id,stream_id) VALUES($1,$2)
             ON CONFLICT(project_id) DO UPDATE SET stream_id=excluded.stream_id",
            params![t.project_id.to_string(), owner.id.to_string()],
        )?;
        owner
    };
    let busy:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted'))",[owner.id.to_string()],|r|r.get(0))?;
    if !title_only { super::supervisor::ensure_automatic(tx, t.project_id, owner.id)?; }
    if busy {
        note(tx, t, "Wartet auf laufenden Orchestrator")?;
        return Ok(Route::Pending);
    }
    let prepared:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state='succeeded' AND ((data)::jsonb #>> ARRAY['kind'])='prepare_workspace' AND (((data)::jsonb #>> ARRAY['ownership_epoch'])::bigint)=$2)",params![owner.id.to_string(),owner.ownership_epoch],|r|r.get(0))?;
    if !prepared {
        let last: Option<(String, u64, Option<String>)> = tx.query_row(
            "SELECT c.state, COALESCE(
                (SELECT MAX(e.created_unix_ms) FROM events e
                 WHERE e.aggregate_id=c.id AND e.kind='command.updated'),
                (((c.data)::jsonb #>> ARRAY['created_unix_ms'])::bigint)),
                ((c.data)::jsonb #>> ARRAY['result','workspace_error'])
             FROM commands c WHERE c.stream_id=$1
                AND ((c.data)::jsonb #>> ARRAY['kind'])='prepare_workspace'
                AND (((c.data)::jsonb #>> ARRAY['ownership_epoch'])::bigint)=$2
             ORDER BY c.rowid DESC NULLS LAST LIMIT 1",
            params![owner.id.to_string(), owner.ownership_epoch],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).optional()?;
        let path_denied = last.as_ref().is_some_and(|(state, _, error)| state == "failed"
            && error.as_deref().is_some_and(project_path_access_denied));
        let retry = last.as_ref().is_none_or(|(state, finished, _)| {
            let delay = 15_000;
            state == "failed" && now >= finished.saturating_add(delay)
        });
        if retry {
            Store::enqueue_in(
                tx,
                owner.id,
                &EnqueueCommand {
                    request_id: RequestId::new(),
                    expected_revision: owner.revision,
                    kind: CommandKind::PrepareWorkspace,
                    prompt: None,
                },
                None,
                true,
            )?;
        }
        note(
            tx,
            t,
            if retry {
                "Orchestrator wird vorbereitet"
            } else if path_denied {
                "Orchestrator wartet: Runner hat keinen Zugriff auf den Projektpfad"
            } else if last.is_some_and(|(state, _, _)| state == "cancelled") {
                "Orchestrator-Vorbereitung wurde abgebrochen"
            } else {
                "Orchestrator-Vorbereitung fehlgeschlagen; erneuter Versuch folgt automatisch"
            },
        )?;
        return Ok(Route::Pending);
    }
    if orchestrator.is_none() && (project.profile.provider_id.is_empty() || project.profile.model_id.is_empty()) {
        let reason = "Orchestrator wartet: Im Ausführungsprofil fehlt ein Modell";
        if !title_only && t.routing_note != reason {
            note(tx, t, reason)?;
            event(tx, "scheduler.blocked", t.id.to_string(),
                &serde_json::json!({"reason": reason, "missing_model": true}))?;
        }
        return Ok(Route::Pending);
    }
    let task = t.prompt.as_deref().unwrap_or(&t.description);
    let prompt = if title_only {
        embedded_prompt!("orchestrator/title-intent.md", task = serde_json::to_string(&clip(task, 16_000))?)
    } else {
        embedded_prompt!("orchestrator/route-task.md", max_parallel = p.max_parallel,
            candidates = serde_json::to_string(&catalog)?, task = serde_json::to_string(&task)?)
    };
    let mut c = Store::enqueue_with_model(
        tx,
        owner.id,
        &EnqueueCommand {
            request_id: RequestId::new(),
            expected_revision: owner.revision,
            kind: CommandKind::RunAgent,
            prompt: Some(prompt),
        },
        None,
        "orchestrator",
        orchestrator,
    )?;
    let spec = c.agent_spec.as_mut().ok_or(StoreError::Internal)?;
    spec.role = "orchestrator".into();
    if !title_only { spec.prompt.push_str(embedded_prompt!("orchestrator/routing-decision-rules.md")); }
    spec.images = t.images.clone();
    // Routing needs attachment names, not arbitrary binary data for a read-only model.
    if !t.files.is_empty() {
        spec.prompt.push_str(&embedded_prompt!("orchestrator/attachment-names.md",
            files = t.files
                .iter()
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    super::work::save_command(tx, &c, "pending")?;
    save_evaluation(
        tx,
        t.id,
        &Evaluation {
            candidates: offered,
            input,
            context,
            command: c.id,
            decision: None,
            resolved: false,
            after_ms: 0,
            attempts: previous.map_or(1, |e| e.attempts.saturating_add(1)),
            question_id: None,
        },
        title_only,
    )?;
    event(tx, if title_only { "task.title_run" } else { "task.routing_run" },
        t.id.to_string(), &serde_json::json!({"command_id": c.id}))?;
    note(tx, t, "Orchestrator entscheidet ueber die Session")?;
    Ok(Route::Pending)
}

pub(super) fn assigned_git(tx: &Transaction<'_>, id: TicketId) -> Result<Option<TargetGitPlan>> {
    let raw: Option<String> = tx.query_row("SELECT data FROM task_routing WHERE ticket_id=$1",
        [id.to_string()], |r| r.get(0)).optional()?;
    Ok(match raw.map(|s| serde_json::from_str::<Evaluation>(&s)).transpose()?.and_then(|e| e.decision) {
        Some(Decision::TargetGit { git, worktree_prompt: Some(_), .. }) => Some(git),
        _ => None,
    })
}

pub(super) fn session_context(
    tx: &Transaction<'_>, project: ProjectId, root: CommandId,
) -> Result<Option<String>> {
    // Context transfer does not require a live OpenCode session or access to
    // the old checkout. Only read the last saved result in this project.
    let report: Option<String> = tx.query_row(
        "SELECT ((c.data)::jsonb #>> ARRAY['result','agent','summary'])
         FROM commands c JOIN streams s ON s.id=c.stream_id
         WHERE s.project_id=$1 AND c.state='succeeded'
           AND COALESCE(((c.data)::jsonb #>> ARRAY['agent_spec','continuation','root_command_id']),c.id)=$2
           AND ((c.data)::jsonb #>> ARRAY['kind'])='run_agent'
           AND COALESCE(((c.data)::jsonb #>> ARRAY['agent_spec','role']),'')=''
           AND ((c.data)::jsonb #>> ARRAY['result','agent','summary']) IS NOT NULL
         ORDER BY c.rowid DESC NULLS LAST LIMIT 1",
        params![project.to_string(), root.to_string()], |row| row.get(0),
    ).optional()?;
    Ok(report.map(|report| report.chars().take(6000).collect()))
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
    let mut owner = super::work::stream(tx, previous.stream_id)?;
    if retired_session(tx, root, owner.id)? || cannot_continue(previous) {
        unusable_session(tx, t, root)?;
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
    // Enqueue before linking this ticket so historical attachments cannot accumulate.
    let pins = super::models::ticket(tx, t.id)?;
    let repo_skills = super::skills::for_ticket(tx, t.id, t.project_id)?;
    let local_mcps = super::mcp::for_ticket(tx, t.id, t.project_id)?;
    if !super::mcp::runner_ready(tx, owner.runner_id, &local_mcps)? {
        tx.execute_batch("RELEASE routed_continue")?;
        note(tx, t, "Wartet auf den Runner der gewählten Session mit passendem MCP-Profil")?;
        return Ok(None);
    }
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
            owner = super::work::stream(tx, owner.id)?;
            owner.ticket_ids.push(t.id);
            tx.execute(
                "INSERT INTO stream_tickets(stream_id,ticket_id) VALUES($1,$2)",
                params![owner.id.to_string(), t.id.to_string()],
            )?;
            super::work::save_stream(tx, &mut owner, StreamState::Queued)?;
            let prepare:String=tx.query_row("SELECT id FROM commands WHERE stream_id=$1 AND state='succeeded' AND ((data)::jsonb #>> ARRAY['kind'])='prepare_workspace' ORDER BY rowid DESC NULLS LAST LIMIT 1",[owner.id.to_string()],|r|r.get(0))?;
            tx.execute("INSERT INTO scheduler_runs(ticket_id,stream_id,prepare_id,prompt,agent_id) VALUES($1,$2,$3,$4,$5)",params![t.id.to_string(),owner.id.to_string(),prepare,prompt,c.id.to_string()])?;
            t.execution_command = Some(c.id);
            t.status = TicketState::InProgress;
            note(tx, t, "Prompt an ausgewaehlte Session uebergeben")?;
            tx.execute_batch("RELEASE routed_continue")?;
            Ok(Some(owner.runner_id))
        }
        Err(StoreError::Invalid(reason)) if super::token_budgets::budget_reason(reason) => {
            tx.execute_batch("ROLLBACK TO routed_continue; RELEASE routed_continue")?;
            note(tx,t,"Fortsetzung wartet auf Tokenbudget: Projektverbrauch (u) und Tokenlimits (b) pruefen.")?;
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
        || tx.query_row("SELECT EXISTS(SELECT 1 FROM runtime_terminations WHERE stream_id=$1 AND ((data)::jsonb #>> ARRAY['state'])='stopped')",
            [stream.to_string()], |row| row.get(0))?)
}

pub(super) fn check_fixed_session(tx: &Transaction<'_>, ticket: &mut Ticket) -> Result<bool> {
    let Some(root) = ticket.requested_session else { return Ok(true); };
    if ticket.session_prompt_request.is_none() {
        // A selected session is a context reference, not an execution target.
        // Even a missing reference must not park an otherwise runnable intent.
        return Ok(true);
    }
    let available = candidates(tx, ticket.project_id)?;
    if let Some(command) = available.iter().find(|c| c.session_root() == root) {
        if !cannot_continue(command) && !retired_session(tx, root, command.stream_id)? { return Ok(true); }
    }
    unusable_session(tx, ticket, root)?;
    Ok(false)
}

fn unusable_session(tx: &Transaction<'_>, ticket: &mut Ticket, root: CommandId) -> Result<()> {
    if ticket.requested_session == Some(root) {
        let reason = "Die gewählte Session kann nicht mehr fortgesetzt werden. Der Orchestrator kann eine andere Session wählen.";
        note(tx, ticket, reason)?;
        super::desktop::report_intent_problem(tx, ticket, reason, Some(IntentSolution::ReassignSession))
    } else {
        if let Some(raw) = tx.query_row("SELECT data FROM task_routing WHERE ticket_id=$1",
            [ticket.id.to_string()], |row| row.get::<_, String>(0)).optional()? {
            let mut evaluation: Evaluation = serde_json::from_str(&raw)?;
            evaluation.decision = Some(Decision::New { reason: "Previous session is no longer reusable".into() });
            save(tx, ticket.id, &evaluation)?;
        }
        note(tx, ticket, "Orchestrator wechselt auf eine neue Session.")
    }
}
