//! One persistent Engineer context per project. New contexts use the Factory's
//! executor; existing native Runner contexts continue until explicit clearing.
use super::*;
use factory_protocol::directs::{Direct, DirectSelection, PromptDirect};

pub(super) fn is_factory(command: &RunnerCommand) -> bool {
    command.runner_id == super::factory_merger::actor()
        && command.workspace_spec.as_ref().is_some_and(|spec|
            spec.branch == factory_protocol::releases::AGENT_WORKSPACE)
}

pub(super) fn track(tx: &Transaction<'_>, direct: &Direct, command: CommandId) -> Result<()> {
    tx.execute("INSERT INTO factory_merger_executions(command_id,project_id,workspace_path)
        VALUES($1,$2,'') ON CONFLICT(command_id) DO NOTHING",
        params![command.to_string(),direct.project_id.to_string()])?;
    Ok(())
}

pub(super) fn prompt(tx: &Transaction<'_>, direct: &mut Direct, body: &PromptDirect) -> Result<()> {
    admit(tx,direct,Some(body))
}

/// Repair old detached mappings without opening or replaying a native session.
/// Explicitly cleared roots have deletion receipts and are never restored.
pub(super) fn restore_context(tx: &Transaction<'_>, direct: &mut Direct) -> Result<()> {
    // Old releases may still carry a superseded Direct pointer. A deletion
    // receipt wins over that pointer, including after owner-map recovery.
    if let Some(root) = direct.root_command_id {
        if directs::retire_deleted_engineer_context(direct, sessions::closed(tx, root)?) {
            workflow_storage::save_direct(tx,direct)?;
            event(tx,"direct.state",direct.id.to_string(),direct)?;
        }
    }
    if direct.root_command_id.is_some() {return Ok(());}
    let prior:Option<String>=tx.query_row("SELECT c.id FROM commands c
        JOIN command_agents a ON a.command_id=c.id JOIN streams s ON s.id=c.stream_id
        WHERE s.project_id=$1 AND a.role='release-agent'
             AND NOT EXISTS(SELECT 1 FROM project_agent_session_deletions deletion
                 WHERE deletion.root_id=COALESCE(a.continuation_root,c.id))
             AND NOT EXISTS(SELECT 1 FROM session_closures closed
                 WHERE closed.root_command_id=COALESCE(a.continuation_root,c.id))
            AND (EXISTS(SELECT 1 FROM archive_status archive WHERE archive.command_id=c.id)
                OR EXISTS(SELECT 1 FROM events e WHERE e.aggregate_id=c.id AND e.entity_state='accepted'))
        ORDER BY (c.state IN ('accepted','pending')) DESC,c.rowid DESC LIMIT 1",
        [direct.project_id.to_string()],|r|r.get(0)).optional()?;
    let Some(prior)=prior else {return Ok(());};
    let command=command_storage::load(tx,prior.parse().map_err(|_|StoreError::Internal)?)?;
    let root=command.session_root();
    direct.root_command_id=Some(root);
    direct.current_command_id=Some(command.id);
    direct.stream_id=Some(command.stream_id);
    direct.selection=Some(DirectSelection {runner_id:command.runner_id,
        model:session_options::model(tx,root)?,optional_mcps:None});
    direct.state=factory_protocol::directs::DirectState::Open;
    direct.preparation_failed=false;
    workflow_storage::save_direct(tx,direct)?;
    event(tx,"direct.state",direct.id.to_string(),direct)?;
    Ok(())
}

