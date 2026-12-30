use super::*;
use factory_protocol::{directs::*, models::ModelSelection};
use factory_protocol::releases as release_protocol;
use std::collections::{BTreeMap, BTreeSet};
pub(super) mod logic;
pub(super) mod feedback;
use factory_core::direct_recovery::{terminal_agent_progress, terminal_command_state, terminal_stream_state, NextPrompt};

// Project a title from the root turn, not from the latest prompt. The same
// projection feeds list search and both list/detail reads without storing a copy.
pub(super) const TITLE_JOIN: &str = "LEFT JOIN LATERAL (
    SELECT COALESCE(native.title,
        CASE WHEN char_length(prompt_text.value)>80 THEN left(prompt_text.value,79)||'…'
             ELSE COALESCE(NULLIF(prompt_text.value,''),'Attachments') END) AS title
    FROM commands c JOIN command_agents a ON a.command_id=c.id
    LEFT JOIN command_progress progress ON progress.command_id=c.id
    CROSS JOIN LATERAL (SELECT btrim(regexp_replace(
        factory_native_text(COALESCE(a.user_prompt_utf8,a.prompt_utf8)),
        '[[:space:][:cntrl:]]+', ' ', 'g')) AS value) prompt_text
    LEFT JOIN LATERAL (
        SELECT btrim(e.session_title) AS title
        FROM command_agents turn JOIN excerpts e ON e.command_id=turn.command_id
        WHERE (turn.command_id=c.id OR turn.continuation_root=c.id)
            AND NULLIF(btrim(e.session_title),'') IS NOT NULL
            AND btrim(e.session_title) <> 'Factory '||c.id
            AND btrim(e.session_title) !~ '^New session( - [0-9]{4}-[0-9]{2}-[0-9]{2}T.*)?$'
        ORDER BY e.captured_ms DESC, e.command_id DESC LIMIT 1
    ) native ON true
    WHERE c.id=d.root_command_id AND NOT d.release_agent AND (
        c.state='succeeded' OR progress.phase IN ('running','waiting_input','finalizing','succeeded')
        OR EXISTS(SELECT 1 FROM excerpt_messages m WHERE m.command_id=c.id AND m.kind='user')
    )
) direct_title ON true";

