use super::*;
use factory_protocol::{directs::*, models::ModelSelection};
use factory_protocol::releases as release_protocol;
use std::collections::BTreeSet;
pub(super) mod logic;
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
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        list(&db, Some(project))
    }

    pub fn create_direct(&self, body: CreateDirect) -> Result<Direct> {
        self.mutate(body.request_id, "direct.create", &body, |tx| {
            project(tx, body.project_id)?;
            insert(tx, body.project_id, false)
        })
    }

    pub(crate) fn release_agent(&self, project_id: ProjectId, _candidates: Vec<release_protocol::AvailableRunner>) -> Result<Direct> {
        self.mutate(RequestId::new(), "release.agent", &project_id, |tx| {
            project(tx, project_id)?;
            let id: Option<String> = tx.query_row("SELECT direct_id FROM release_agents WHERE project_id=$1",
                [project_id.to_string()], |r| r.get(0)).optional()?;
            if let Some(id) = id {
                let mut direct=load(tx, id.parse().map_err(|_| StoreError::Internal)?)?;
                if direct.state==DirectState::Archived {
                    direct.state=DirectState::Open;
                    save(tx,&direct)?;
                    event(tx,"direct.state",direct.id.to_string(),&direct)?;
                }
                super::factory_engineer::restore_context(tx,&mut direct)?;
                return Ok(direct);
            }
            // Recover an old unlinked Engineer instead of creating another
            // logical conversation. Keep every other historical record intact.
            let existing:Option<String>=tx.query_row("SELECT id FROM directs
                WHERE project_id=$1 AND release_agent AND NOT deleted
                ORDER BY (root_command_id IS NOT NULL) DESC,created_ms DESC,id LIMIT 1",
                [project_id.to_string()],|r|r.get(0)).optional()?;
            let mut direct = match existing {
                Some(id)=>load(tx,id.parse().map_err(|_|StoreError::Internal)?)?,
                None=>insert(tx, project_id, true)?,
            };
            if direct.state==DirectState::Archived {
                direct.state=DirectState::Open;
                save(tx,&direct)?;
                event(tx,"direct.state",direct.id.to_string(),&direct)?;
            }
            tx.execute("INSERT INTO release_agents(project_id,direct_id) VALUES($1,$2)",
                params![project_id.to_string(), direct.id.to_string()])?;
            super::factory_engineer::restore_context(tx,&mut direct)?;
            Ok(direct)
        })
    }

    pub fn prompt_direct(&self, id: CommandId, body: PromptDirect) -> Result<Direct> {
        self.prompt_direct_with_runner_support(id, body, true)
    }

    pub fn delete_direct(&self, id: CommandId, body: DeleteDirect) -> Result<Direct> {
        self.mutate(body.request_id, &format!("direct.delete/{id}"), &body, |tx| {
            let direct = load(tx, id)?;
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
            // Same writer transaction as the stop: whichever arrives first,
            // this exact prompt can never be admitted after cancellation.
            if tx.query_row("SELECT EXISTS(SELECT 1 FROM direct_prompt_cancellations
                WHERE direct_id=$1 AND prompt_request_id=$2)",
                params![id.to_string(),body.request_id.to_string()], |r|r.get::<_,bool>(0))? {
                return Ok(direct);
            }
            if direct.release_agent {
                let canonical:String=tx.query_row("SELECT direct_id FROM release_agents WHERE project_id=$1",
                    [direct.project_id.to_string()],|r|r.get(0))?;
                direct=load(tx,canonical.parse().map_err(|_|StoreError::Internal)?)?;
            }
            reconcile_current(tx, &direct)?;
            if require_idle && busy(tx,&direct)? {return Err(StoreError::WorkConflict);}
            if direct.state == DirectState::Archived && !direct.release_agent {
                return Err(StoreError::WorkConflict);
            }
            direct.state = DirectState::Open;
            validate_turn(&body)?;
            let project = project(tx, direct.project_id)?;
            if direct.release_agent {
                if let Some(command) = super::project_agents::engineer_deletion(tx, direct.project_id)? {
                    // Clearing is asynchronous. Accept inputs durably, but do
                    // not create a replacement native session before deletion.
                    super::workflow_storage::insert_queued_prompt(tx, command,
                        &PromptSession {request_id:body.request_id,prompt:body.prompt.clone(),
                            images:body.images.clone(),files:body.files.clone()},Some(direct.id))?;
                    if direct.selection.is_none() {
                        direct.selection=Some(body.selection.clone().unwrap_or(DirectSelection {
                            runner_id:super::factory_merger::actor(),model:None,optional_mcps:None,
                        }));
                        save(tx,&direct)?;
                    }
                    event(tx,"direct.prompted",direct.id.to_string(),&direct)?;
                    return Ok(direct);
                }
                super::factory_engineer::prompt(tx,&mut direct,&body)?;
                return Ok(direct);
            }
            if direct.selection.is_some() != body.selection.is_none() {
                return Err(StoreError::Invalid("Chat settings can only be set on the first prompt"));
            }
            if tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE id=$1)",
                [prompt_command_id(body.request_id).to_string()], |r| r.get::<_, bool>(0))? {
                return Err(StoreError::RequestConflict);
            }
            if direct.current_command_id.is_some() {
                let input = PromptSession { request_id: body.request_id, prompt: body.prompt.clone(),
                    images: body.images.clone(), files: body.files.clone() };
                queue_followup(tx, &mut direct, &input)?;
                return Ok(direct);
            }
            let mut pinned_mcps = None;
            if let Some(selection) = &body.selection {
                validate_chat_runner(tx, &project, selection.runner_id, runner_supports_directs)?;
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
                direct.selection = Some(DirectSelection {
                    runner_id: selection.runner_id,
                    model: Some(model),
                    optional_mcps: Some(optional),
                });
            }
            let turn = Turn { request_id: Some(body.request_id), prompt: body.prompt.clone(),
                images: body.images.clone(), files: body.files.clone(), mcps: pinned_mcps };
            // Chats start a native session directly in the existing checkout.
            // Workspace preparation and its pending-turn handoff are Factory work.
            enqueue_turn(tx, &mut direct, turn)?;
            save(tx, &direct)?;
            event(tx, "direct.prompted", id.to_string(), &direct)?;
            Ok(direct)
        });
        if result.is_ok() { self.wake_scheduler(); }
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

