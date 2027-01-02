//! Administration is an adapter over domain mutations, not a second scheduler.
use super::*;
use factory_protocol::chat_admin::{
    Capability, ChatAdminGrant, Manage, Operation, Permission, SetGrant,
};
use serde::Deserialize;
use serde_json::{json, Value};
mod intents;

#[derive(Serialize, Deserialize)]
pub(super) struct ChatAdminGrantEvent {
    root: CommandId,
    device: Option<DeviceId>,
    request_id: RequestId,
    reason: String,
    grant: ChatAdminGrant,
}

#[derive(Serialize, Deserialize)]
pub(super) struct ChatAdminMutationEvent {
    chat_root: CommandId,
    command: CommandId,
    runner: RunnerId,
    registration: RegistrationId,
    request_id: RequestId,
    reason: String,
    operation: Operation,
}

#[derive(Serialize, Deserialize)]
pub(super) struct ChatAdminMutationReceipt {
    request_id: RequestId,
    result: Value,
}

fn allows(permissions: &[Permission], wanted: &Permission) -> bool {
    permissions.iter().any(|p| {
        p.capability == wanted.capability && (p.resource == "*" || p.resource == wanted.resource)
    })
}

fn authorized(own: &ChatAdminGrant, op: &Operation) -> bool {
    // An explicitly configured grant replaces the baseline, including revocation.
    if own.revision != Revision(0) {
        return allows(&own.permissions, &op.permission());
    }
    matches!(
        op,
        Operation::MessageIntent { .. }
            | Operation::ControlIntent { .. }
            | Operation::EditIntent { .. }
            | Operation::RetryIntent { .. }
            | Operation::CancelIntent { .. }
            | Operation::DeleteIntent { .. }
    ) || matches!(op, Operation::IntentAction {body,..}
            if matches!(body.action,IntentAction::Requeue|IntentAction::Implement))
}

fn intent_context(
    db: &Transaction<'_>,
    project: ProjectId,
    id: TicketId,
    message: Option<RequestId>,
) -> Result<Value> {
    let ticket = relational::load_ticket(db, id)?;
    require_project_scope(project, ticket.project_id)?;
    let execution=ticket.execution_command.map(|cid| {
        let c=command_storage::load(db,cid)?;
        let owner=work::stream(db,c.stream_id)?;
        require_project_scope(project,owner.project_id)?;
        Ok::<_,StoreError>(json!({"command_id":cid,"role":c.agent_spec.as_ref().map(|s|&s.role),
            "state":c.state,"stream":owner.id,"stream_revision":owner.revision,"control":controls::load(db,owner.id)?}))
    }).transpose()?;
    let delivery=message.map(|request| db.query_row("SELECT q.command_id,i.accepted_ms,i.delivered_ms,i.processed_ms,d.actual,d.pending,d.error
        FROM intent_inputs i JOIN session_prompt_queue q ON q.sequence=i.sequence
        LEFT JOIN session_prompt_deliveries d ON d.sequence=i.sequence WHERE i.ticket_id=$1 AND q.request_id=$2",
        params![id.to_string(),request.to_string()],|r|Ok(json!({"request_id":request,"command_id":r.get::<_,Option<String>>(0)?,
            "accepted_ms":r.get::<_,u64>(1)?,"delivered_ms":r.get::<_,Option<u64>>(2)?,"processed_ms":r.get::<_,Option<u64>>(3)?,
            "actual":r.get::<_,Option<String>>(4)?,"pending":r.get::<_,Option<bool>>(5)?,"error":r.get::<_,Option<String>>(6)?})))
        .optional()?.ok_or(StoreError::NotFound)).transpose()?;
    Ok(
        json!({"id":id,"key":ticket.key,"revision":ticket.revision,"status":ticket.status,"execution":execution,"delivery":delivery,
        "dependencies":scheduler::choices(db,None,Some(id))?}),
    )
}

fn delegation(
    actor: CommandId,
    target: CommandId,
    own: &[Permission],
    next: &[Permission],
) -> Result<()> {
    if actor == target
        || next
            .iter()
            .any(|p| p.capability == Capability::Grants || !allows(own, p))
    {
        return Err(StoreError::Forbidden("Chat grants cannot modify themselves, delegate grant administration or exceed the caller's permissions"));
    }
    Ok(())
}