pub(super) fn session_titles(tx: &Transaction<'_>, ids: Option<&[String]>) -> Result<std::collections::BTreeMap<String, String>> {
    if ids.is_some_and(|ids| ids.is_empty()) { return Ok(Default::default()); }
    let rows = tx.prepare(&format!("SELECT d.root_command_id,direct_title.title
        FROM directs d {TITLE_JOIN} WHERE NOT d.deleted AND direct_title.title IS NOT NULL
            AND ($1::text[] IS NULL OR d.id=ANY($1::text[]))"))?
        .query_map([ids.map(<[String]>::to_vec)], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
    rows.map(|row| {
        let (root, title) = row?;
        Ok((agent_session_id(root.parse().map_err(|_| StoreError::Internal)?), title))
    }).collect()
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Turn {
    #[serde(default)]
    pub request_id: Option<RequestId>,
    pub prompt: String,
    pub images: Vec<PromptImage>,
    pub files: Vec<PromptFile>,
    pub mcps: Option<McpProfile>,
}

impl Store {
    pub fn list_directs(&self, project: ProjectId) -> Result<Vec<Direct>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_| StoreError::Internal)?;
        list(&db, Some(project))
    }

    pub fn create_direct(&self, body: CreateDirect) -> Result<Direct> {
        self.mutate(body.request_id, "direct.create", &body, |tx| {
            project(tx, body.project_id)?;
            insert(tx, body.project_id, false)
        })
    }

    pub fn prompt_direct(&self, id: CommandId, body: PromptDirect) -> Result<Direct> {
        self.prompt_direct_with_runner_support(id, body, true)
    }

    pub fn delete_direct(&self, id: CommandId, body: DeleteDirect) -> Result<Direct> {
        self.mutate(body.request_id, &format!("direct.delete/{id}"), &body, |tx| {
            let direct = load(tx, id)?;
            if body.only_if_empty && !direct.is_unused() { return Ok(direct); }
            if direct.release_agent { return Err(StoreError::Invalid("Der Projekt-Engineer kann hier nicht gelöscht werden.")); }
            tx.execute("UPDATE directs SET deleted=true WHERE id=$1", [id.to_string()])?;
            super::workflow_storage::remove_direct_prompts(tx, id, None)?;
            super::workflow_storage::clear_direct_pending_turn(tx, id)?;
            stop_closed_chat(tx, &direct)?;
            event(tx, "direct.deleted", id.to_string(), &direct)?;
            Ok(direct)
        })
    }

    pub(crate) fn prompt_direct_with_runner_support(&self, id: CommandId, body: PromptDirect, runner_supports_directs: bool) -> Result<Direct> {
        self.prompt_direct_when_idle(id,body,runner_supports_directs,false)
    }

    pub(crate) fn prompt_direct_when_idle(&self, id: CommandId, body: PromptDirect, runner_supports_directs: bool, require_idle: bool) -> Result<Direct> {
        let result = self.mutate(body.request_id, &format!("direct.{}{id}",if require_idle {"idle_prompt/"}else{"prompt/"}), &body, |tx| {
            let mut direct = load(tx, id)?;
            if direct.release_agent {
                return Err(StoreError::Invalid("Der Projekt-Engineer wurde entfernt. Bitte einen neuen Chat öffnen."));
            }
            // Same writer transaction as the stop: whichever arrives first,
            // this exact prompt can never be admitted after cancellation.
            if tx.query_row("SELECT EXISTS(SELECT 1 FROM direct_prompt_cancellations
                WHERE direct_id=$1 AND prompt_request_id=$2)",
                params![id.to_string(),body.request_id.to_string()], |r|r.get::<_,bool>(0))? {
                return Ok(direct);
            }
            let current=reconcile_current(tx, &direct)?;
            if require_idle && busy(tx,&direct)? {return Err(StoreError::WorkConflict);}
            if direct.state == DirectState::Archived && !direct.release_agent {
                return Err(StoreError::WorkConflict);
            }
            direct.state = DirectState::Open;
            validate_turn(&body)?;
            super::statistics::user_prompt(tx,body.request_id,"chat",&direct.id.to_string())?;
            if direct.selection.is_some() != body.selection.is_none() {
                return Err(StoreError::Invalid("Chat settings can only be set on the first prompt"));
            }
            if tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE id=$1)",
                [prompt_command_id(body.request_id).to_string()], |r| r.get::<_, bool>(0))? {
                return Err(StoreError::RequestConflict);
            }
            if let Some(current)=current {
                let input = PromptSession { request_id: body.request_id, prompt: body.prompt.clone(),
                    images: body.images.clone(), files: body.files.clone() };
                queue_followup(tx, &mut direct, &input, &current)?;
                return Ok(direct);
            }
            let mut pinned_mcps = None;
            if let Some(selection) = &body.selection {
                validate_chat_runner(runner_supports_directs)?;
                let project = project(tx, direct.project_id)?;
                let model = match &selection.model {
                    Some(model) => Some(model.clone()),
                    None => super::models::role_selection(tx, project.id, "implementer")?,
                };
                if let Some(model) = &model {
                    super::models::require_available(tx, model)?;
                }
                let model = model.unwrap_or_else(|| ModelSelection {
                    access_id: project.profile.provider_id.clone(),
                    model_id: project.profile.model_id.clone(),
                });
                super::models::require_runner(tx, selection.runner_id, &model.access_id)?;
                line(&model.access_id, 120)?;
                line(&model.model_id, 200)?;
                let optional = match &selection.optional_mcps {
                    Some(mcps) => mcps.clone(),
                    None => super::mcp::default_optional(tx, project.id)?,
                };
                let mcps = super::mcp::resolve(tx, project.id, &optional)?;
                pinned_mcps = Some(mcps);
                let owner = Store::create_stream_in(tx, &CreateStream {
                    request_id: body.request_id,
                    project_id: project.id,
                    goal: if direct.release_agent { "Project Engineer" } else { "Chat" }.into(),
                    runner_id: selection.runner_id,
                    ticket_ids: vec![],
                })?;
                direct.stream_id = Some(owner.id);
                // Establish chat ownership before inserting the first command.
                // Command triggers must see the same owner as later turns.
                tx.execute("UPDATE directs SET stream_id=$2 WHERE id=$1",
                    params![direct.id.to_string(),owner.id.to_string()])?;
                let reasoning = super::models::reasoning_for_role(tx,project.id,"implementer",&model,&selection.reasoning)?;
                direct.selection = Some(DirectSelection {
                    runner_id: selection.runner_id,
                    model: Some(model),
                    optional_mcps: Some(optional),
                    reasoning,
                });
            }
            let turn = Turn { request_id: Some(body.request_id), prompt: body.prompt.clone(),
                images: body.images.clone(), files: body.files.clone(), mcps: pinned_mcps };
            // Chats start a native session directly in the existing checkout.
            // Workspace preparation and its pending-turn handoff are Factory work.
            enqueue_turn(tx, &mut direct, turn, None)?;
            save(tx, &direct)?;
            event(tx, "direct.prompted", id.to_string(), &direct)?;
            Ok(direct)
        });
        result
    }

    pub fn set_direct_archived(&self, id: CommandId, body: SetDirectArchived) -> Result<Direct> {
        self.mutate(body.request_id, &format!("direct.archive/{id}"), &body, |tx| {
            let mut direct = load(tx, id)?;
            let next = requested_archive_state(direct.state, body.archived, direct.release_agent)?;
            if next == direct.state { return Ok(direct); }
            direct.state = next;
            save(tx, &direct)?;
            if next == DirectState::Archived {
                super::workflow_storage::remove_direct_prompts(tx, id, None)?;
                super::workflow_storage::clear_direct_pending_turn(tx, id)?;
                stop_closed_chat(tx, &direct)?;
            }
            event(tx, "direct.state", id.to_string(), &direct)?;
            Ok(direct)
        })
    }

    pub fn direct_finish_preview(&self, id: CommandId) -> Result<DirectFinishPreview> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        finish_preview(&tx, &load(&tx,id)?)
    }

    pub fn finish_direct(&self, id: CommandId, body: FinishDirect) -> Result<Direct> {
        // Keep replaying existing receipts without accepting any new close actions.
        self.mutate(body.request_id, &format!("direct.finish/{id}"), &body, |tx| {
            load(tx, id)?;
            Err(StoreError::Invalid("Archiviere oder lösche den Chat über das Chat-Menü."))
        })
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/support/impl_Store.rs"));

/// Shared by the Direct endpoint and native-inbox admission racing a turn's
/// seal/result. The caller's transaction also owns the immutable request receipt.
pub(super) fn queue_followup(tx: &Transaction<'_>, direct: &mut Direct, input: &PromptSession, command:&RunnerCommand) -> Result<()> {
    let current = direct.current_command_id.ok_or(StoreError::WorkConflict)?;
    if current!=command.id || direct.stream_id!=Some(command.stream_id) {return Err(StoreError::WorkConflict);}
    super::workflow_storage::insert_queued_prompt(tx, current, input, Some(direct.id))?;
    super::session_options::pin_queued_selection(tx,command,direct.project_id,input.request_id)?;
    // Both admission paths reconcile the locked Direct before queueing.
    // Inserting the prompt changes the queue, not the preceding command.
    completion::advance_reconciled(tx, direct, Some(command))?;
    save(tx, direct)?;
    super::workflow_storage::refresh_queue_waits(tx,std::slice::from_mut(direct))?;
    event(tx, "direct.prompted", direct.id.to_string(), direct)?;
    Ok(())
}

fn requested_archive_state(state: DirectState, archived: bool, release_agent: bool) -> Result<DirectState> {
    if release_agent { return Err(StoreError::Invalid("Project Engineer cannot be archived here")); }
    if archived { return Ok(DirectState::Archived); }
    match state {
        DirectState::Open | DirectState::Archiving | DirectState::Archived => Ok(DirectState::Open),
    }
}

fn finish_preview(tx: &Transaction<'_>, direct: &Direct) -> Result<DirectFinishPreview> {
    if direct.release_agent || direct.state == DirectState::Archived { return Err(StoreError::WorkConflict); }
    let ready = !busy(tx, direct)?;
    let proposal = tx.query_row("SELECT action,title,summary FROM direct_finish_proposals WHERE direct_id=$1
        AND action IN ('intent_with_changes','intent_without_changes')",
        [direct.id.to_string()], |r|Ok(DirectFinishProposal {action:r.get(0)?,title:r.get(1)?,summary:r.get(2)?})).optional()?;
    // A follow-up carries only its brief. Old snapshot records remain readable
    // for historical Intents, but are never offered for a new Chat conversion.
    Ok(DirectFinishPreview { ready, source:direct.current_command_id, changes:None, can_adopt:false,
        can_convert_with_changes:false, proposal })
}

pub(super) fn stage_follow_up_proposal(tx: &Transaction<'_>, command: &RunnerCommand, q: &Question) -> Result<()> {
    let direct = super::workflow_storage::direct_by_stream(tx,command.stream_id)?.ok_or(StoreError::WorkConflict)?;
    if direct.release_agent || direct.state == DirectState::Archived || direct.current_command_id != Some(command.id)
        || command.agent_spec.as_ref().is_none_or(|spec|spec.role!=ROLE) { return Err(StoreError::WorkConflict); }
    let payload=&q.external.payload;
    let action=payload["resources"].as_array().filter(|items|items.len()==1)
        .and_then(|items|items[0].as_str()).filter(|action|matches!(*action,"intent_with_changes"|"intent_without_changes"))
        .ok_or(StoreError::Invalid("Invalid chat proposal action"))?;
    let intent = serde_json::from_value::<DirectIntent>(payload["metadata"]["direct_intent"].clone())
        .map_err(|_|StoreError::Invalid("Invalid chat proposal"))?;
    validate_intent(&intent)?;
    tx.execute("INSERT INTO direct_finish_proposals(direct_id,question_id,action,title,summary)
        VALUES($1,$2,$3,$4,$5) ON CONFLICT(direct_id) DO UPDATE SET
        question_id=EXCLUDED.question_id,action=EXCLUDED.action,title=EXCLUDED.title,summary=EXCLUDED.summary",
        params![direct.id.to_string(),q.id.to_string(),action,intent.title,intent.prompt])?;
    Ok(())
}

pub(super) fn validate_conversion<'a>(tx: &Transaction<'_>, direct_id: CommandId, project_id: ProjectId, message: Option<&'a str>, with_changes: bool) -> Result<(Direct, Option<&'a str>)> {
    let direct = load(tx, direct_id)?;
    validate_proposal(&direct, project_id, message, with_changes)?;
    Ok((direct, message))
}