/// Shared by the Direct endpoint and native-inbox admission racing a turn's
/// seal/result. The caller's transaction also owns the immutable request receipt.
pub(super) fn queue_followup(tx: &Transaction<'_>, direct: &mut Direct, input: &PromptSession) -> Result<()> {
    let current = direct.current_command_id.ok_or(StoreError::WorkConflict)?;
    super::workflow_storage::insert_queued_prompt(tx, current, input, Some(direct.id))?;
    advance(tx, direct)?;
    save(tx, direct)?;
    direct.queue_wait=load(tx,direct.id)?.queue_wait;
    event(tx, "direct.prompted", direct.id.to_string(), direct)?;
    Ok(())
}

fn requested_archive_state(state: DirectState, archived: bool, release_agent: bool) -> Result<DirectState> {
    if release_agent { return Err(StoreError::Invalid("Project Engineer cannot be archived here")); }
    match (state, archived) {
        (_, true) => Ok(DirectState::Archived),
        (DirectState::Archiving, false) => Ok(DirectState::Open),
        (DirectState::Archived, false) => Err(StoreError::Invalid("Archived chats are read-only")),
        _ => Ok(state),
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

pub(super) fn validate_conversion(tx: &Transaction<'_>, direct_id: CommandId, project_id: ProjectId, source: Option<CommandId>, with_changes: bool) -> Result<(Direct, Option<CommandId>)> {
    let direct = load(tx, direct_id)?;
    if direct.project_id != project_id || direct.release_agent || direct.state == DirectState::Archived {
        return Err(StoreError::WorkConflict);
    }
    logic::validate_follow_up(with_changes).map_err(StoreError::Invalid)?;
    if busy(tx, &direct)? {
        return Err(StoreError::Invalid("Warte, bis der laufende OpenCode-Turn beendet ist."));
    }
    requested_archive_state(direct.state, true, direct.release_agent)?;
    let _ = source;
    Ok((direct, None))
}

pub(super) fn finish_conversion(tx: &Transaction<'_>, mut direct: Direct, ticket: &Ticket, snapshot: Option<CommandId>) -> Result<()> {
    tx.execute("INSERT INTO direct_result_intents(direct_id,ticket_id,snapshot_command_id) VALUES($1,$2,$3)",
        params![direct.id.to_string(),ticket.id.to_string(),snapshot.map(|c|c.to_string())])?;
    direct.state = DirectState::Archived;
    direct.decision_pending = false;
    save(tx, &direct)?;
    event(tx, "direct.state", direct.id.to_string(), &direct)?;
    Ok(())
}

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
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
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
        let db = self.0.read().map_err(|_|StoreError::Internal)?;
        let ticket: Option<String> = db.query_row("SELECT r.ticket_id FROM direct_result_intents r JOIN tickets t ON t.id=r.ticket_id
            WHERE r.direct_id=$1 ORDER BY t.created_ms DESC, r.ticket_id DESC LIMIT 1",[id.to_string()], |r|r.get(0)).optional()?;
        ticket.map(|key|key.parse().map_err(|_|StoreError::Internal)).transpose()
    }
}

fn role(direct: &Direct) -> &'static str {
    if direct.release_agent { release_protocol::AGENT_ROLE } else { ROLE }
}

fn insert(tx: &Transaction<'_>, project_id: ProjectId, release_agent: bool) -> Result<Direct> {
    let mut direct = Direct { queue_wait: None, decision_pending: false, id: CommandId::new(), reference: None, project_id, release_agent, state: DirectState::Open,
        created_unix_ms: crate::unix_ms(), stream_id: None, selection: None, root_command_id: None,
        current_command_id: None, preparation_failed: false };
    super::workflow_storage::save_direct(tx, &direct)?;
    if !release_agent {
        // The unique index is authoritative. Candidate generation is bounded,
        // and the full random UUID is a collision-free fallback for this ID.
        for candidate in std::iter::once(direct.id).chain((0..7).map(|_| CommandId::new())) {
            let reference = format!("YOLO-{}", &candidate.to_string()[..6]);
            if tx.execute("UPDATE directs SET reference=$2 WHERE id=$1
                AND NOT EXISTS(SELECT 1 FROM directs WHERE reference=$2)", params![direct.id.to_string(), reference])? == 1 {
                direct.reference = Some(reference);
                break;
            }
        }
        if direct.reference.is_none() {
            let reference = format!("YOLO-{}", direct.id.to_string().replace('-', ""));
            tx.execute("UPDATE directs SET reference=$2 WHERE id=$1", params![direct.id.to_string(), reference])?;
            direct.reference = Some(reference);
        }
    }
    event(tx, "direct.created", direct.id.to_string(), &direct)?;
    Ok(direct)
}

pub(super) fn list(db: &Connection, project: Option<ProjectId>) -> Result<Vec<Direct>> {
    super::workflow_storage::list_directs(db, project)
}