fn admit(tx: &Transaction<'_>, direct: &mut Direct, body: Option<&PromptDirect>) -> Result<()> {
    restore_context(tx,direct)?;
    if direct.root_command_id.is_some() {
        // Existing Runner sessions remain continuations of their original
        // native context. Relocation is only allowed after explicit clearing.
        if let Some(body)=body {queue(tx,direct,body)?;}
        directs::advance(tx,direct)?;
        workflow_storage::save_direct(tx,direct)?;
        direct.queue_wait=workflow_storage::load_direct(tx,direct.id)?.queue_wait;
        event(tx,"direct.prompted",direct.id.to_string(),direct)?;
        return Ok(());
    }
    let actor = super::factory_merger::actor();
    let factory = direct.stream_id.map(|id| work::stream(tx,id))
        .transpose()?.is_some_and(|stream| stream.runner_id == actor);
    if !factory {
        let project = relational::load_project(tx,direct.project_id)?;
        let previous = direct.current_command_id.map(|id| command_storage::load(tx,id)).transpose()?;
        if let Some(previous) = &previous {
            tx.execute("INSERT INTO factory_engineer_origins(previous_command_id,direct_id)
                VALUES($1,$2) ON CONFLICT(previous_command_id) DO NOTHING",
                params![previous.id.to_string(),direct.id.to_string()])?;
            if let Some(turn)=unstarted_turn(previous) {
                // Pending commands cannot pass the Runner's acknowledgement
                // fence after this transaction. Already accepted turns are
                // never replayed, cancelled or relabelled here.
                workflow_storage::save_direct_pending_turn(tx,direct.id,&turn)?;
                let mut retired=previous.clone();
                retired.state=CommandState::Failed;
                retired.result=Some(CommandOutput::Agent {agent:AgentProgress {
                    session_id:retired.session_id(),message_id:agent_message_id(retired.id),phase:AgentPhase::Failed,
                    summary:"Vor dem Runner-Start zur Factory übernommen; der Originalprompt wird dort ausgeführt. Alte Dateien und Verlauf bleiben erhalten.".into(),
                }});
                work::save_command(tx,&retired,"failed")?;
                let mut owner=work::stream(tx,retired.stream_id)?;
                work::save_stream(tx,&mut owner,StreamState::Completed)?;
            }
        }
        let requested = direct.selection.as_ref().or_else(||body.and_then(|body|body.selection.as_ref()));
        let prior_model=if body.is_none_or(|body|body.selection.is_none()) {
            direct.root_command_id.map(|root|session_options::model(tx,root)).transpose()?.flatten()
        } else {None};
        let model = match prior_model.or_else(||requested.and_then(|selection| selection.model.clone())) {
            Some(model)=>model,
            None=>models::role_selection(tx,project.id,"implementer")?.unwrap_or(
                factory_protocol::models::ModelSelection {
                    access_id:project.profile.provider_id.clone(),model_id:project.profile.model_id.clone(),
                }),
        };
        models::require_available(tx,&model)?;
        models::require_runner(tx,actor,&model.access_id)?;
        let optional = match requested.and_then(|selection|selection.optional_mcps.clone()) {
            Some(ids)=>ids, None=>mcp::default_optional(tx,project.id)?,
        };
        let mcps = mcp::resolve(tx,project.id,&optional)?;
        let owner = Store::create_stream_in(tx,&CreateStream {
            request_id:RequestId::new(),project_id:project.id,runner_id:actor,
            goal:"Project Engineer".into(),ticket_ids:vec![],
        })?;
        direct.stream_id=Some(owner.id);
        direct.selection=Some(DirectSelection {runner_id:actor,model:Some(model),optional_mcps:Some(optional)});
        direct.root_command_id=None;
        direct.current_command_id=None;
        direct.preparation_failed=false;
        // Keep the FIFO order of unsent inputs. Never replay a native legacy turn.
        let old_pending=workflow_storage::load_direct_pending_turn(tx,direct.id)?;
        let queued=if old_pending.is_none() {workflow_storage::next_direct_prompt(tx,direct.id)?} else {None};
        let incoming=body.map(|body|directs::Turn {request_id:Some(body.request_id),prompt:body.prompt.clone(),
            images:body.images.clone(),files:body.files.clone(),mcps:Some(mcps.clone())});
        let (mut first,consumed,remaining)=initial_turn(old_pending,queued,incoming).ok_or(StoreError::WorkConflict)?;
        first.mcps=Some(mcps);
        // The Engineer works in Factory main, not a prepared Intent worktree.
        // Admit the actual input directly, just as on later native turns.
        directs::enqueue_turn(tx,direct,first)?;
        workflow_storage::clear_direct_pending_turn(tx,direct.id)?;
        if let Some(sequence)=consumed {
            workflow_storage::remove_direct_prompts(tx,direct.id,Some(sequence))?;
        }
        if remaining.is_some() {
            queue(tx,direct,body.ok_or(StoreError::Internal)?)?;
        }
        event(tx,"direct.state",direct.id.to_string(),direct)?;
    } else {
        if let Some(body)=body {queue(tx,direct,body)?;}
        directs::advance(tx,direct)?;
    }
    workflow_storage::save_direct(tx,direct)?;
    direct.queue_wait=workflow_storage::load_direct(tx,direct.id)?.queue_wait;
    event(tx,"direct.prompted",direct.id.to_string(),direct)?;
    Ok(())
}