// A text-only proposal from a completed answer is independent of later turns.
fn validate_proposal(direct: &Direct, project_id: ProjectId, message: Option<&str>, with_changes: bool) -> Result<()> {
    if direct.project_id != project_id || direct.release_agent || direct.state == DirectState::Archived {
        return Err(StoreError::WorkConflict);
    }
    logic::validate_follow_up(with_changes).map_err(StoreError::Invalid)?;
    if message.is_some_and(|id| !valid_proposal_key(id)) {
        return Err(StoreError::Invalid("Ungültige Vorschlags-ID"));
    }
    Ok(())
}

fn valid_proposal_key(key: &str) -> bool {
    let answer = key.rsplit_once("#follow-up:").and_then(|(answer, index)| {
        index.parse::<u64>().ok().filter(|n| n.to_string() == index).map(|_| answer)
    }).unwrap_or(key);
    !answer.trim().is_empty() && answer.len() <= 512 && !key.contains('\0') && !key.starts_with("factory-result:")
}

pub(super) fn finish_conversion(tx: &Transaction<'_>, direct: Direct, ticket: &Ticket, message: Option<&str>) -> Result<()> {
    // message_id holds the full proposal key. Only competing confirmations
    // of that exact proposal must roll back their entire ticket submission.
    if tx.execute("INSERT INTO direct_result_intents(direct_id,ticket_id,message_id) VALUES($1,$2,$3)
        ON CONFLICT(direct_id,message_id) DO NOTHING",
        params![direct.id.to_string(),ticket.id.to_string(),message])? == 0 {
        return Err(StoreError::Invalid("Für diesen Vorschlag wurde bereits ein Folge-Intent erstellt."));
    }
    // The association alone changed. Do not clear pending decisions on the chat.
    event(tx, "direct.state", direct.id.to_string(), &direct)?;
    Ok(())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/support/stateless_follow_up_keeps_chat_writable_until_explicit_archive.rs"));

pub(super) fn conversion_seed(tx: &Transaction<'_>, ticket: TicketId) -> Result<Option<CheckpointImport>> {
    let row: Option<(String,String,String,u64)> = tx.query_row("SELECT d.snapshot_command_id,s.commit_oid,b.sha256,b.size
        FROM direct_result_intents d JOIN direct_snapshot_bundles s ON s.command_id=d.snapshot_command_id
        JOIN checkpoint_bundles b ON b.command_id=s.command_id WHERE d.ticket_id=$1",
        [ticket.to_string()], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
    row.map(|(id,commit,bundle_sha256,bundle_bytes)| Ok(CheckpointImport {
        command_id:id.parse().map_err(|_|StoreError::Internal)?,commit,bundle_sha256,bundle_bytes
    })).transpose()
}

impl Store {
    pub fn pending_direct_discard(&self, runner: RunnerId) -> Result<Option<DirectWorktreeDiscard>> {
        let mut db_lease=self.0.read().map_err(|_|StoreError::Internal)?;
        let db=db_lease.read_transaction().map_err(|_|StoreError::Internal)?;
        let row: Option<(String,String,String,String,bool)>=db.query_row("SELECT j.request_id,j.direct_id,j.prepare_id,j.last_command_id,j.remove_worktree
            FROM direct_worktree_discards j JOIN directs d ON d.id=j.direct_id
            WHERE j.runner_id=$1 AND NOT j.completed AND d.state='archived' AND j.retry_after_ms<=$2
            AND NOT EXISTS(SELECT 1 FROM commands c WHERE c.stream_id=d.stream_id AND c.state IN ('pending','accepted'))
            ORDER BY j.retry_after_ms,j.request_id LIMIT 1",
            params![runner.to_string(),super::super::unix_ms()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?;
        row.map(|(request,direct,prepare,last,remove_worktree)| Ok(DirectWorktreeDiscard {
            request_id:request.parse().map_err(|_|StoreError::Internal)?,direct_id:direct.parse().map_err(|_|StoreError::Internal)?,
            prepare_id:prepare.parse().map_err(|_|StoreError::Internal)?,last_command_id:last.parse().map_err(|_|StoreError::Internal)?,
            remove_worktree,
        })).transpose()
    }

    pub(crate) fn direct_discard_deadline(&self,runner:RunnerId,after:u64)->Result<Option<u64>> {
        let mut db_lease=self.0.read().map_err(|_|StoreError::Internal)?;
        let db=db_lease.read_transaction().map_err(|_|StoreError::Internal)?;
        Ok(db.query_row("SELECT min(j.retry_after_ms) FROM direct_worktree_discards j JOIN directs d ON d.id=j.direct_id
            WHERE j.runner_id=$1 AND NOT j.completed AND d.state='archived' AND j.retry_after_ms>$2
            AND NOT EXISTS(SELECT 1 FROM commands c WHERE c.stream_id=d.stream_id AND c.state IN ('pending','accepted'))",
            params![runner.to_string(),after],|r|r.get(0))?)
    }

    pub fn report_direct_discard(&self, runner: RunnerId, request: RequestId, complete: bool) -> Result<bool> {
        let db=self.0.get().map_err(|_|StoreError::Internal)?;
        if db.execute("UPDATE direct_worktree_discards SET completed=(completed OR $3),retry_after_ms=$4
            WHERE runner_id=$1 AND request_id=$2",
            params![runner.to_string(),request.to_string(),complete,super::super::unix_ms().saturating_add(60_000)])? != 1 {
            return Err(StoreError::WorkConflict);
        }
        Ok(true)
    }
    pub fn direct_result_intent(&self, id: CommandId) -> Result<Option<TicketId>> {
        let mut db_lease = self.0.read().map_err(|_|StoreError::Internal)?;
        let db = db_lease.read_transaction().map_err(|_|StoreError::Internal)?;
        let ticket: Option<String> = db.query_row("SELECT r.ticket_id FROM direct_result_intents r JOIN tickets t ON t.id=r.ticket_id
            WHERE r.direct_id=$1 ORDER BY t.created_ms DESC, r.ticket_id DESC LIMIT 1",[id.to_string()], |r|r.get(0)).optional()?;
        ticket.map(|key|key.parse().map_err(|_|StoreError::Internal)).transpose()
    }
}

fn role(direct: &Direct) -> &'static str {
    if direct.release_agent { release_protocol::AGENT_ROLE } else { ROLE }
}

fn insert(tx: &Transaction<'_>, project_id: ProjectId, release_agent: bool) -> Result<Direct> {
    let mut direct = Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false, id: CommandId::new(), reference: None, project_id, release_agent, state: DirectState::Open,
        created_unix_ms: crate::unix_ms(), stream_id: None, selection: None, root_command_id: None,
        current_command_id: None, preparation_failed: false };
    super::workflow_storage::save_direct(tx, &direct)?;
    if !release_agent {
        let prefix = super::numbering::reference_prefix(tx, project_id)?;
        // The unique index is authoritative. Candidate generation is bounded,
        // and the full random UUID is a collision-free fallback for this ID.
        direct.reference = Some(logic::chat_reference(&prefix, direct.id,
            std::iter::repeat_with(CommandId::new), |reference| -> Result<bool> {
                Ok(tx.execute("UPDATE directs SET reference=$2 WHERE id=$1
                    AND NOT EXISTS(SELECT 1 FROM directs WHERE reference=$2)",
                    params![direct.id.to_string(), reference])? == 1)
            })?.ok_or(StoreError::Internal)?);
    }
    event(tx, "direct.created", direct.id.to_string(), &direct)?;
    Ok(direct)
}

pub(super) fn list(db: &Connection, project: Option<ProjectId>) -> Result<Vec<Direct>> {
    super::workflow_storage::list_directs(db, project)
}

/// The cache contains explicit completions, not execution successes. A settled
/// Chat without a completion stays with the user, including archive sync gaps.
/// Never decode Chat history while serving a navigation/list request.
pub(super) fn completed_decisions(db: &Connection, ids: &[String]) -> Result<BTreeSet<String>> {
    if ids.is_empty() {return Ok(Default::default());}
    let _timing=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Decisions);
    Ok(db.prepare("SELECT c.id FROM commands c
        WHERE c.id=ANY($1::text[]) AND c.kind='run_agent' AND c.state='succeeded'
            AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.deferred_release_command_id=c.id)
            AND (NOT EXISTS(SELECT 1 FROM direct_decision_cache done WHERE done.command_id=c.id)
                OR EXISTS(SELECT 1 FROM direct_decision_work dirty WHERE dirty.command_id=c.id))")?
        .query_map([ids.to_vec()],|row|row.get(0))?.collect::<pg::Result<_>>()?)
}

pub(super) fn evaluate_decisions(db: &Connection, ids: &[String]) -> Result<BTreeMap<String, bool>> {
    let _timing=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Decisions);
    let mut decisions = BTreeMap::<String, factory_protocol::directs::TurnDecision>::new();
    if ids.is_empty() { return Ok(Default::default()); }
    let mut stmt = db.prepare(DECISION_FACTS_SQL)?;
    let rows = stmt.query_map(params![ids.to_vec(),false], |r| Ok((
        r.get::<_, String>(0)?, r.get::<_, Option<Vec<u8>>>(1)?,
        r.get::<_, bool>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, bool>(4)?, r.get::<_, bool>(5)?)))?;
    for row in rows {
        let (id, summary, stopped, text, needs_input, completed) = row?;
        let summary = summary.map(String::from_utf8).transpose().map_err(|_| StoreError::Internal)?;
        let decision = decisions.entry(id).or_default();
        decision.observe(stopped, text.as_deref().unwrap_or(""), needs_input, completed);
        decision.observe(true, summary.as_deref().unwrap_or(""), false, false);
    }
    Ok(decisions.into_iter().map(|(id, decision)| (id, decision.needs_input())).collect())
}

#[path = "direct_decisions.rs"]
mod decisions;

// One set-based query for every selected chat. Only assistant text needed for
// Markdown offers and signal status scalars are read, never tool outputs,
// attachments, native layouts, reasoning or complete native messages.
const DECISION_FACTS_SQL: &str = "WITH turns AS MATERIALIZED (
    SELECT c.id,p.message_id,p.summary_utf8 FROM commands c
    JOIN command_progress p ON p.command_id=c.id
    WHERE c.id=ANY($1::text[]) AND (c.state='succeeded'
        OR c.state='accepted' AND p.phase IN ('finalizing','succeeded'))
), latest AS MATERIALIZED (
    SELECT DISTINCT ON (m.command_id,m.message_id) m.command_id,m.message_id,COALESCE(m.body_sequence,m.sequence) AS sequence
    FROM turns t JOIN archive_messages m ON m.command_id=t.id
    WHERE m.child_session_id IS NULL
    ORDER BY m.command_id,m.message_id,m.sequence DESC
), headers AS MATERIALIZED (
    SELECT l.*,n.type_utf8,n.finish_utf8,
        COALESCE(n.time_created_signed::numeric,n.time_created_unsigned,n.time_created_real::numeric,0) AS created
    FROM latest l JOIN archive_native n ON n.sequence=l.sequence
), boundary AS (
    SELECT DISTINCT ON (command_id) command_id,created,message_id FROM headers
    WHERE type_utf8=convert_to('user','UTF8') AND left(message_id,19)<>'msg_factory_signal_'
    ORDER BY command_id,created DESC,message_id DESC
), assistants AS (
    SELECT h.* FROM headers h LEFT JOIN boundary b USING(command_id)
    WHERE h.type_utf8=convert_to('assistant','UTF8')
        AND (b.command_id IS NULL OR (h.created,h.message_id)>(b.created,b.message_id))
)
SELECT t.id,
    CASE WHEN (anchor.command_id IS NULL AND b.command_id IS NULL
        OR anchor.command_id IS NOT NULL AND (b.command_id IS NULL
            OR (anchor.created,anchor.message_id)>(b.created,b.message_id)))
        AND ($2 OR position(convert_to('yoloforge://direct/','UTF8') in t.summary_utf8)>0)
        THEN t.summary_utf8 END,false,NULL::text,false,false