/// Project attention from existing command/archived-message facts, not a second
/// mutable flag. Restrict reads to the selected current, completed turns.
pub(super) fn completed_decisions(db: &Connection, ids: &[String]) -> Result<BTreeSet<String>> {
    let _timing=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Decisions);
    let mut pending = BTreeSet::new();
    if ids.is_empty() { return Ok(pending); }
    let mut stmt = db.prepare(DECISION_FACTS_SQL)?;
    let rows = stmt.query_map([ids.to_vec()], |r| Ok((
        r.get::<_, String>(0)?, r.get::<_, Option<Vec<u8>>>(1)?,
        r.get::<_, bool>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, bool>(4)?)))?;
    for row in rows {
        let (id, summary, stopped, text, needs_input) = row?;
        let summary = summary.map(String::from_utf8).transpose().map_err(|_| StoreError::Internal)?;
        if summary.as_deref().is_some_and(|text| suggestion(text).is_some())
            || factory_protocol::directs::assistant_decision(stopped, text.as_deref().unwrap_or(""), needs_input) {
            pending.insert(id);
        }
    }
    Ok(pending)
}

// One set-based query for every selected chat. Only assistant text needed for
// Markdown offers and the two signal scalars are read, never tool outputs,
// attachments, native layouts, reasoning or complete native messages.
const DECISION_FACTS_SQL: &str = "WITH turns AS MATERIALIZED (
    SELECT c.id,p.message_id,p.summary_utf8 FROM commands c
    JOIN command_progress p ON p.command_id=c.id
    WHERE c.id=ANY($1::text[]) AND (c.state='succeeded'
        OR c.state='accepted' AND p.phase IN ('finalizing','succeeded'))
), latest AS MATERIALIZED (
    SELECT DISTINCT ON (m.command_id,m.message_id) m.command_id,m.message_id,m.sequence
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
        AND position(convert_to('yoloforge://direct/','UTF8') in t.summary_utf8)>0
        THEN t.summary_utf8 END,false,NULL::text,false
FROM turns t LEFT JOIN boundary b ON b.command_id=t.id
LEFT JOIN headers anchor ON anchor.command_id=t.id AND anchor.message_id=t.message_id
UNION ALL SELECT t.id,NULL::bytea,
    COALESCE(h.finish_utf8=convert_to('stop','UTF8'),false),
    CASE WHEN h.finish_utf8=convert_to('stop','UTF8') AND EXISTS (
        SELECT 1 FROM archive_native_content candidate WHERE candidate.sequence=h.sequence
            AND candidate.type_utf8=convert_to('text','UTF8')
            AND position(convert_to('yoloforge://direct/','UTF8') in candidate.text_utf8)>0) THEN (
        SELECT string_agg(convert_from(part.text_utf8,'UTF8'), E'\\n' ORDER BY part.position_0)
        FROM archive_native_content part WHERE part.sequence=h.sequence
            AND part.type_utf8=convert_to('text','UTF8')) END,
    EXISTS(SELECT 1 FROM archive_native_content part
        JOIN archive_native_content_tool_payload state ON state.sequence=part.sequence AND state.position_0=part.position_0
            AND state.parent_signed IS NULL AND state.key_utf8=convert_to('state','UTF8')
        JOIN archive_native_content_tool_payload status ON status.sequence=state.sequence AND status.position_0=state.position_0
            AND status.parent_signed=state.position_1 AND status.key_utf8=convert_to('status','UTF8')
            AND status.text_utf8=convert_to('completed','UTF8')
        JOIN archive_native_content_tool_payload input ON input.sequence=state.sequence AND input.position_0=state.position_0
            AND input.parent_signed=state.position_1 AND input.key_utf8=convert_to('input','UTF8')
        JOIN archive_native_content_tool_payload attention ON attention.sequence=input.sequence AND attention.position_0=input.position_0
            AND attention.parent_signed=input.position_1 AND attention.key_utf8=convert_to('status','UTF8')
            AND attention.text_utf8=convert_to('needs_input','UTF8')
        WHERE part.sequence=h.sequence AND part.type_utf8=convert_to('tool','UTF8')
            AND part.name_utf8=convert_to('factory_turn_signal','UTF8'))
FROM turns t JOIN assistants h ON h.command_id=t.id";

#[test]
fn stateless_navigation_decisions_do_not_reconstruct_or_query_each_chat() {
    assert!(DECISION_FACTS_SQL.contains("c.id=ANY($1::text[])"));
    assert!(DECISION_FACTS_SQL.contains("m.child_session_id IS NULL"));
    assert!(DECISION_FACTS_SQL.contains("msg_factory_signal_"));
    assert!(DECISION_FACTS_SQL.contains("anchor.message_id=t.message_id"));
    for detail in ["load_layout", "archive_messages_by_sequences", "output_utf8", "reasoning"] {
        assert!(!DECISION_FACTS_SQL.contains(detail));
    }
}

fn project(tx: &Transaction<'_>, id: ProjectId) -> Result<Project> {
    super::relational::load_project(tx,id)
}

fn load(tx: &Transaction<'_>, id: CommandId) -> Result<Direct> {
    super::workflow_storage::load_direct(tx, id)
}

fn save(tx: &Transaction<'_>, direct: &Direct) -> Result<()> {
    super::workflow_storage::save_direct(tx, direct)
}

pub(super) fn reset_deleted_engineer(tx: &Transaction<'_>, project: ProjectId) -> Result<()> {
    for mut direct in super::workflow_storage::engineer_cleanup_directs(tx, project)? {
        let Some(root) = direct.root_command_id else { continue; };
        if !retire_deleted_engineer_context(&mut direct, super::project_agents::deleting(tx, root)?) { continue; }
        save(tx, &direct)?;
        event(tx, "direct.state", direct.id.to_string(), &direct)?;
    }
    Ok(())
}

pub(super) fn retire_deleted_engineer_context(direct: &mut Direct, deleted: bool) -> bool {
    if !direct.release_agent || direct.root_command_id.is_none() || !deleted { return false; }
    reset_engineer_session(direct);
    true
}

pub(super) fn reset_engineer_session(direct: &mut Direct) {
    direct.root_command_id = None;
    direct.current_command_id = None;
    direct.decision_pending = false;
    direct.stream_id = None;
    direct.selection = None;
    direct.preparation_failed = false;
    direct.state = DirectState::Open;
}

#[test]
fn stateless_engineer_cleanup_retires_all_old_pointers_and_refuses_deleted_context_recovery() {
    let project = ProjectId::new();
    let make_direct = || Direct {
        queue_wait: None, decision_pending: true, id: CommandId::new(), reference: None,
        project_id: project, release_agent: true, state: DirectState::Open, created_unix_ms: 10,
        stream_id: Some(StreamId::new()),
        selection: Some(DirectSelection { runner_id: RunnerId::new(), model: None, optional_mcps: None }),
        root_command_id: Some(CommandId::new()), current_command_id: Some(CommandId::new()),
        preparation_failed: false,
    };
    let mut historical = make_direct();
    let mut canonical = make_direct();
    let mut unrelated = make_direct();
    unrelated.release_agent = false;
    let deleted = std::collections::BTreeSet::from([
        historical.root_command_id.unwrap(), canonical.root_command_id.unwrap(),
    ]);
    let old_root = historical.root_command_id.unwrap();
    for direct in [&mut historical, &mut canonical] {
        let identity = (direct.id, direct.project_id, direct.created_unix_ms);
        let deleting = deleted.contains(&direct.root_command_id.unwrap());
        assert!(retire_deleted_engineer_context(direct, deleting));
        assert_eq!((direct.id, direct.project_id, direct.created_unix_ms), identity);
        assert!(direct.root_command_id.is_none() && direct.current_command_id.is_none());
        assert!(direct.stream_id.is_none() && direct.selection.is_none());
        assert!(!direct.decision_pending);
    }
    assert!(!retire_deleted_engineer_context(&mut unrelated, true));
    assert!(unrelated.root_command_id.is_some(), "ordinary chats are outside Engineer cleanup");

    // Recovering an old owner mapping must not override its durable deletion
    // receipt. This is the same retirement used before restore_context's
    // early return for an already-populated root.
    historical.root_command_id = Some(old_root);
    historical.current_command_id = Some(old_root);
    assert!(retire_deleted_engineer_context(&mut historical, deleted.contains(&old_root)));
    assert!(historical.root_command_id.is_none() && historical.current_command_id.is_none());
    assert!(!retire_deleted_engineer_context(&mut historical, true), "repeated cleanup is idempotent");

    let mut live = make_direct();
    assert!(!retire_deleted_engineer_context(&mut live, false));
    assert!(live.root_command_id.is_some(), "an undeleted context must remain attached");
}

#[test]
fn stateless_engineer_cleanup_resets_session_without_replacing_the_direct() {
    let mut direct = Direct { queue_wait: None, decision_pending: false, id: CommandId::new(), reference: None, project_id: ProjectId::new(),
        release_agent: true, state: DirectState::Archived, created_unix_ms: 10,
        stream_id: Some(StreamId::new()),
        selection: Some(DirectSelection { runner_id: RunnerId::new(), model: None, optional_mcps: None }),
        root_command_id: Some(CommandId::new()),
        current_command_id: Some(CommandId::new()), preparation_failed: true };
    let identity = (direct.id, direct.project_id, direct.created_unix_ms);
    reset_engineer_session(&mut direct);
    assert_eq!((direct.id, direct.project_id, direct.created_unix_ms), identity);
    assert!(direct.release_agent);
    assert_eq!(direct.state, DirectState::Open);
    assert!(direct.root_command_id.is_none() && direct.current_command_id.is_none());
    assert!(direct.stream_id.is_none() && direct.selection.is_none());
    assert!(!direct.preparation_failed);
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

pub(super) fn chat_workspace(db: &Connection, project: &Project, runner: RunnerId) -> Result<WorkspaceSpec> {
    let root: Option<String> = db.query_row(
        "SELECT workspace_path FROM runner_identities WHERE id=$1 AND NOT removed",
        [runner.to_string()], |row| row.get(0)).optional()?.flatten();
    root.as_deref().and_then(|root| logic::chat_workspace(project, runner, root))
        .ok_or(StoreError::Invalid("Der gewählte Runner meldet kein absolutes Arbeitsverzeichnis. Runner aktualisieren und neu verbinden."))
}

fn validate_chat_runner(db: &Connection, project: &Project, runner: RunnerId, supports_chats: bool) -> Result<()> {
    if !supports_chats {
        return Err(StoreError::Invalid("Runner does not support chats"));
    }
    chat_workspace(db, project, runner)?;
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
    if direct.release_agent && prepare.runner_id == super::factory_merger::actor() {
        super::factory_engineer::track(tx,direct,prepare.id)?;
    }
    Ok(())
}

pub(super) fn enqueue_turn(tx: &Transaction<'_>, direct: &mut Direct, turn: Turn) -> Result<()> {
    let stream_id = direct.stream_id.ok_or(StoreError::Internal)?;
    let owner = super::work::stream(tx, stream_id)?;
    let selection = direct.selection.as_ref().ok_or(StoreError::Internal)?;
    let mut previous = direct.root_command_id.and(direct.current_command_id);
    // Cancelling before pickup/session creation leaves no predecessor execution
    // to continue. Skip only those explicit facts, never infer from a phase,
    // elapsed time, missing archive, or the absence of an assistant reply.
    while let Some(id) = previous {
        let absent = tx.query_row("SELECT EXISTS(SELECT 1 FROM cancelled_prompts_without_session WHERE command_id=$1)",
            [id.to_string()], |r|r.get::<_,bool>(0))?;
        if !absent { break; }
        previous = logic::predecessor_after_cancellation(&super::command_storage::load(tx,id)?,absent);
    }
    if !direct.release_agent {
        if let Some(id) = previous {
            let project = super::relational::load_project(tx, direct.project_id)?;
            let current = chat_workspace(tx, &project, owner.runner_id)?;
            if !logic::chat_can_continue(&super::command_storage::load(tx, id)?, &current) {
                previous = None;
            }
        }
    }
    let mut skills = super::skills::selected(tx, direct.project_id)?;
    let mut mcps = if let Some(root) = direct.root_command_id {
        let first=super::command_storage::load(tx,root)?;
        let spec = first.agent_spec.ok_or(StoreError::Internal)?;
        skills = skills.for_session_prompt(&spec).ok_or(StoreError::Invalid("Chat skills are no longer granted"))?;
        McpProfile { local: spec.local_mcps, remote: spec.remote_mcps }
    } else {
        turn.mcps.ok_or(StoreError::Internal)?
    };
    let mut model = selection.model.clone();
    if let Some(root) = direct.root_command_id {
        model = super::session_options::model(tx, root)?.or(model);
        mcps = super::session_options::mcps(tx, root, direct.project_id)?.unwrap_or(mcps);
    }
    let user_prompt = if turn.prompt.trim().is_empty() { String::new() } else { turn.prompt };
    // The Engineer role lives in the native agent's system prompt. Send only
    // the user's input, on first turns and continuations alike.
    let prompt = logic::turn_prompt(&user_prompt);
    let original = (prompt != user_prompt).then_some(user_prompt);
    let mut command = Store::enqueue_with_pins(tx, stream_id, &EnqueueCommand {
        request_id: turn.request_id.unwrap_or_default(),
        expected_revision: owner.revision,
        kind: CommandKind::RunAgent,
        prompt: Some(prompt),
    }, previous, role(direct), model.as_ref(), Some((&skills, &mcps)), None, false, None)?;
    let agent = command.agent_spec.as_mut().ok_or(StoreError::Internal)?;
    agent.user_prompt = original;
    agent.files = turn.files;
    agent.images = turn.images;
    super::work::save_command(tx, &command, "pending")?;
    if super::factory_engineer::is_factory(&command) {
        super::factory_engineer::track(tx,direct,command.id)?;
    }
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

/// Retry admission on the scheduler as well as on completion. Pauses and
/// temporarily unavailable integrations must not discard an accepted prompt.
pub(super) fn advance_queued(tx: &Transaction<'_>) -> Result<()> {
    super::factory_engineer::migrate_queued(tx)?;
    // Repair historical/live projections even when no new prompt is waiting.
    // Never infer completion from an excerpt, elapsed time or attention metadata.
    let stale = super::command_storage::select(tx,
        &format!("SELECT c.id FROM commands c
         JOIN streams s ON s.id=c.stream_id
         LEFT JOIN command_results r ON r.command_id=c.id AND r.kind='agent'
         LEFT JOIN command_progress progress ON progress.command_id=c.id
            WHERE ({RECONCILE_SCOPE})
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
    let mut statement = tx.prepare("SELECT d.id FROM directs d JOIN commands c ON c.id=d.current_command_id
        JOIN active_projects p ON p.id=d.project_id
        WHERE NOT d.deleted AND d.state!='archived' AND NOT p.paused AND c.state IN ('succeeded','failed')
        AND (EXISTS(SELECT 1 FROM session_prompt_queue q WHERE q.deferred_direct_id=d.id)
            OR (((c.kind='prepare_workspace' AND (c.state='succeeded'
                    OR (d.release_agent AND d.root_command_id IS NULL AND c.runner_id=$1)))
                OR (d.release_agent AND d.root_command_id IS NULL AND c.kind='run_agent' AND c.state='failed')) AND EXISTS
                 (SELECT 1 FROM direct_pending_turns t WHERE t.direct_id=d.id)))")?;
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

#[test]
fn stateless_historical_engineer_receipts_release_project_busy_and_cleanup_fences() {
    // Regression: the visible Direct has moved to another stream, while an old
    // accepted Engineer still has its durable terminal result. Neither clearing
    // nor follow-up admission may have to revisit that old Direct in the UI.
    assert!(RECONCILE_SCOPE.contains("OR d.release_agent"));
    assert!(RECONCILE_SCOPE.contains("agent.command_id=c.id AND agent.role='release-agent'"));
    assert!(RECONCILE_SCOPE.contains("NOT d.deleted AND d.current_command_id=c.id"));
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"accepted", "created_unix_ms":1
    })).unwrap();
    let owner: Workstream = serde_json::from_value(serde_json::json!({
        "id":command.stream_id, "project_id":ProjectId::new(), "runner_id":command.runner_id,
        "ownership_epoch":1, "revision":1, "goal":"Old Engineer", "branch":"engineer",
        "status":"running", "created_unix_ms":1, "ticket_ids":[]
    })).unwrap();
    for (phase,state) in [(AgentPhase::Succeeded,CommandState::Succeeded),
        (AgentPhase::Failed,CommandState::Failed)] {
        command.state=CommandState::Accepted;
        let receipt=AgentProgress {session_id:command.session_id(),message_id:agent_message_id(command.id),
            phase,summary:"Old native turn completed".into()};
        command.agent_progress=Some(receipt.clone());
        command.result=None;
        assert_eq!(terminal_command_state(&command,&owner,false),None);
        command.result=Some(CommandOutput::Agent {agent:receipt});
        assert_eq!(terminal_command_state(&command,&owner,true),None,
            "Native questions, incomplete archives and active work remain protected");
        command.state=terminal_command_state(&command,&owner,false).unwrap();
        assert_eq!(command.state,state);
        assert!(!matches!(command.state,CommandState::Pending|CommandState::Accepted),
            "A reconciled historical turn no longer blocks project admission or clearing");
        assert!(terminal_stream_state(&command,&owner,false).is_some());
        assert_eq!(terminal_command_state(&command,&owner,false),None);
    }
}

/// Run under the same writer transaction as prompt admission. Both clients
/// recover through this path; neither has to reset the chat or replay a prompt.
pub(super) fn reconcile_current(tx: &Transaction<'_>, direct: &Direct) -> Result<()> {
    let Some(id) = direct.current_command_id else { return Ok(()); };
    let mut command = super::command_storage::load(tx, id)?;
    if direct.stream_id != Some(command.stream_id) { return Ok(()); }
    reconcile_command(tx, &mut command)?;
    reconcile_terminal_stream(tx, &command)
}

fn reconcile_command(tx: &Transaction<'_>, command: &mut RunnerCommand) -> Result<()> {
    if command.state == CommandState::Pending || command.result.is_none() { return Ok(()); }
    let owner = super::work::stream(tx, command.stream_id)?;
    let protected = super::termination::active(tx, owner.id)?
        || super::controls::load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released)
        || super::compaction::latest(tx, command.id)?.is_some_and(|c| !c.state.terminal())
        || tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1
                AND id<>$2 AND state IN ('pending','accepted'))
            OR EXISTS(SELECT 1 FROM questions WHERE command_id=$2
                AND state IN ('pending','answer_queued','rejected','unknown'))
            OR ($3 AND NOT EXISTS(SELECT 1 FROM archive_status WHERE command_id=$2 AND final_scan_complete))",
            params![owner.id.to_string(), command.id.to_string(), command.state == CommandState::Accepted],
            |r| r.get::<_, bool>(0))?;
    if let Some(progress) = terminal_agent_progress(command, &owner, protected).cloned() {
        command.agent_progress = Some(progress);
        super::command_storage::progress(tx, command)?;
        event(tx, "command.updated", command.id.to_string(), command)?;
        queue_changed(tx, command.id)?;
        return Ok(());
    }
    let Some(state) = terminal_command_state(command, &owner, protected) else { return Ok(()); };
    match super::session_prompt_queue::require_drained(tx, command.id) {
        Ok(()) => {}
        Err(StoreError::WorkConflict) => return Ok(()),
        Err(error) => return Err(error),
    }
    command.state = state;
    if let Some(CommandOutput::Agent { agent }) = &command.result {
        command.agent_progress = Some(agent.clone());
    }
    super::command_storage::save_result(tx, command)?;
    event(tx, "command.updated", command.id.to_string(), command)?;
    queue_changed(tx, command.id)?;
    Ok(())
}

fn reconcile_terminal_stream(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<()> {
    let mut owner = super::work::stream(tx, command.stream_id)?;
    // Historical Engineer receipts can settle their command, but only the last
    // command in a stream owns its terminal projection (even if all are done).
    let active = tx.query_row("SELECT EXISTS(SELECT 1 FROM commands
        WHERE stream_id=$1 AND (state IN ('pending','accepted')
            OR rowid>(SELECT rowid FROM commands WHERE id=$2)))",
        params![owner.id.to_string(), command.id.to_string()], |r| r.get::<_, bool>(0))?;
    let protected = active || super::termination::active(tx, owner.id)?
        || super::controls::load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released)
        || super::compaction::latest(tx, command.id)?.is_some_and(|c| !c.state.terminal());
    if let Some(state) = terminal_stream_state(command, &owner, protected) {
        super::work::save_stream(tx, &mut owner, state)?;
    }
    Ok(())
}

