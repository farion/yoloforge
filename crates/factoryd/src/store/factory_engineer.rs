//! One persistent Engineer repository per project on the Factory's existing
//! executor. No Runner checkout, registration or per-turn worktree is involved.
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

fn admit(tx: &Transaction<'_>, direct: &mut Direct, body: Option<&PromptDirect>) -> Result<()> {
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
        let requested = body.and_then(|body|body.selection.as_ref()).or(direct.selection.as_ref());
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
        if !mcp::runner_ready(tx,actor,&mcps)? {
            return Err(StoreError::Invalid("Die gewählten MCPs sind auf der Factory nicht verfügbar; MCP-Freigaben für die Factory prüfen"));
        }
        let owner = Store::create_stream_in(tx,&CreateStream {
            request_id:RequestId::new(),project_id:project.id,runner_id:actor,
            goal:"Project Engineer".into(),ticket_ids:vec![],
        })?;
        direct.stream_id=Some(owner.id);
        direct.selection=Some(DirectSelection {runner_id:actor,model:Some(model),optional_mcps:Some(optional)});
        direct.root_command_id=None;
        direct.current_command_id=None;
        direct.preparation_failed=false;
        directs::prepare_turn(tx,direct,owner.id,body.map_or_else(RequestId::new,|body|body.request_id))?;
        // Keep the FIFO order of unsent inputs. Never replay a native legacy turn.
        let old_pending=workflow_storage::load_direct_pending_turn(tx,direct.id)?;
        let queued=if old_pending.is_none() {workflow_storage::next_direct_prompt(tx,direct.id)?} else {None};
        let incoming=body.map(|body|directs::Turn {request_id:Some(body.request_id),prompt:body.prompt.clone(),
            images:body.images.clone(),files:body.files.clone(),mcps:Some(mcps.clone())});
        let (mut first,consumed,remaining)=initial_turn(old_pending,queued,incoming).ok_or(StoreError::WorkConflict)?;
        first.mcps=Some(mcps);
        workflow_storage::save_direct_pending_turn(tx,direct.id,&first)?;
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
    let ids=tx.prepare("SELECT d.id FROM directs d JOIN streams s ON s.id=d.stream_id
        JOIN commands current ON current.id=d.current_command_id
        JOIN active_projects p ON p.id=d.project_id WHERE d.release_agent AND NOT d.deleted
        AND d.state='open' AND NOT p.paused AND s.runner_id<>$1
        AND (EXISTS(SELECT 1 FROM session_prompt_queue q WHERE q.deferred_direct_id=d.id)
            OR EXISTS(SELECT 1 FROM direct_pending_turns turn WHERE turn.direct_id=d.id)
            OR (current.state='pending' AND current.kind='run_agent'))
        ORDER BY d.created_ms LIMIT 16")?.query_map([FACTORY_EXECUTOR_ID],|r|r.get::<_,String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    for id in ids {
        let mut direct=workflow_storage::load_direct(tx,id.parse().map_err(|_|StoreError::Internal)?)?;
        tx.execute_batch("SAVEPOINT factory_engineer_admit")?;
        match admit(tx,&mut direct,None) {
            Ok(())=>tx.execute_batch("RELEASE factory_engineer_admit")?,
            Err(error @ (StoreError::Invalid(_) | StoreError::WorkConflict))=>{
                tx.execute_batch("ROLLBACK TO factory_engineer_admit; RELEASE factory_engineer_admit")?;
                eprintln!("Project Engineer {id}: Factory-Start wird erneut versucht: {error:?}");
            }
            Err(error)=>return Err(error),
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