FROM turns t LEFT JOIN boundary b ON b.command_id=t.id
LEFT JOIN headers anchor ON anchor.command_id=t.id AND anchor.message_id=t.message_id
UNION ALL SELECT t.id,NULL::bytea,
    COALESCE(h.finish_utf8=convert_to('stop','UTF8'),false),
    CASE WHEN h.finish_utf8=convert_to('stop','UTF8') AND ($2 OR EXISTS (
        SELECT 1 FROM archive_native_content candidate WHERE candidate.sequence=h.sequence
            AND candidate.type_utf8=convert_to('text','UTF8')
            AND position(convert_to('yoloforge://direct/','UTF8') in candidate.text_utf8)>0)) THEN (
        SELECT string_agg(convert_from(part.text_utf8,'UTF8'), E'\\n' ORDER BY part.position_0)
        FROM archive_native_content part WHERE part.sequence=h.sequence
            AND part.type_utf8=convert_to('text','UTF8')) END,
    signal.needs_input,signal.completed
FROM turns t JOIN assistants h ON h.command_id=t.id
LEFT JOIN LATERAL (
    SELECT COALESCE(bool_or(attention.text_utf8=convert_to('needs_input','UTF8')),false) AS needs_input,
        COALESCE(bool_or(attention.text_utf8=convert_to('completed','UTF8')),false) AS completed
    FROM archive_native_content part
        JOIN archive_native_content_tool_payload state ON state.sequence=part.sequence AND state.position_0=part.position_0
            AND state.parent_signed IS NULL AND state.key_utf8=convert_to('state','UTF8')
        JOIN archive_native_content_tool_payload status ON status.sequence=state.sequence AND status.position_0=state.position_0
            AND status.parent_signed=state.position_1 AND status.key_utf8=convert_to('status','UTF8')
            AND status.text_utf8=convert_to('completed','UTF8')
        JOIN archive_native_content_tool_payload input ON input.sequence=state.sequence AND input.position_0=state.position_0
            AND input.parent_signed=state.position_1 AND input.key_utf8=convert_to('input','UTF8')
        JOIN archive_native_content_tool_payload attention ON attention.sequence=input.sequence AND attention.position_0=input.position_0
            AND attention.parent_signed=input.position_1 AND attention.key_utf8=convert_to('status','UTF8')
        WHERE part.sequence=h.sequence AND part.type_utf8=convert_to('tool','UTF8')
            AND part.name_utf8=convert_to('factory_turn_signal','UTF8')
) signal ON true";

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/support/stateless_navigation_decisions_do_not_reconstruct_or_query_each_chat.rs"));