pub(super) fn advance(tx: &Transaction<'_>, direct: &mut Direct) -> Result<bool> {
    use super::workflow_storage as storage;
    reconcile_current(tx, direct)?;
    if direct.state == DirectState::Archived || busy(tx, direct)? { return Ok(false); }
    if tx.query_row("SELECT paused FROM active_projects WHERE id=$1",
        [direct.project_id.to_string()], |r| r.get::<_, bool>(0))? { return Ok(false); }
    let current = super::command_storage::load(tx, direct.current_command_id.ok_or(StoreError::Internal)?)?;
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM direct_queue_retries
        WHERE command_id=$1 AND retry_after_ms>$2)",
        params![current.id.to_string(),crate::unix_ms()],|r|r.get::<_,bool>(0))? { return Ok(false); }
    // At most one replacement preparation per batch. A second failed
    // preparation needs a new prompt before trying the same workspace again.
    let retry_preparation = current.kind == CommandKind::PrepareWorkspace && current.state == CommandState::Failed
        && tx.query_row("SELECT EXISTS(SELECT 1 FROM session_prompt_queue WHERE deferred_direct_id=$1 AND command_id=$2)",
            params![direct.id.to_string(), current.id.to_string()], |r| r.get::<_, bool>(0))?;
    // The Runner publishes from the Engineer's live checkout. Keep the
    // finished turn current until its commit has been captured.
    let awaiting_publication = direct.release_agent && current.kind == CommandKind::RunAgent
        && !super::factory_engineer::is_factory(&current)
        && current.state == CommandState::Succeeded
        && !tx.query_row("SELECT EXISTS(SELECT 1 FROM project_engineer_publications WHERE command_id=$1)",
            [current.id.to_string()], |r| r.get::<_, bool>(0))?;
    let mut next = direct.clone();
    tx.execute_batch("SAVEPOINT direct_admit")?;
    let result: Result<bool> = (|| {
        match logic::next_turn(current.kind, current.state, retry_preparation, awaiting_publication,
            next.release_agent && next.root_command_id.is_none() && super::factory_engineer::is_factory(&current)) {
            NextPrompt::Wait => return Ok(false),
            NextPrompt::RetryPreparation => {
                prepare_turn(tx, &mut next, current.stream_id, RequestId::new())?;
            }
            NextPrompt::StartFirst => {
                let Some(turn) = storage::load_direct_pending_turn(tx, next.id)? else { return Ok(false); };
                enqueue_turn(tx, &mut next, turn)?;
                storage::clear_direct_pending_turn(tx, next.id)?;
            }
            NextPrompt::StartFollowup => {
                if next.release_agent {
                    // Finish reopening the previous prompt before consuming
                    // any follow-ups already queued for the Engineer.
                    if let Some(turn) = storage::load_direct_pending_turn(tx, next.id)? {
                        enqueue_turn(tx, &mut next, turn)?;
                        storage::clear_direct_pending_turn(tx, next.id)?;
                        return Ok(true);
                    }
                }
                let Some(QueuedSessionPrompt { sequence, input }) = storage::next_direct_prompt(tx, next.id)? else { return Ok(false); };
                let mut mcps = None;
                if next.release_agent && release_protocol::unsent_agent_turn(&current) {
                    if let Some(spec) = current.agent_spec.as_ref().filter(|spec| spec.continuation.is_none()) {
                        mcps = Some(McpProfile::from_agent(spec));
                        next.root_command_id = None;
                    }
                }
                let turn = Turn { request_id: Some(input.request_id), prompt: input.prompt,
                    images: input.images, files: input.files, mcps };
                if next.release_agent && next.root_command_id.is_none() {
                    prepare_turn(tx, &mut next, current.stream_id, RequestId::new())?;
                    storage::save_direct_pending_turn(tx, next.id, &turn)?;
                } else {
                    enqueue_turn(tx, &mut next, turn)?;
                }
                storage::remove_direct_prompts(tx, next.id, Some(sequence))?;
            }
        }
        Ok(true)
    })();
    match result {
        Ok(started) => {
            tx.execute_batch("RELEASE direct_admit")?;
            if started {
                tx.execute("DELETE FROM direct_queue_retries WHERE command_id=$1",[current.id.to_string()])?;
                next.queue_wait=None;
                *direct = next;
            }
            Ok(started)
        }
        Err(error) => {
            tx.execute_batch("ROLLBACK TO direct_admit; RELEASE direct_admit")?;
            record_queue_retry(tx,current.id,&format!("{error:?}"))?;
            Ok(false)
        }
    }
}