fn root_scope(db: &Connection, project: ProjectId, root: CommandId) -> Result<()> {
    let c = command_storage::load(db, root)?;
    if c.session_root() != root || !factory_protocol::directs::is_chat(&c) {
        return Err(StoreError::Invalid(
            "Grant target must be a Chat session root",
        ));
    }
    project_scope(db, project, c.stream_id)
}

fn project_scope(db: &Connection, project: ProjectId, stream: StreamId) -> Result<()> {
    let actual = relational::load_stream(db, stream)?.project_id;
    require_project_scope(project, actual)
}

fn require_project_scope(expected: ProjectId, actual: ProjectId) -> Result<()> {
    if actual != expected {
        return Err(StoreError::Forbidden(
            "Resource does not belong to this Chat's project",
        ));
    }
    Ok(())
}

fn grant(db: &Connection, root: CommandId) -> Result<ChatAdminGrant> {
    let revision = db
        .query_row(
            "SELECT revision FROM chat_admin_grants WHERE root_id=$1",
            [root.to_string()],
            |r| r.get::<_, u64>(0),
        )
        .optional()?
        .unwrap_or(0);
    let permissions=db.prepare("SELECT capability,resource_id FROM chat_admin_permissions WHERE root_id=$1 ORDER BY capability,resource_id")?
        .query_map([root.to_string()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?
        .map(|row| {
            let (capability,resource)=row?;
            Ok(Permission {capability:serde_json::from_value(json!(capability))?,resource})
        }).collect::<Result<Vec<_>>>()?;
    Ok(ChatAdminGrant {
        revision: Revision(revision),
        permissions,
    })
}

fn no_release_command(db: &Connection, command: CommandId) -> Result<RunnerCommand> {
    let c = command_storage::load(db, command)?;
    // Include the whole stream: addressing a preparation command must not bypass
    // the fence around a release-agent continuation.
    let release: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM commands c
        JOIN command_agents a ON a.command_id=c.id WHERE c.stream_id=$1
        AND a.role='release-agent')",
        [c.stream_id.to_string()],
        |r| r.get(0),
    )?;
    if release || c.requires_target_git() {
        return Err(StoreError::Forbidden(
            "Release, deployment and target-Git execution are not covered by Chat administration",
        ));
    }
    Ok(c)
}

fn validate_permission(db: &Connection, project: ProjectId, p: &Permission) -> Result<()> {
    if p.resource == "*" {
        return Ok(());
    }
    match p.capability {
        Capability::Intents => {
            let id = p
                .resource
                .parse()
                .map_err(|_| StoreError::Invalid("Intent permission needs a UUID or *"))?;
            require_project_scope(project, relational::load_ticket(db, id)?.project_id)?;
        }
        Capability::Transitions => {
            let id = p.resource.parse().map_err(|_| {
                StoreError::Invalid("Transition permission needs a stream UUID or *")
            })?;
            project_scope(db, project, id)?;
        }
        Capability::Sessions => {
            let id = p
                .resource
                .parse()
                .map_err(|_| StoreError::Invalid("Session permission needs a command UUID or *"))?;
            let c = no_release_command(db, id)?;
            project_scope(db, project, c.stream_id)?;
        }
        Capability::Grants => root_scope(
            db,
            project,
            p.resource
                .parse()
                .map_err(|_| StoreError::Invalid("Grant permission needs a Chat root UUID or *"))?,
        )?,
        Capability::ProjectSettings | Capability::FactoryModels => {
            return Err(StoreError::Invalid(
                "Settings permissions must use resource *",
            ))
        }
    }
    Ok(())
}