fn project(tx: &Transaction<'_>, id: ProjectId) -> Result<Project> {
    super::relational::load_project(tx,id)
}

fn load(tx: &Transaction<'_>, id: CommandId) -> Result<Direct> {
    super::workflow_storage::load_direct(tx, id)
}

fn save(tx: &Transaction<'_>, direct: &Direct) -> Result<()> {
    super::workflow_storage::save_direct(tx, direct)
}

fn stop_closed_chat(tx: &Transaction<'_>, direct: &Direct) -> Result<()> {
    let Some(stream) = direct.stream_id else { return Ok(()); };
    let commands = super::command_storage::select(tx,
        "SELECT id FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted')",
        [stream.to_string()])?;
    for command in commands {
        super::tasks::stop_closed_command(tx, command)?;
    }
    Ok(())
}

fn busy(tx: &Transaction<'_>, direct: &Direct) -> Result<bool> {
    if direct.release_agent && tx.query_row("SELECT EXISTS(SELECT 1 FROM commands c
        JOIN command_agents a ON a.command_id=c.id JOIN streams s ON s.id=c.stream_id
        WHERE s.project_id=$1 AND a.role='release-agent' AND c.state IN ('pending','accepted'))",
        [direct.project_id.to_string()],|r|r.get::<_,bool>(0))? {
        return Ok(true);
    }
    if let Some(stream) = direct.stream_id {
        return Ok(tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted'))",
            [stream.to_string()], |row| row.get(0),
        )?);
    }
    Ok(false)
}