pub(super) fn record_queue_retry(tx: &Transaction<'_>, command: CommandId, error: &str) -> Result<()> {
    let previous:Option<String>=tx.query_row("SELECT error FROM direct_queue_retries WHERE command_id=$1",
        [command.to_string()],|r|r.get(0)).optional()?;
    tx.execute("INSERT INTO direct_queue_retries(command_id,error,retry_after_ms) VALUES($1,$2,$3)
        ON CONFLICT(command_id) DO UPDATE SET error=EXCLUDED.error,retry_after_ms=EXCLUDED.retry_after_ms",
        params![command.to_string(),error,crate::unix_ms().saturating_add(5_000)])?;
    if previous.as_deref()!=Some(error) {
        queue_changed(tx,command)?;
    }
    Ok(())
}

pub(super) fn queue_changed(tx: &Transaction<'_>, command: CommandId) -> Result<()> {
    let ids=tx.prepare("SELECT id FROM directs WHERE current_command_id=$1 AND NOT deleted")?
        .query_map([command.to_string()],|r|r.get::<_,String>(0))?.collect::<pg::Result<Vec<_>>>()?;
    for id in ids {
        let direct=load(tx,id.parse().map_err(|_|StoreError::Internal)?)?;
        event(tx,"direct.state",id,&direct)?;
    }
    Ok(())
}