fn save_grant(
    tx: &Transaction<'_>,
    project: ProjectId,
    root: CommandId,
    body: &SetGrant,
) -> Result<ChatAdminGrant> {
    root_scope(tx, project, root)?;
    line(&body.reason, 512)?;
    let previous = grant(tx, root)?;
    if previous.revision != body.expected_revision {
        return Err(StoreError::RevisionConflict(previous.revision));
    }
    if body.permissions.len() > 128
        || body
            .permissions
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != body.permissions.len()
    {
        return Err(StoreError::Invalid(
            "Supply at most 128 unique Chat administration permissions",
        ));
    }
    for p in &body.permissions {
        validate_permission(tx, project, p)?;
    }
    let revision = Revision(
        previous
            .revision
            .0
            .checked_add(1)
            .ok_or(StoreError::Internal)?,
    );
    tx.execute(
        "INSERT INTO chat_admin_grants(root_id,revision) VALUES($1,$2)
        ON CONFLICT(root_id) DO UPDATE SET revision=excluded.revision",
        params![root.to_string(), revision.0],
    )?;
    tx.execute(
        "DELETE FROM chat_admin_permissions WHERE root_id=$1",
        [root.to_string()],
    )?;
    for p in &body.permissions {
        tx.execute(
            "INSERT INTO chat_admin_permissions(root_id,capability,resource_id) VALUES($1,$2,$3)",
            params![root.to_string(), p.capability.as_str(), p.resource],
        )?;
    }
    Ok(ChatAdminGrant {
        revision,
        permissions: body.permissions.clone(),
    })
}

fn question_guard(db: &Connection, stream: StreamId) -> Result<()> {
    let waiting: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM questions q JOIN commands c ON c.id=q.command_id
        WHERE c.stream_id=$1 AND q.state IN ('pending','answer_queued','rejected','unknown'))",
        [stream.to_string()],
        |r| r.get(0),
    )?;
    require_no_user_question(waiting)
}

fn require_no_user_question(waiting: bool) -> Result<()> {
    if waiting {
        return Err(StoreError::Forbidden("Session has an outstanding user question; answer it in the original conversation before continuing"));
    }
    Ok(())
}