pub(super) fn chat_workspace(project: &Project) -> WorkspaceSpec {
    logic::chat_workspace(project)
}

fn validate_chat_runner(supports_chats: bool) -> Result<()> {
    if !supports_chats {
        return Err(StoreError::Invalid("Runner does not support chats"));
    }
    Ok(())
}

fn validate_turn(body: &PromptDirect) -> Result<()> {
    if (body.prompt.trim().is_empty() && body.images.is_empty() && body.files.is_empty())
        || body.prompt.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(StoreError::Invalid("Invalid agent prompt"));
    }
    validate_images(&body.images).map_err(StoreError::Invalid)?;
    validate_files(&body.files).map_err(StoreError::Invalid)?;
    Ok(())
}

pub(super) fn prepare_turn(tx: &Transaction<'_>, direct: &mut Direct, stream: StreamId, request_id: RequestId) -> Result<()> {
    let owner = super::work::stream(tx, stream)?;
    let prepare = Store::enqueue_role(tx, stream, &EnqueueCommand {
        request_id, expected_revision: owner.revision, kind: CommandKind::PrepareWorkspace, prompt: None,
    }, None, role(direct))?;
    direct.current_command_id = Some(prepare.id);
    direct.decision_pending = false;
    direct.preparation_failed = false;
    Ok(())
}