pub(super) fn completed(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<()> {
    let Some(mut direct) = super::workflow_storage::direct_by_stream(tx, command.stream_id)? else {
        return Ok(());
    };
    if direct.current_command_id != Some(command.id) {
        return Ok(());
    }
    if direct.release_agent && command.state==CommandState::Succeeded {
        if let Some(CommandOutput::Agent{agent})=&command.result {
            if factory_protocol::project_checks::release_request(&agent.summary).is_some() {
                tx.execute("INSERT INTO project_engineer_release_requests(command_id) VALUES($1)
                    ON CONFLICT(command_id) DO NOTHING",[command.id.to_string()])?;
            }
        }
    }
    if command.kind == CommandKind::PrepareWorkspace {
        direct.preparation_failed = true;
    }
    if direct.release_agent && matches!(&command.result, Some(CommandOutput::Agent { agent })
        if agent.phase == AgentPhase::Failed
            && matches!(agent.summary.as_str(), release_protocol::AGENT_SESSION_MISSING | release_protocol::AGENT_LOCATION_CHANGED))
        && command.agent_spec.as_ref().is_some_and(|spec| spec.continuation.is_some())
    {
        let spec = command.agent_spec.as_ref().ok_or(StoreError::Internal)?;
        // Older first turns stored the composed prompt without its original input.
        let prompt = spec.user_prompt.as_deref().unwrap_or_else(|| {
            if spec.continuation.is_none() {
                spec.prompt.strip_prefix(release_protocol::AGENT_INSTRUCTIONS)
                    .and_then(|text| text.strip_prefix("\n\n")).unwrap_or(&spec.prompt)
            } else { &spec.prompt }
        });
        let turn = Turn { request_id: None, prompt: prompt.into(), images: spec.images.clone(), files: spec.files.clone(),
            mcps: Some(McpProfile { local: spec.local_mcps.clone(), remote: spec.remote_mcps.clone() }) };
        let fallback_turn = Turn { request_id: None, prompt: turn.prompt.clone(), images: turn.images.clone(), files: turn.files.clone(), mcps: turn.mcps.clone() };
        direct.root_command_id = None;
        tx.execute_batch("SAVEPOINT release_agent_reopen")?;
        match enqueue_turn(tx, &mut direct, turn) {
            Ok(()) => tx.execute_batch("RELEASE release_agent_reopen")?,
            Err(StoreError::Invalid(_) | StoreError::WorkConflict) => {
                tx.execute_batch("ROLLBACK TO release_agent_reopen; RELEASE release_agent_reopen")?;
                direct.preparation_failed = true;
                super::workflow_storage::save_direct_pending_turn(tx, direct.id, &fallback_turn)?;
            }
            Err(e) => return Err(e),
        }
    }
    advance(tx, &mut direct)?;
    save(tx, &direct)?;
    direct.queue_wait=load(tx,direct.id)?.queue_wait;
    event(tx, "direct.state", direct.id.to_string(), &direct)?;
    Ok(())
}

pub(super) fn intent_request(
    tx: &Transaction<'_>, command: &RunnerCommand, question: &Question,
) -> Result<Option<DirectIntent>> {
    if question.external.kind != QuestionKind::Permission || question.external.payload["action"] != INTENT_APPROVAL {
        return Ok(None);
    }
    let valid_direct: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM directs WHERE stream_id=$1 AND current_command_id=$2)",
        params![command.stream_id.to_string(), command.id.to_string()], |row| row.get(0),
    )?;
    if !valid_direct || command.agent_spec.as_ref().is_none_or(|spec| spec.role != ROLE) {
        return Err(StoreError::Invalid("Only an active chat can propose an Intent"));
    }
    let intent = DirectIntent::from_permission(&question.external).ok_or(StoreError::Invalid("Invalid chat Intent"))?;
    validate_intent(&intent)?;
    Ok(Some(intent))
}