fn intent_questions(db: &Connection, intent: TicketId) -> Result<()> {
    let ticket = relational::load_ticket(db, intent)?;
    let streams=db.prepare("SELECT stream_id FROM stream_tickets WHERE ticket_id=$1
        UNION SELECT stream_id FROM commands WHERE id=$2 OR id=$3
        UNION SELECT c.stream_id FROM task_routing r JOIN commands c ON c.id=r.command_id WHERE r.ticket_id=$1")?
        .query_map(params![intent.to_string(),ticket.execution_command.map(|c|c.to_string()),
            ticket.requested_session.map(|c|c.to_string())],|r|r.get::<_,String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    for stream in streams {
        question_guard(db, stream.parse().map_err(|_| StoreError::Internal)?)?;
    }
    Ok(())
}

fn operation_scope(db: &Connection, project: ProjectId, op: &Operation) -> Result<()> {
    let permission = op.permission();
    validate_permission(db, project, &permission)?;
    match op {
        Operation::RetryTransition { resource, .. } | Operation::ControlStream { resource, .. } => {
            let ids = db
                .prepare("SELECT id FROM commands WHERE stream_id=$1")?
                .query_map([resource.to_string()], |r| r.get::<_, String>(0))?
                .collect::<pg::Result<Vec<_>>>()?;
            for id in ids {
                no_release_command(db, id.parse().map_err(|_| StoreError::Internal)?)?;
            }
        }
        Operation::EditIntent { resource, body } => {
            if body.task.id != Some(*resource)
                || body.task.project_id != project
                || body.task.requested_session.is_some()
            {
                return Err(StoreError::Invalid("Editing requires the existing Intent ID and this Chat's project; session conversion is not an edit"));
            }
            intent_no_release(db, *resource)?;
        }
        Operation::MessageIntent { resource, .. }
        | Operation::ControlIntent { resource, .. }
        | Operation::IntentAction { resource, .. }
        | Operation::RetryIntent { resource, .. }
        | Operation::CancelIntent { resource, .. }
        | Operation::DeleteIntent { resource, .. }
        | Operation::ReleaseOrphan { resource, .. } => {
            intent_no_release(db, *resource)?;
        }
        Operation::InterruptSession { resource, body } => {
            let c = no_release_command(db, body.command_id)?;
            project_scope(db, project, c.stream_id)?;
            if c.session_root() != *resource {
                return Err(StoreError::Forbidden(
                    "Interrupt command is not part of the selected session",
                ));
            }
        }
        _ => {}
    }
    Ok(())
}

fn intent_streams(db: &Connection, id: TicketId) -> Result<Vec<StreamId>> {
    let ticket = relational::load_ticket(db, id)?;
    db.prepare("SELECT stream_id FROM stream_tickets WHERE ticket_id=$1
        UNION SELECT stream_id FROM scheduler_runs WHERE ticket_id=$1
        UNION SELECT stream_id FROM manual_sessions WHERE ticket_id=$1
        UNION SELECT stream_id FROM commands WHERE id=$2 OR id=$3
        UNION SELECT c.stream_id FROM task_routing r JOIN commands c ON c.id=r.command_id WHERE r.ticket_id=$1")?
        .query_map(params![id.to_string(),ticket.execution_command.map(|c|c.to_string()),
            ticket.requested_session.map(|c|c.to_string())],|r|r.get::<_,String>(0))?
        .map(|r|r?.parse().map_err(|_|StoreError::Internal)).collect()
}

fn intent_no_release(db: &Connection, id: TicketId) -> Result<()> {
    for stream in intent_streams(db, id)? {
        let ids = db
            .prepare("SELECT id FROM commands WHERE stream_id=$1")?
            .query_map([stream.to_string()], |r| r.get::<_, String>(0))?
            .collect::<pg::Result<Vec<_>>>()?;
        for id in ids {
            no_release_command(db, id.parse().map_err(|_| StoreError::Internal)?)?;
        }
    }
    Ok(())
}

fn require_quiescent_assignment(tx: &Transaction<'_>, id: TicketId) -> Result<()> {
    for stream in intent_streams(tx, id)? {
        if termination::active(tx, stream)? {
            return Err(StoreError::Invalid(
                "Assignment still has a pending runtime termination; wait for its owning Runner",
            ));
        }
        for c in command_storage::select(
            tx,
            "SELECT id FROM commands WHERE stream_id=$1",
            [stream.to_string()],
        )? {
            if matches!(c.state, CommandState::Pending | CommandState::Accepted)
                || runtime_may_work(tx, &c)?
            {
                return Err(StoreError::Invalid("Assignment still has active, queued or unconfirmed native work; stop it on its owning Runner before resetting the assignment"));
            }
        }
    }
    Ok(())
}

fn runtime_may_work(tx: &Transaction<'_>, c: &RunnerCommand) -> Result<bool> {
    let stopped = termination::load(tx, c.id)?
        .is_some_and(|t| t.state == TerminationState::Stopped && t.proof.is_some());
    Ok(!stopped
        && (termination::binding(tx, c.id)?.is_some()
            || c.kind == CommandKind::RunAgent && c.state != CommandState::Succeeded))
}

// Terminal command state alone is not proof of process quiescence. Offline,
// interrupted or still-bound native work must retain its reservation.
fn orphan_safe(
    busy: bool,
    questions: bool,
    pending_turns: bool,
    runtime_live: bool,
    terminating: bool,
    other_intents: bool,
) -> Result<()> {
    let message = if busy {
        Some("Reservation still has pending or accepted Runner commands; stop those commands before releasing it")
    } else if questions {
        Some("Reservation has an outstanding user question; answer it in the original conversation")
    } else if pending_turns {
        Some(
            "Reservation still has queued session prompts; deliver or withdraw those prompts first",
        )
    } else if runtime_live {
        Some("Reservation still has a native execution without a confirmed Runner stop; finish runtime termination on the owning Runner first")
    } else if terminating {
        Some("Reservation is waiting for its owning Runner to confirm runtime termination")
    } else if other_intents {
        Some("Reservation belongs to another Intent as well; shared work cannot be released")
    } else {
        None
    };
    match message {
        Some(message) => Err(StoreError::Invalid(message)),
        None => Ok(()),
    }
}

fn release_orphan(
    tx: &Transaction<'_>,
    id: TicketId,
    b: &factory_protocol::chat_admin::ReleaseOrphan,
) -> Result<Ticket> {
    let ticket = relational::load_ticket(tx, id)?;
    let owner = work::stream(tx, b.stream)?;
    require_project_scope(ticket.project_id, owner.project_id)?;
    if owner.revision != b.expected_stream_revision {
        return Err(StoreError::RevisionConflict(owner.revision));
    }
    if !owner.ticket_ids.contains(&id) {
        return Err(StoreError::WorkConflict);
    }
    if intent_streams(tx, id)?
        .iter()
        .any(|stream| *stream != owner.id)
    {
        return Err(StoreError::Invalid("Intent has additional stream assignments; inspect and stop those owners before releasing this reservation"));
    }
    let busy:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted'))",
        [owner.id.to_string()],|r|r.get(0))?;
    let questions: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM questions q JOIN commands c ON c.id=q.command_id
        WHERE c.stream_id=$1 AND q.state IN ('pending','answer_queued','rejected','unknown'))",
        [owner.id.to_string()],
        |r| r.get(0),
    )?;
    let pending:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM deferred_manual_turns q JOIN manual_sessions m ON m.root_id=q.root_id
        WHERE m.stream_id=$1 AND q.state='pending') OR EXISTS(SELECT 1 FROM session_prompt_queue q
        JOIN commands c ON c.id=q.command_id WHERE c.stream_id=$1)",
        [owner.id.to_string()],|r|r.get(0))?;
    let commands = command_storage::select(
        tx,
        "SELECT id FROM commands WHERE stream_id=$1",
        [owner.id.to_string()],
    )?;
    let mut live = false;
    for c in commands {
        no_release_command(tx, c.id)?;
        if runtime_may_work(tx, &c)? {
            live = true;
        }
    }
    orphan_safe(
        busy,
        questions,
        pending,
        live,
        termination::active(tx, owner.id)?,
        owner.ticket_ids.iter().any(|other| *other != id),
    )?;
    // The existing requeue path releases assignments and delivers real new work.
    Store::run_intent_action_in(
        tx,
        id,
        &RunIntentAction {
            request_id: b.request_id,
            expected_revision: b.expected_revision,
            action: IntentAction::Requeue,
        },
        None,
    )
}