pub(super) fn enqueue_turn(tx: &Transaction<'_>, direct: &mut Direct, turn: Turn, current:Option<&RunnerCommand>) -> Result<()> {
    let stream_id = direct.stream_id.ok_or(StoreError::Internal)?;
    let owner = super::work::stream(tx, stream_id)?;
    let selection = direct.selection.as_ref().ok_or(StoreError::Internal)?;
    let mut previous = direct.root_command_id.and(direct.current_command_id);
    // The admission transaction already locked and reconciled the current
    // command. An older session root or skipped turn still needs its own row.
    let command_for=|id| -> Result<std::borrow::Cow<'_,RunnerCommand>> {
        match current.filter(|c|c.id==id) {
            Some(command)=>Ok(std::borrow::Cow::Borrowed(command)),
            None=>super::command_storage::load(tx,id).map(std::borrow::Cow::Owned),
        }
    };
    // Cancellation before session creation and explicit directory-start failures
    // have no native execution to continue. Never infer that from an ordinary
    // failure, elapsed time, missing archive or absence of an assistant reply.
    while let Some(id) = previous {
        let prior=command_for(id)?;
        let absent = tx.query_row("SELECT EXISTS(SELECT 1 FROM cancelled_prompts_without_session WHERE command_id=$1)",
            [id.to_string()], |r|r.get::<_,bool>(0))?;
        let next = logic::predecessor_after_unsent_turn(&prior, absent);
        if next == Some(id) {
            if !direct.release_agent {
                let project = super::relational::load_project(tx, direct.project_id)?;
                if prior.runner_id != owner.runner_id || !logic::chat_can_continue(&prior, &chat_workspace(&project)) {
                    previous = None;
                }
            }
            break;
        }
        previous = next;
    }
    let mut skills = super::skills::selected(tx, direct.project_id)?;
    let mut mcps = if let Some(root) = direct.root_command_id {
        let first=command_for(root)?;
        let spec = first.agent_spec.as_ref().ok_or(StoreError::Internal)?;
        skills = skills.for_session_prompt(spec).ok_or(StoreError::Invalid("Chat skills are no longer granted"))?;
        McpProfile::from_agent(spec)
    } else {
        turn.mcps.ok_or(StoreError::Internal)?
    };
    let mut model = selection.model.clone();
    let pinned = turn.request_id.map(|request|super::session_options::queued_selection(tx,request)).transpose()?.flatten();
    if let Some(root) = direct.root_command_id {
        model = super::session_options::model(tx, root)?.or(model);
        mcps = super::session_options::mcps(tx, root, direct.project_id)?.unwrap_or(mcps);
    }
    if let Some((selected,_)) = &pinned {model=Some(selected.clone());}
    let user_prompt = if turn.prompt.trim().is_empty() { String::new() } else { turn.prompt };
    // The Engineer role lives in the native agent's system prompt. Send only
    // the user's input, on first turns and continuations alike.
    let prompt = logic::turn_prompt(&user_prompt);
    let original = (prompt != user_prompt).then_some(user_prompt);
    let command = Store::enqueue_chat_turn(tx, stream_id, &EnqueueCommand {
        request_id: turn.request_id.unwrap_or_default(),
        expected_revision: owner.revision,
        kind: CommandKind::RunAgent,
        prompt: Some(prompt),
    }, previous, role(direct), model.as_ref(), (&skills, &mcps), |agent| {
        let reasoning = direct.root_command_id.map(|root|super::session_options::reasoning(tx,root)).transpose()?.flatten()
            .unwrap_or_else(||selection.reasoning.clone());
        let effective = factory_protocol::models::ModelSelection {
            access_id:agent.profile.provider_id.clone(),model_id:agent.profile.model_id.clone(),
        };
        agent.profile.reasoning_variant = super::models::reasoning_for_role(tx,direct.project_id,"implementer",&effective,&reasoning)?
            .variant().map(str::to_owned);
        if let Some((_,variant)) = pinned {agent.profile.reasoning_variant=variant;}
        agent.user_prompt = original;
        agent.files = turn.files;
        agent.images = turn.images;
        Ok(())
    })?;
    if previous.is_none() {
        direct.root_command_id = Some(command.id);
    }
    direct.current_command_id = Some(command.id);
    direct.decision_pending = false;
    direct.preparation_failed = false;
    Ok(())
}