pub(super) fn save_approved_intent(
    tx: &Transaction<'_>, command: &RunnerCommand, question: &Question,
    intent: &DirectIntent, request_id: RequestId,
) -> Result<Ticket> {
    // A native answer delivery can be rejected and retried with a new request.
    // Approval has already saved the Intent even if OpenCode missed its receipt.
    let existing: Option<String> = tx.query_row("SELECT ticket_id FROM direct_intents WHERE question_id=$1",
        [question.id.to_string()], |row| row.get(0)).optional()?;
    if let Some(id) = existing {
        return super::relational::load_ticket(tx, id.parse().map_err(|_| StoreError::Internal)?);
    }
    let owner = super::work::stream(tx, command.stream_id)?;
    let ticket = super::tasks::submit_in_transaction(tx, &intent.submission(owner.project_id, request_id),
        false, None, None, None)?;
    tx.execute("INSERT INTO direct_intents(question_id,ticket_id) VALUES($1,$2)",
        params![question.id.to_string(), ticket.id.to_string()])?;
    Ok(ticket)
}

fn validate_intent(intent: &DirectIntent) -> Result<()> {
    line(&intent.title, 80)?;
    if intent.prompt.trim().is_empty() || intent.prompt.len() > 24 * 1024
        || intent.prompt.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
    {
        return Err(StoreError::Invalid("Invalid chat Intent text"));
    }
    Ok(())
}