impl Store {
    pub(crate) fn chat_admin_grant(
        &self,
        project: ProjectId,
        root: CommandId,
    ) -> Result<ChatAdminGrant> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        root_scope(&db, project, root)?;
        grant(&db, root)
    }

    pub(crate) fn set_chat_admin_grant(
        &self,
        project: ProjectId,
        root: CommandId,
        body: SetGrant,
        device: Option<DeviceId>,
    ) -> Result<ChatAdminGrant> {
        self.mutate(body.request_id,&format!("chat.admin.grant/{project}/{root}"),&body,|tx| {
            let result=save_grant(tx,project,root,&body)?;
            event(tx,"chat.admin.grant",project.to_string(),&json!({
                "root":root,"device":device,"request_id":body.request_id,"reason":body.reason,"grant":result,
            }))?;
            Ok(result)
        })
    }

    pub(crate) fn chat_admin_context(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        command: CommandId,
        token: &str,
        stream: Option<StreamId>,
        grant_root: Option<CommandId>,
        intent: Option<TicketId>,
        message: Option<RequestId>,
    ) -> Result<Value> {
        let mut connection = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = connection.read_transaction()?;
        let (project, root) = chat_tools::chat_context(&db, runner, registration, command, token)?;
        let own = grant(&db, root)?;
        if message.is_some() && intent.is_none() {
            return Err(StoreError::Invalid("Message status requires an Intent"));
        }
        let intent = intent
            .map(|id| intent_context(&db, project, id, message))
            .transpose()?;
        let target_grant = grant_root
            .map(|target| {
                if target != root
                    && !allows(
                        &own.permissions,
                        &Permission {
                            capability: Capability::Grants,
                            resource: target.to_string(),
                        },
                    )
                {
                    return Err(StoreError::Forbidden(
                        "Explicit grant-administration permission for this Chat root is missing",
                    ));
                }
                root_scope(&db, project, target)?;
                Ok::<_, StoreError>(json!({"root":target,"grant":grant(&db,target)?}))
            })
            .transpose()?;
        let project_state = relational::load_project(&db, project)?;
        let stream=stream.map(|id| {
            project_scope(&db,project,id)?;
            let owner=work::stream(&db,id)?;
            let commands=command_storage::select(&db,"SELECT id FROM commands WHERE stream_id=$1 ORDER BY rowid DESC LIMIT 10",[id.to_string()])?;
            let runtimes=commands.iter().map(|c|Ok(json!({
                "command":c.id,"runtime":termination::binding(&db,c.id)?,"termination":termination::load(&db,c.id)?,
            }))).collect::<Result<Vec<_>>>()?;
            Ok::<_,StoreError>(json!({"stream":owner,"control":controls::load(&db,id)?,"runtimes":runtimes}))
        }).transpose()?;
        Ok(
            json!({"project":project,"root":root,"grant":own,"stream":stream,
            "target_grant":target_grant,"intent":intent,"default_intent_access":own.revision==Revision(0),
            "project_settings":{"revision":project_state.revision,"paused":project_state.paused,
                "max_sessions":project_state.max_sessions},
            "scheduler":scheduler::policy(&db,project)?,
            "model_accesses":models::factory(&db)?.map(|settings|settings.accesses),
            "project_mcps":mcp::project(&db,project)?,
            "factory_models":if allows(&own.permissions,&Permission {capability:Capability::FactoryModels,resource:"*".into()}) {
                serde_json::to_value(models::factory(&db)?)?
            } else {Value::Null},
            "contract":include_str!("../../../../docs/chat-administration.md")}),
        )
    }

    pub(crate) fn chat_admin_manage(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        command: CommandId,
        token: &str,
        request: Manage,
        supported: &[RunnerId],
    ) -> Result<Value> {
        let (project, root) = {
            let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
            let db = db_lease
                .read_transaction()
                .map_err(|_| StoreError::Internal)?;
            chat_tools::chat_context(&db, runner, registration, command, token)?
        };
        let result=self.mutate_guarded(request.operation.request_id(),&format!("chat.admin/{project}/{root}"),&request,None,
            |tx| {
                let context=chat_tools::chat_context(tx,runner,registration,command,token)?;
                if context!=(project,root) {return Err(StoreError::Forbidden("Chat context changed"));}
                let own=grant(tx,root)?;
                if !authorized(&own,&request.operation) {
                    return Err(StoreError::Forbidden("Explicit Chat administration permission for this capability and resource is missing; a Factory admin must grant it"));
                }
                operation_scope(tx,project,&request.operation)?;
                if let Operation::SetGrant {resource,body}=&request.operation {
                    delegation(root,*resource,&own.permissions,&body.permissions)?;
                }
                Ok(())
            },|tx| {
                line(&request.reason,512)?;
                let value=apply(tx,project,&request.operation,supported)?;
                let (aggregate,audit)=mutation_audit(project,root,command,runner,registration,&request);
                event(tx,"chat.admin.mutated",aggregate,&audit)?;
                Ok(ChatAdminMutationReceipt {request_id:request.operation.request_id(),result:value})
            });
        if result.is_ok() {
            self.wake_scheduler();
        }
        result.map(|receipt| json!(receipt))
    }
}