// Engineer admission and cleanup protect every live Engineer command, including
// superseded Directs and detached native roots. Reconcile that same scope: a
// terminal receipt on an old stream must not leave the whole project busy.
// Ordinary chats retain their current-command scope.
const RECONCILE_SCOPE: &str = "EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=c.stream_id
    AND ((NOT d.deleted AND d.current_command_id=c.id) OR d.release_agent))
    OR EXISTS(SELECT 1 FROM command_agents agent WHERE agent.command_id=c.id AND agent.role='release-agent')";

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/support/advance_queued.rs"));

pub(super) fn advance_queued_in(tx:&Transaction<'_>,project:Option<ProjectId>)->Result<()> {
    let scope=crate::background::project_scope(project,"s.project_id");
    // Repair historical/live projections even when no new prompt is waiting.
    // Never infer completion from an excerpt, elapsed time or attention metadata.
    let stale = super::command_storage::select(tx,
        &format!("SELECT c.id FROM commands c
         JOIN streams s ON s.id=c.stream_id
         LEFT JOIN command_results r ON r.command_id=c.id AND r.kind='agent'
         LEFT JOIN command_progress progress ON progress.command_id=c.id
            WHERE {scope} AND ({RECONCILE_SCOPE})
               AND ((c.state IN ('succeeded','failed') AND s.status IN ('queued','running','waiting_input'))
                   OR (c.state='accepted' AND r.agent_phase IN ('succeeded','failed'))
                   OR (c.state IN ('succeeded','failed') AND r.agent_phase IN ('succeeded','failed')
                       AND (progress.session_id,progress.message_id,progress.phase,progress.summary_utf8)
                           IS DISTINCT FROM (r.agent_session_id,r.agent_message_id,r.agent_phase,r.agent_summary_utf8)))
              AND NOT EXISTS(SELECT 1 FROM commands live WHERE live.stream_id=s.id
                   AND live.id<>c.id AND live.state IN ('pending','accepted'))"),
        [])?;
    for mut command in stale {
        reconcile_command(tx, &mut command)?;
        reconcile_terminal_stream(tx, &command)?;
    }
    let scope=crate::background::project_scope(project,"d.project_id");
    let mut statement = tx.prepare(&format!("SELECT d.id FROM directs d JOIN commands c ON c.id=d.current_command_id
        JOIN active_projects p ON p.id=d.project_id
        WHERE {scope} AND NOT d.deleted AND NOT d.release_agent AND d.state!='archived' AND NOT p.paused AND c.state IN ('succeeded','failed')
        AND (EXISTS(SELECT 1 FROM session_prompt_queue q WHERE q.deferred_direct_id=d.id)
            OR (((c.kind='prepare_workspace' AND (c.state='succeeded'
                    OR (d.release_agent AND d.root_command_id IS NULL AND c.runner_id=$1)))
                OR (d.release_agent AND d.root_command_id IS NULL AND c.kind='run_agent' AND c.state='failed')) AND EXISTS
                 (SELECT 1 FROM direct_pending_turns t WHERE t.direct_id=d.id)))"))?;
    let ids = statement.query_map([FACTORY_EXECUTOR_ID], |r| r.get::<_, String>(0))?.collect::<pg::Result<Vec<_>>>()?;
    for id in ids {
        let mut direct = load(tx, id.parse().map_err(|_| StoreError::Internal)?)?;
        if advance(tx, &mut direct)? {
            save(tx, &direct)?;
            event(tx, "direct.state", id, &direct)?;
        }
    }
    Ok(())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/support/stateless_historical_engineer_receipts_release_project_busy_and_cleanup_fences.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/support/stateless_chat_runner_selection_uses_project_directory_without_changing_configuration.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/support/stateless_direct_archiving_closes_manual_sessions_and_is_idempotent.rs"));

#[path = "directs/completion.rs"]
mod completion;
pub(super) use completion::reconcile_current;
use completion::reconcile_command;
use completion::reconcile_terminal_stream;
pub(super) use completion::advance;
pub(super) use completion::completed;
pub(super) use completion::intent_request;
pub(super) use completion::save_approved_intent;
use completion::validate_intent;