#[test]
fn stateless_chat_runner_selection_uses_runner_storage_without_changing_project_configuration() {
    let source = RunnerId::new();
    let server = RunnerId::new();
    let checkout = std::env::temp_dir().join("laptop-project");
    let mut project: Project = serde_json::from_value(serde_json::json!({
        "id":ProjectId::new(),"revision":1,"name":"Project","repository":checkout,
        "base_branch":"main","created_unix_ms":1,
        "runner_bindings":{source.to_string():{"repository_path":checkout,"service_registration":""}}
    })).unwrap();
    let before = serde_json::to_value(&project).unwrap();
    let local = logic::chat_workspace(&project, source, "C:/runner/workspaces").unwrap();
    let remote = logic::chat_workspace(&project, server, "/srv/runner/workspaces").unwrap();
    assert_eq!(local.setup.unwrap().repository_path, format!("C:/runner/workspaces/.project-main/{}",project.id));
    let remote_path = remote.setup.unwrap().repository_path;
    assert_eq!(remote_path, format!("/srv/runner/workspaces/.project-main/{}",project.id));
    assert_eq!(serde_json::to_value(&project).unwrap(), before, "selection must not rewrite the source anchor");
    project.runner_bindings.clear();
    assert_eq!(logic::chat_workspace(&project, server, "/srv/runner/workspaces").unwrap().setup.unwrap().repository_path, remote_path);
    project.mirrors.insert(server, ProjectMirror { path: "/server/personal-project".into() });
    assert_eq!(logic::chat_workspace(&project, server, "/srv/runner/workspaces").unwrap().setup.unwrap().repository_path, remote_path,
        "Personal copies must not redirect a Chat or become an execution prerequisite");
    assert!(super::releases::checkout(&project, server).is_none(), "Chat paths must not change Release admission");
}

#[test]
fn stateless_direct_archiving_closes_manual_sessions_and_is_idempotent() {
    use DirectState::*;
    for state in [Open, Archiving, Archived] {
        assert_eq!(requested_archive_state(state, true, false).unwrap(), Archived);
    }
    assert!(requested_archive_state(Open, true, true).is_err());
    assert_eq!(requested_archive_state(Archiving, false, false).unwrap(), Open);
    assert_eq!(requested_archive_state(Open, false, false).unwrap(), Open);
    assert!(requested_archive_state(Archived, false, false).is_err());
}