fn initial_turn(saved: Option<directs::Turn>, queued: Option<QueuedSessionPrompt>, incoming: Option<directs::Turn>)
    -> Option<(directs::Turn,Option<u64>,Option<directs::Turn>)> {
    if let Some(saved)=saved {return Some((saved,None,incoming));}
    if let Some(QueuedSessionPrompt {sequence,input})=queued {
        return Some((directs::Turn {request_id:Some(input.request_id),prompt:input.prompt,
            images:input.images,files:input.files,mcps:None},Some(sequence),incoming));
    }
    incoming.map(|turn|(turn,None,None))
}

fn unstarted_turn(command: &RunnerCommand) -> Option<directs::Turn> {
    if command.runner_id==super::factory_merger::actor()
        || command.kind!=CommandKind::RunAgent || command.state!=CommandState::Pending
        || command.agent_progress.is_some() {return None;}
    let spec=command.agent_spec.as_ref()?;
    if spec.role!=factory_protocol::releases::AGENT_ROLE {return None;}
    Some(directs::Turn {request_id:None,prompt:spec.user_prompt.clone().unwrap_or_else(||spec.prompt.clone()),
        images:spec.images.clone(),files:spec.files.clone(),mcps:None})
}

pub(super) fn migrate_queued(tx: &Transaction<'_>) -> Result<()> {
    let ids=tx.prepare("SELECT d.id FROM directs d LEFT JOIN streams s ON s.id=d.stream_id
        LEFT JOIN commands current ON current.id=d.current_command_id
        JOIN active_projects p ON p.id=d.project_id WHERE d.release_agent AND NOT d.deleted
        AND d.state='open' AND NOT p.paused AND d.root_command_id IS NULL
        AND (s.runner_id IS NULL OR s.runner_id<>$1)
        AND NOT EXISTS(SELECT 1 FROM project_agent_session_deletions deletion
            JOIN commands old ON old.id=deletion.root_id JOIN streams owner ON owner.id=old.stream_id
            JOIN command_agents old_agent ON old_agent.command_id=old.id
            WHERE owner.project_id=d.project_id AND old_agent.role='release-agent' AND NOT deletion.complete)
        AND (EXISTS(SELECT 1 FROM session_prompt_queue q WHERE q.deferred_direct_id=d.id)
            OR EXISTS(SELECT 1 FROM direct_pending_turns turn WHERE turn.direct_id=d.id)
            OR (current.state='pending' AND current.kind='run_agent'))
        AND NOT EXISTS(SELECT 1 FROM direct_queue_retries retry WHERE retry.command_id=d.current_command_id AND retry.retry_after_ms>$2)
        ORDER BY d.created_ms LIMIT 16")?.query_map(params![FACTORY_EXECUTOR_ID,crate::unix_ms()],|r|r.get::<_,String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    for id in ids {
        let mut direct=workflow_storage::load_direct(tx,id.parse().map_err(|_|StoreError::Internal)?)?;
        let retry_command=direct.current_command_id;
        tx.execute_batch("SAVEPOINT factory_engineer_admit")?;
        match admit(tx,&mut direct,None) {
            Ok(())=>tx.execute_batch("RELEASE factory_engineer_admit")?,
            Err(error)=>{
                tx.execute_batch("ROLLBACK TO factory_engineer_admit; RELEASE factory_engineer_admit")?;
                eprintln!("Project Engineer {id}: Factory-Start wird erneut versucht: {error:?}");
                if let Some(command)=retry_command {
                    directs::record_queue_retry(tx,command,&format!("{error:?}"))?;
                }
            }
        }
    }
    Ok(())
}