fn mutation_audit(
    project: ProjectId,
    root: CommandId,
    command: CommandId,
    runner: RunnerId,
    registration: RegistrationId,
    request: &Manage,
) -> (String, Value) {
    let permission = request.operation.permission();
    let aggregate = if permission.capability == Capability::Intents {
        permission.resource.clone()
    } else {
        project.to_string()
    };
    (
        aggregate,
        json!({
            "chat_root":root,"command":command,"runner":runner,"registration":registration,
            "request_id":request.operation.request_id(),"reason":request.reason,"operation":request.operation,
        }),
    )
}

fn apply(
    tx: &Transaction<'_>,
    project: ProjectId,
    op: &Operation,
    supported: &[RunnerId],
) -> Result<Value> {
    let value = match op {
        Operation::MessageIntent { resource, body } => {
            intent_questions(tx, *resource)?;
            let input = factory_protocol::intent_history::SubmitInput {
                request_id: body.request_id,
                prompt: body.prompt.clone(),
                images: vec![],
                files: vec![],
                delivery: PromptDelivery::Steer,
            };
            Store::submit_intent_input_in(tx, *resource, &input, supported, Some(body.command_id))?;
            json!({"command_id":body.command_id,"state":"queued"})
        }
        Operation::ControlIntent { resource, body } => {
            intent_questions(tx, *resource)?;
            let ticket = relational::load_ticket(tx, *resource)?;
            if ticket.execution_command != Some(body.command_id) {
                return Err(StoreError::WorkConflict);
            }
            let c = no_release_command(tx, body.command_id)?;
            let owner = work::stream(tx, c.stream_id)?;
            require_project_scope(project, owner.project_id)?;
            if owner.ticket_ids.as_slice() != [*resource]
                || owner.runner_id != c.runner_id
                || owner.ownership_epoch != c.ownership_epoch
                || c.kind != CommandKind::RunAgent
                || !matches!(c.state, CommandState::Pending | CommandState::Accepted)
                || tasks::deletion_stop_requested(tx, c.id)?
            {
                return Err(StoreError::WorkConflict);
            }
            let control = Store::apply_stream_control(
                tx,
                c.stream_id,
                &SetControl {
                    request_id: body.request_id,
                    expected_revision: body.expected_revision,
                    action: body.action,
                },
            )?;
            if control.command_id != Some(c.id) {
                return Err(StoreError::WorkConflict);
            }
            serde_json::to_value(control)?
        }
        Operation::IntentAction { resource, body } => {
            if body.action == IntentAction::Accept {
                return Err(StoreError::Forbidden(
                    "Solution acceptance remains an explicit user decision in the Factory",
                ));
            }
            intent_questions(tx, *resource)?;
            if matches!(body.action, IntentAction::Requeue | IntentAction::Implement) {
                require_quiescent_assignment(tx, *resource)?;
            }
            serde_json::to_value(Store::run_intent_action_in(tx, *resource, body, None)?)?
        }
        Operation::EditIntent { resource, body } => {
            intent_questions(tx, *resource)?;
            let ticket = tasks::submit_in_transaction(tx, body, None, None, None)?;
            if !ticket.draft {
                statistics::user_prompt(
                    tx,
                    body.task.request_id,
                    "intent",
                    &ticket.id.to_string(),
                )?;
            }
            serde_json::to_value(ticket)?
        }
        Operation::RetryIntent { resource, body } => {
            intent_questions(tx, *resource)?;
            let ticket = tasks::retry_failed(tx, *resource, body)?;
            agent_policy::authorize(tx, agent_policy::Repair::Intent(*resource))?;
            serde_json::to_value(ticket)?
        }
        Operation::CancelIntent { resource, body } => {
            serde_json::to_value(Store::cancel_intent_in(tx, *resource, body)?)?
        }
        Operation::DeleteIntent { resource, .. } => {
            serde_json::to_value(Store::delete_task_in(tx, *resource)?)?
        }
        Operation::ReleaseOrphan { resource, body } => {
            intent_questions(tx, *resource)?;
            serde_json::to_value(release_orphan(tx, *resource, body)?)?
        }
        Operation::RetryTransition { resource, body } => {
            question_guard(tx, *resource)?;
            serde_json::to_value(Store::retry_control_in(tx, *resource, body)?)?
        }
        Operation::ControlStream { resource, body } => {
            if body.action == ControlAction::Resume {
                question_guard(tx, *resource)?;
            }
            serde_json::to_value(Store::set_control_in(tx, *resource, body)?)?
        }
        Operation::InterruptSession { resource, body } => {
            serde_json::to_value(Store::interrupt_session_in(tx, *resource, body)?)?
        }
        Operation::TerminateCommand { resource, body } => {
            serde_json::to_value(Store::request_termination_in(tx, *resource, body)?)?
        }
        Operation::PromptSession { resource, body } => {
            let c = no_release_command(tx, *resource)?;
            question_guard(tx, c.stream_id)?;
            serde_json::to_value(Store::prompt_manual_session_in(tx, *resource, body, true)?.1)?
        }
        Operation::PauseProject { body } => {
            serde_json::to_value(Store::pause_project_in(tx, project, body)?)?
        }
        Operation::SessionLimit { body } => {
            serde_json::to_value(Store::set_session_limit_in(tx, project, body)?)?
        }
        Operation::ConfigureScheduler { body } => {
            serde_json::to_value(Store::set_scheduler_in(tx, project, body)?)?
        }
        Operation::FactoryModels { body } => {
            serde_json::to_value(Store::set_factory_models_in(tx, body)?)?
        }
        Operation::SetGrant { resource, body } => {
            serde_json::to_value(save_grant(tx, project, *resource, body)?)?
        }
    };
    Ok(value)
}

#[cfg(test)]
#[path = "../../tests/unit/store/chat_admin/tests.rs"]
mod tests;