fn queue(tx: &Transaction<'_>, direct: &Direct, body: &PromptDirect) -> Result<()> {
    workflow_storage::insert_queued_prompt(tx,direct.current_command_id.ok_or(StoreError::Internal)?,
        &PromptSession {request_id:body.request_id,prompt:body.prompt.clone(),
            images:body.images.clone(),files:body.files.clone()},Some(direct.id)).map(|_|())
}

#[test]
fn stateless_engineer_first_prompt_is_admitted_without_a_factory_worktree_preparation() {
    let source=include_str!("factory_engineer.rs");
    let admit=source.split("fn admit(").nth(1).unwrap()
        .split("fn initial_turn(").next().unwrap();
    assert!(admit.contains("directs::enqueue_turn(tx,direct,first)?"));
    assert!(admit.contains("workflow_storage::clear_direct_pending_turn(tx,direct.id)?"));
    assert!(!admit.contains("directs::prepare_turn("));
    assert!(admit.find("directs::enqueue_turn(tx,direct,first)?").unwrap()
        < admit.find("if let Some(sequence)=consumed").unwrap(),
        "Queued input may only be removed after the real turn was admitted");
    let work=include_str!("work.rs").split("let mut workspace_spec = if chat {").nth(1).unwrap()
        .split("let agent_spec = if body.kind").next().unwrap();
    assert!(work.contains("else if factory_engineer"));
    assert!(work.contains("repository_path:String::new()"));
    assert!(!admit.contains("chat_workspace"), "Engineer admission is independent of every Runner checkout");
}

/// A new conversation retires native context, never files, history or releases.
/// Stop receipts fence old execution before another turn may use the workspace.
pub(super) fn reset(tx: &Transaction<'_>, project: ProjectId, request: RequestId) -> Result<()> {
    let active=command_storage::select(tx,"SELECT c.id FROM commands c
        JOIN command_agents a ON a.command_id=c.id JOIN streams s ON s.id=c.stream_id
        WHERE s.project_id=$1 AND a.role='release-agent' AND c.state IN ('pending','accepted')",
        [project.to_string()])?;
    for command in active {
        agent_policy::stop_with_reason(tx,&command,
            "Engineer-Session auf Nutzerauftrag beendet. Workspace und bisheriger Verlauf bleiben erhalten.")?;
    }
    let roots=tx.prepare("SELECT DISTINCT ON (COALESCE(a.continuation_root,c.id))
            COALESCE(a.continuation_root,c.id),c.id FROM commands c
        JOIN command_agents a ON a.command_id=c.id JOIN streams s ON s.id=c.stream_id
        WHERE s.project_id=$1 AND a.role='release-agent'
        ORDER BY COALESCE(a.continuation_root,c.id),c.rowid DESC")?
        .query_map([project.to_string()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    for (root,last) in roots {
        let root=root.parse().map_err(|_|StoreError::Internal)?;
        let closure=SessionClosure {root_command_id:root,request_id:request,
            last_command_id:last.parse().map_err(|_|StoreError::Internal)?,
            session_id:agent_session_id(root),reason:"Neue Engineer-Session angefordert".into(),
            closed_unix_ms:crate::unix_ms()};
        if sessions::write_closure(tx,&closure,sessions::ClosureConflict::Keep)? > 0 {
            event(tx,"session.closed",root.to_string(),&closure)?;
        }
    }
    tx.execute("DELETE FROM session_prompt_queue WHERE command_id IN (
        SELECT c.id FROM commands c JOIN command_agents a ON a.command_id=c.id
        JOIN streams s ON s.id=c.stream_id WHERE s.project_id=$1 AND a.role='release-agent')",
        [project.to_string()])?;
    for mut direct in workflow_storage::engineer_cleanup_directs(tx,project)? {
        workflow_storage::remove_direct_prompts(tx,direct.id,None)?;
        workflow_storage::clear_direct_pending_turn(tx,direct.id)?;
        directs::reset_engineer_session(&mut direct);
        workflow_storage::save_direct(tx,&direct)?;
        event(tx,"direct.state",direct.id.to_string(),&direct)?;
    }
    Ok(())
}

impl Store {
    pub fn reset_project_engineer(&self, project: ProjectId, body: factory_protocol::project_agents::DeleteSessions) -> Result<()> {
        self.mutate(body.request_id,&format!("project.engineer.reset/{project}"),&body,|tx| {
            relational::load_project(tx,project)?;
            reset(tx,project,body.request_id)
        })
    }

    pub fn factory_engineer_start_ready(&self, id: CommandId) -> Result<bool> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        Ok(!db.query_row("SELECT EXISTS(SELECT 1 FROM commands current
            JOIN streams owner ON owner.id=current.stream_id JOIN streams previous ON previous.project_id=owner.project_id
            JOIN commands c ON c.stream_id=previous.id JOIN command_agents a ON a.command_id=c.id
            WHERE current.id=$1 AND c.id<>current.id AND c.runner_id=current.runner_id
                AND c.state='accepted' AND a.role='release-agent')",
            [id.to_string()],|r|r.get::<_,bool>(0))?)
    }

    pub fn reject_factory_engineer_request(&self, id: CommandId, reason: &str) -> Result<()> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let tx=connection.transaction()?;
        let command=command_storage::load(&tx,id)?;
        if !is_factory(&command) {return Err(StoreError::WorkConflict);}
        agent_policy::stop_with_reason(&tx,&command,reason)?;
        tx.commit()?;
        self.wake_scheduler();
        Ok(())
    }
}

#[test]
fn stateless_engineer_automatic_maintenance_remains_on_the_integrator() {
    let maintenance=include_str!("project_checks.rs")
        .split("pub(super) fn integrator_maintenance_tick").nth(1).unwrap()
        .split("pub(super) fn retry_failed_candidate").next().unwrap();
    assert!(maintenance.contains("super::project_merger::enqueue"));
    for engineer_entry in ["factory_engineer::","prompt_direct","release_agent(","prepare_turn("] {
        assert!(!maintenance.contains(engineer_entry));
    }
}

#[test]
fn stateless_engineer_keeps_existing_native_roots_until_explicit_clearing() {
    let source=include_str!("factory_engineer.rs").split("#[test]").next().unwrap();
    let resume=source.split("if direct.root_command_id.is_some() {").nth(2).unwrap()
        .split("let actor").next().unwrap();
    assert!(resume.contains("queue(tx,direct,body)"));
    assert!(resume.contains("directs::advance(tx,direct)"));
    assert!(resume.contains("return Ok(())"));
    assert!(!resume.contains("prepare_turn"));
    assert!(source.contains("d.root_command_id IS NULL"));
    assert!(source.contains("old_agent.role='release-agent' AND NOT deletion.complete"));
    let restore=source.split("pub(super) fn restore_context").nth(1).unwrap()
        .split("fn admit").next().unwrap();
    assert!(restore.contains("project_agent_session_deletions"));
    assert!(restore.find("retire_deleted_engineer_context").unwrap()
        < restore.find("if direct.root_command_id.is_some()").unwrap(),
        "a recovered historical pointer must be retired before the existing-root early return");
    for action in ["prepare_turn","enqueue_turn","admit(tx","queue(tx"] {
        assert!(!restore.contains(action),"Opening must not start work: {action}");
    }
}

#[test]
fn stateless_factory_engineer_is_not_an_external_runner_or_an_intent_worktree() {
    let mut command: RunnerCommand=serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":FACTORY_EXECUTOR_ID,
        "ownership_epoch":1,"kind":"prepare_workspace","state":"pending","result":null,
        "created_unix_ms":1,"workspace_spec":{
            "project_id":ProjectId::new(),"branch":factory_protocol::releases::AGENT_WORKSPACE,
            "base_branch":"main","checkpoint":null,"setup":null
        }
    })).unwrap();
    assert!(is_factory(&command));
    command.runner_id=RunnerId::new();
    assert!(!is_factory(&command));
    command.runner_id=super::factory_merger::actor();
    command.workspace_spec.as_mut().unwrap().branch="intent/worktree".into();
    assert!(!is_factory(&command));
    command.runner_id=RunnerId::new();
    command.kind=CommandKind::RunAgent;
    command.agent_spec=Some(serde_json::from_value(serde_json::json!({
        "role":factory_protocol::releases::AGENT_ROLE,"prompt":"instructions\nrepair",
        "user_prompt":"repair","profile":ExecutionProfile::default()
    })).unwrap());
    assert_eq!(unstarted_turn(&command).unwrap().prompt,"repair");
    for state in [CommandState::Accepted,CommandState::Succeeded,CommandState::Failed] {
        command.state=state;
        assert!(unstarted_turn(&command).is_none(),"Admitted or completed native inputs must never be replayed");
    }
}

#[test]
fn stateless_engineer_relocation_preserves_legacy_execution_and_unsent_queue() {
    let migration=include_str!("../../postgres/130_factory_engineer.sql");
    assert!(migration.contains("previous_command_id"));
    for destructive in ["UPDATE commands","DELETE","UPDATE streams","UPDATE directs"] {
        assert!(!migration.contains(destructive));
    }
    let source=include_str!("factory_engineer.rs").split("#[test]").next().unwrap();
    assert!(source.contains("load_direct_pending_turn"));
    assert!(source.contains("next_direct_prompt"));
    assert!(source.contains("save_direct_pending_turn"));
    assert!(!source.contains("project_sync::ready"));
    assert!(!source.contains("project_integrations"));
    assert!(!source.contains("live_automatic_runners"));
    assert!(!source.contains("interrupt"));
}

#[test]
fn stateless_engineer_initial_prompt_preserves_fifo_request_ids_and_attachments() {
    let turn=|prompt:&str|directs::Turn {
        request_id:Some(RequestId::new()),prompt:prompt.into(),
        files:vec![PromptFile {name:"note.txt".into(),mime:"text/plain".into(),data:"dGVzdA==".into()}],
        images:vec![],mcps:None,
    };
    let saved=turn("saved");
    let saved_id=saved.request_id;
    let incoming=turn("new");
    let incoming_id=incoming.request_id;
    let (first,sequence,remaining)=initial_turn(Some(saved),None,Some(incoming)).unwrap();
    assert_eq!(first.request_id,saved_id);
    assert_eq!(first.files[0].name,"note.txt");
    assert!(sequence.is_none());
    assert_eq!(remaining.unwrap().request_id,incoming_id);
    let queued=QueuedSessionPrompt {sequence:7,input:PromptSession {
        request_id:RequestId::new(),prompt:"queued".into(),images:vec![],files:vec![],
    }};
    let queued_id=queued.input.request_id;
    let (first,sequence,remaining)=initial_turn(None,Some(queued),Some(turn("new"))).unwrap();
    assert_eq!(first.request_id,Some(queued_id));
    assert_eq!(sequence,Some(7));
    assert_eq!(remaining.unwrap().prompt,"new");
    let (first,sequence,remaining)=initial_turn(None,None,Some(turn("first"))).unwrap();
    assert_eq!(first.prompt,"first");
    assert!(sequence.is_none() && remaining.is_none());
    assert!(initial_turn(None,None,None).is_none());
}
