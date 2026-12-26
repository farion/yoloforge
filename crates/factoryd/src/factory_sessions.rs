//! Native conversational execution on the Factory's existing OpenCode service.
//! Engineer and Integrator have independent workers and role-specific completion:
//! Engineer answers never depend on Git capture, integration or publication.
//! No device credential, runner registration, journal DB or child worker exists.
use anyhow::{Context,Result,ensure};
use factory_core::*;
use factory_protocol::{ReportArchive,QuestionSnapshot,AnswerDelivery,queued_prompt_message_id};
use factory_opencode::OpenCodeClient;
use factoryd::store::{Store,factory_merger::Execution};
use std::{path::Path,sync::{Arc,atomic::{AtomicBool,Ordering}},time::Duration};

fn store_error(error: impl std::fmt::Debug) -> anyhow::Error {anyhow::anyhow!("{error:?}")}

fn may_send_initial(admitted: bool, active: bool) -> bool {
    // Called only after BOTH native projections were read successfully and
    // contain no matching message. Reuse the durable message ID, never a new
    // turn ID. An HTTP attempt alone does not prove native admission.
    !admitted && !active
}

fn advance_maintenance_base(directory: &Path, branch: &str, base: &str,
    mut git: impl FnMut(&Path,&[&str])->Result<String>) -> Result<()> {
    ensure!(git(directory,&["symbolic-ref","--short","HEAD"])?==branch,
        "Merger workspace branch differs; no reset applied");
    // Never reset, stash or overwrite an earlier repair. Divergence and local
    // changes belong to the agent; only a clean ancestor can advance directly.
    if git(directory,&["status","--porcelain=v1","--untracked-files=all"])?.is_empty()
        && git(directory,&["merge-base","--is-ancestor","HEAD",base]).is_ok()
    {
        git(directory,&["merge","--ff-only",base])?;
    }
    Ok(())
}

async fn execution_archive_page(client: &OpenCodeClient, session: &str, cursor: Option<&str>,
    complete: bool) -> Result<(Vec<serde_json::Value>,Option<String>)> {
    if complete {
        client.archive_page(session,cursor).await
    } else {
        // A pagination cursor advances over identities, not message revisions.
        // Re-read the live tail so text, tool states and completion metadata
        // already seen on an earlier page continue to update.
        Ok((client.live_archive_page(session).await?,None))
    }
}

async fn archive_execution(store: &Store, client: &OpenCodeClient, execution: &Execution,
    complete: bool, blocker: Option<&str>) -> Result<()> {
    if execution.archive_complete {return Ok(());}
    let command=&execution.command;
    let session=command.session_id();
    let (mut messages,next)=execution_archive_page(client,&session,execution.archive_cursor.as_deref(),complete).await?;
    if !complete {
        include_live_prompt(client,&session,&agent_message_id(command.id),&mut messages).await?;
    }
    let captured=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as u64;
    for batch in archive_batches(&session,execution.archive_revision,captured,messages,
        complete && next.is_none(),8 * 1024 * 1024)? {
        store.report_archive(command.runner_id,command.id,ReportArchive {
            ownership_epoch:command.ownership_epoch,batch,
        }).map_err(store_error)?;
    }
    // Advance the native cursor only after every chunk was accepted. On a
    // partial failure the next pass reloads the durable archive revision and
    // replays this page; unchanged messages are deduplicated by the Store.
    store.factory_merger_receipt(command.id,true,
        next.as_deref(),blocker).map_err(store_error)?;
    Ok(())
}

fn archive_batches(session:&str,previous_revision:u64,captured:u64,
    messages:Vec<serde_json::Value>,complete:bool,max_bytes:usize) -> Result<Vec<ArchiveBatch>> {
    let mut batches=vec![];
    let mut batch=ArchiveBatch {session_id:session.into(),
        revision:previous_revision.checked_add(1).context("Archive revision overflow")?,
        captured_unix_ms:captured,messages:vec![],final_scan_complete:false};
    let mut bytes=serde_json::to_vec(&batch)?.len();
    ensure!(bytes<=max_bytes,"Archive envelope exceeds batch byte limit");
    for message in messages {
        let size=serde_json::to_vec(&message)?.len();
        let comma=usize::from(!batch.messages.is_empty());
        if !batch.messages.is_empty() && (batch.messages.len()==16 || bytes+comma+size>max_bytes) {
            let revision=batch.revision.checked_add(1).context("Archive revision overflow")?;
            batches.push(batch);
            batch=ArchiveBatch {session_id:session.into(),revision,captured_unix_ms:captured,
                messages:vec![],final_scan_complete:false};
            bytes=serde_json::to_vec(&batch)?.len();
        }
        let comma=usize::from(!batch.messages.is_empty());
        ensure!(bytes+comma+size<=max_bytes,"Single native message exceeds archive batch byte limit");
        ensure!(batch.revision<=i64::MAX as u64,"Archive revision exceeds database range");
        bytes+=comma+size;
        batch.messages.push(message);
    }
    ensure!(batch.revision<=i64::MAX as u64,"Archive revision exceeds database range");
    batch.final_scan_complete=complete;
    batches.push(batch);
    Ok(batches)
}

async fn include_live_prompt(client:&OpenCodeClient,session:&str,prompt:&str,
    messages:&mut Vec<serde_json::Value>) -> Result<()> {
    if messages.iter().any(|message|message["id"]==prompt) {return Ok(());}
    // A long turn can put its prompt outside the bounded live tail.
    // Publish its real native row too, never an invented GUI message.
    if let Some(message)=client.message(session,prompt).await? {
        ensure!(message["type"]=="user" && message["id"]==prompt,"Native prompt identity differs");
        messages.insert(0,message);
    }
    Ok(())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/factory_sessions/support/deliver_missing.rs"));

async fn deliver_missing_input(client: &OpenCodeClient, session: &str, message: &str,
    prompt: &str, queue: bool, images: &[PromptImage], files: &[PromptFile]) -> Result<bool> {
    client.reconcile_interactive_prompt(session,message,prompt,images,files,queue,false).await
}

fn validate_input(value: &serde_json::Value, prompt: &str, images: &[PromptImage], files: &[PromptFile]) -> Result<()> {
    factory_opencode::validate_prompt_input(value,prompt,images,files)
}

fn assistant_text(message: &serde_json::Value) -> Option<String> {
    if message["type"]!="assistant" {return None;}
    if let Some(text)=message["text"].as_str().filter(|text|!text.is_empty()) {
        return Some(text.into());
    }
    let text=message["content"].as_array()?.iter().filter(|part|part["type"]=="text")
        .filter_map(|part|part["text"].as_str()).collect::<Vec<_>>().join("\n");
    (!text.is_empty()).then_some(text)
}

fn git(store: &Store, execution: &Execution, path: &Path, args: &[&str]) -> Result<String> {
    let project=execution.command.workspace_spec.as_ref().context("Merger workspace missing")?.project_id;
    let (ok,text)=store.factory_merger_git(project,&execution.command,path,args).map_err(store_error)?;
    ensure!(ok,"Factory Git command failed: {}",args.first().unwrap_or(&"git"));
    Ok(text)
}

fn prepare(store: &Store, execution: &Execution) -> Result<Workspace> {
    let spec=execution.command.workspace_spec.as_ref().context("Merger workspace missing")?;
    store.capture_factory_merger_git(spec.project_id,&execution.command,|| {
        prepare_with(spec,&execution.repository,&execution.directory,|path,args|git(store,execution,path,args))
    }).map_err(store_error)?
}

fn prepare_with(spec: &WorkspaceSpec, repository: &Path, directory: &Path,
    mut git: impl FnMut(&Path,&[&str])->Result<String>) -> Result<Workspace> {
    let source=spec.setup.as_ref().context("Merger setup missing")?.repository_source
        .strip_prefix(SYNC_REPOSITORY_PREFIX).context("Merger base missing")?.to_owned();
    let parent=directory.parent().context("Merger workspace parent missing")?;
    let root=parent.parent().context("Merger workspace root missing")?;
    factory_platform::private_dir(root)?;
    factory_platform::private_dir(parent)?;
    if !directory.join(".git").exists() {
        ensure!(!directory.exists(),"Merger workspace occupied; preserve it before retrying");
        let stage=tempfile::Builder::new().prefix(".prepare-").tempdir_in(parent)?;
        git(parent,&["clone","--no-hardlinks","--no-checkout","--",
            repository.to_str().context("Git path encoding")?,stage.path().to_str().context("Git path encoding")?])?;
        git(stage.path(),&["config","user.name","YoloForge"])?;
        git(stage.path(),&["config","user.email","factory@yoloforge.invalid"])?;
        git(stage.path(),&["config","core.hooksPath","/dev/null"])?;
        git(stage.path(),&["checkout","-b",&spec.branch,&source])?;
        factory_platform::rename_noreplace(stage.path(),directory)?;
        factory_platform::sync_dir(parent)?;
    }
    let branch=git(directory,&["symbolic-ref","--short","HEAD"])?;
    ensure!(branch==spec.branch,"Merger workspace branch differs; no reset applied");
    let base=git(directory,&["rev-parse","HEAD"])?;
    ensure!(base==source,"Prepared Merger base differs; preserve the workspace before retrying");
    ensure!(git(directory,&["status","--porcelain=v1","--untracked-files=all"])?.is_empty(),
        "Prepared Merger workspace has local changes; no reset applied");
    Ok(Workspace {path:directory.to_str().context("Workspace path encoding")?.into(),branch,base_commit:base})
}

fn model_configuration(profile: &ExecutionProfile, api: &str, claude: Option<&Path>) -> Result<serde_json::Value> {
    let provider=&profile.provider_id;
    if provider==factory_protocol::models::CLAUDE_AGENT_ACCESS {
        let directory=claude.context("Claude Agent als Merger: factoryd mit --claude-agent-config-dir starten")?;
        return Ok(serde_json::json!({"$schema":"https://opencode.ai/config.json","policies":[
            {"action":"provider.use","resource":"*","effect":"deny"},
            {"action":"provider.use","resource":provider,"effect":"allow"},
            {"action":"integration.connect","resource":provider,"effect":"allow"},
            {"action":"integration.use","resource":"claude-agent#*","effect":"allow"}
        ],"providers":{provider:{"settings":{"configDir":directory}}}}));
    }
    if provider==factory_protocol::models::OPENCODE_FREE_ACCESS {
        return Ok(serde_json::json!({"$schema":"https://opencode.ai/config.json","policies":[
            {"action":"provider.use","resource":"*","effect":"deny"},
            {"action":"provider.use","resource":"opencode","effect":"allow"},
            {"action":"integration.connect","resource":"opencode","effect":"deny"},
            {"action":"integration.use","resource":"opencode#*","effect":"deny"}
        ]}));
    }
    ensure!(provider.starts_with("factory-")
        && provider.bytes().all(|c|c.is_ascii_lowercase() || c.is_ascii_digit() || c==b'-'),
        "Merger requires a Factory provider");
    if factory_opencode::native_access::integration(provider).is_some() {
        return Ok(serde_json::json!({
            "$schema":"https://opencode.ai/config.json",
            "providers":{provider:factory_opencode::native_access::provider_for_access(provider,provider,[profile.model_id.clone()])}
        }));
    }
    let package=factory_protocol::models::KeyModelProvider::from_access_id(provider)
        .map_or("@opencode/ai/providers/openai-compatible/responses",|provider|provider.runtime_package());
    // Technical native-service configuration, outside the Git checkout. The
    // credential stays in the existing Factory runtime, never in the checkout.
    Ok(serde_json::json!({
        "$schema":"https://opencode.ai/config.json",
        "providers":{provider:{
            "package":package,
            "settings":{"baseURL":format!("{api}/v1/model-gateway/{provider}"),
                "apiKey":"{env:FACTORY_MODEL_KEY}"},
            "models":{&profile.model_id:{"capabilities":{"tools":true}}}
        }}
    }))
}

fn configure(store: &Store, execution: &Execution, api: &str, claude: Option<&Path>, config_directory: &Path) -> Result<()> {
    let spec=execution.command.agent_spec.as_ref().context("Merger agent missing")?;
    let mut config=model_configuration(&spec.profile,api,claude)?;
    let parent=execution.directory.parent().context("Merger config directory missing")?;
    factory_platform::private_dir(parent)?;
    let plugin=parent.join("yoloforge-project-knowledge");
    let grants=plugin.join("knowledge-grants");
    let value_grants=plugin.join("values-grants");
    factory_platform::private_dir(&plugin)?;
    factory_platform::private_dir(&grants)?;
    factory_platform::private_dir(&value_grants)?;
    write_config_file(&plugin.join("package.json"), br#"{"name":"yoloforge-project-knowledge","type":"module","exports":"./index.js"}"#)?;
    write_config_file(&plugin.join("index.js"), b"import { Plugin } from '@opencode/plugin';\nimport { registerProjectKnowledge, registerFactoryValues } from './project-knowledge.js';\nexport default Plugin.define({id:'yoloforge.project-knowledge',async setup(ctx){await registerProjectKnowledge(ctx);await registerFactoryValues(ctx);}});\n")?;
    write_config_file(&plugin.join("project-knowledge.js"), factory_opencode::PROJECT_KNOWLEDGE_PLUGIN)?;
    let command=&execution.command;
    let file=grants.join(format!("{}.json",command.session_id()));
    let key=command.id.to_string();
    let current=std::fs::read(&file).ok().and_then(|bytes|serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    if !current.is_some_and(|value|value["command"]==key) {
        let value=match store.factory_merger_knowledge_grant(command.id).map_err(store_error)? {
            Some(grant)=>{
                ensure!(grant.session_root==command.session_root(),"Merger knowledge session differs");
                serde_json::json!({"command":key,"token":grant.token,
                    "endpoint":format!("{api}/project-knowledge-runtime/{}/{}",command.runner_id,command.id)})
            },
            None=>serde_json::json!({"command":key}),
        };
        write_config_file(&file,&serde_json::to_vec(&value)?)?;
    }
    let file=value_grants.join(format!("{}.json",command.session_id()));
    let current=std::fs::read(&file).ok().and_then(|bytes|serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    if !current.is_some_and(|value|value["command"]==key && value["analysis"].as_bool()==Some(false)) {
        let value=match store.factory_merger_value_grant(command.id).map_err(store_error)? {
            Some(grant)=>{
                ensure!(grant.session_root==command.session_root(),"Merger values session differs");
                serde_json::json!({"command":key,"token":grant.token,"publish":false,"analysis":false,
                    "endpoint":format!("{api}/values-runtime/{}/{}",command.runner_id,command.id)})
            },
            None=>serde_json::json!({"command":key,"analysis":false}),
        };
        write_config_file(&file,&serde_json::to_vec(&value)?)?;
    }
    config["plugins"]=serde_json::json!([plugin]);
    factory_opencode::token_saving::configure(&mut config,parent,None)?;
    write_location_config(config_directory,&execution.directory,&config)
}

fn write_location_config(config_directory: &Path, workspace: &Path, config: &serde_json::Value) -> Result<()> {
    let file=factory_opencode::isolated_runtime::location_config_file(config_directory,workspace)?;
    factory_platform::private_dir(file.parent().context("Missing location configuration directory")?)?;
    write_config_file(&file, &serde_json::to_vec(&config)?)
}

fn write_config_file(path: &Path, bytes: &[u8]) -> Result<()> {
    if std::fs::read(path).is_ok_and(|previous|previous==bytes) {return Ok(());}
    let parent=path.parent().context("Missing configuration directory")?;
    let mut file=tempfile::NamedTempFile::new_in(parent)?;
    factory_platform::private_file(file.path())?;
    use std::io::Write;
    file.write_all(bytes)?;file.as_file().sync_all()?;file.persist(path)?;
    factory_platform::sync_dir(parent)?;
    Ok(())
}

fn orchestrator_directories(directory: &Path) -> Result<(std::path::PathBuf,std::path::PathBuf)> {
    let parent = directory.parent().context("Factory control configuration missing")?;
    // private_dir intentionally creates only one level. Initialize the owned
    // hierarchy in order on first deployment, not just its deepest children.
    factory_platform::private_dir(parent)?;
    factory_platform::private_dir(directory)?;
    let plugin = parent.join("orchestration-tools");
    factory_platform::private_dir(&plugin)?;
    let grants = plugin.join("values-grants");
    factory_platform::private_dir(&grants)?;
    Ok((plugin,grants))
}

fn configure_orchestrator(store: &Store, execution: &Execution, api: &str,
    claude: Option<&Path>, config_directory: &Path) -> Result<()> {
    let command = &execution.command;
    let agent = command.agent_spec.as_ref().context("Orchestrator agent missing")?;
    ensure!(command.workspace_spec.is_none() && agent.local_mcps.is_empty()
        && agent.remote_mcps.is_empty(), "Orchestrator must not have a workspace or MCP profile");
    // This empty OpenCode location carries only runtime configuration. It is
    // outside every project repository and is shared by the same model profile.
    let (plugin,grants) = orchestrator_directories(&execution.directory)?;
    write_config_file(&plugin.join("package.json"),
        br#"{"name":"yoloforge-orchestration-tools","type":"module","exports":"./index.js"}"#)?;
    write_config_file(&plugin.join("index.js"), b"import { Plugin } from '@opencode/plugin';\nimport { registerFactoryValues } from './project-knowledge.js';\nimport { registerOrchestratorTools } from './orchestrator.js';\nexport default Plugin.define({id:'yoloforge.orchestrator',setup:ctx=>registerOrchestratorTools(ctx,registerFactoryValues)});\n")?;
    write_config_file(&plugin.join("project-knowledge.js"), factory_opencode::PROJECT_KNOWLEDGE_PLUGIN)?;
    write_config_file(&plugin.join("orchestrator.js"), include_bytes!("factory_orchestrator_tools.js"))?;
    let file = grants.join(format!("{}.json",command.session_id()));
    let key = command.id.to_string();
    let current = std::fs::read(&file).ok()
        .and_then(|bytes|serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    if !current.is_some_and(|value|value["command"]==key) {
        let grant = store.factory_merger_value_grant(command.id).map_err(store_error)?
            .context("Orchestrator Factory tool grant missing")?;
        ensure!(grant.session_root==command.id,"Orchestrator tool scope differs");
        write_config_file(&file,&serde_json::to_vec(&serde_json::json!({
            "command":key,"token":grant.token,"publish":false,"analysis":false,
            "endpoint":format!("{api}/values-runtime/{}/{}",command.runner_id,command.id)
        }))?)?;
    }
    let mut config = model_configuration(&agent.profile,api,claude)?;
    config["plugins"] = serde_json::json!([plugin]);
    write_location_config(config_directory,&execution.directory,&config)
}

fn orchestrator_result(messages: &[serde_json::Value], success: bool) -> String {
    if success {
        messages.iter().rev().find_map(assistant_text)
            .unwrap_or_else(||"Orchestrator returned no answer".into())
    } else {
        messages.iter().rev().find_map(|message|message.pointer("/error/message")
            .and_then(serde_json::Value::as_str).map(str::to_owned))
            .unwrap_or_else(||"Factory-Orchestrator: OpenCode-Ausführung fehlgeschlagen.".into())
    }
}

async fn orchestrator_turn(client: &OpenCodeClient, session: &str, message: &str)
    -> Result<factory_opencode::InteractiveTurn> {
    // Admission transfers custody to the durable inbox; it does not guarantee
    // execution. Recover idle accepted input just like the other Factory roles.
    // The shared helper preserves its ID and checks activity and native questions
    // before waking it; delivered prompts are never submitted again.
    client.resume_interactive_inbox(session,0,|id|id==message).await?;
    client.observe_interactive_turn(session,message).await
}

async fn run_orchestrator(store: &Store, client: &OpenCodeClient, execution: &Execution,
    api: &str, claude: Option<&Path>, gateway: &factoryd::model_gateway::Gateway,
    config_directory: &Path) -> Result<()> {
    let command = &execution.command;
    if matches!(command.state,CommandState::Succeeded|CommandState::Failed) {
        return archive_execution(store,client,execution,true,None).await;
    }
    if !store.factory_agent_start_permitted(command.id).map_err(store_error)? { return Ok(()); }
    let path = execution.directory.to_str().context("Factory control path encoding")?;
    if command.state==CommandState::Pending {
        store.factory_merger_started(command.id,path).map_err(store_error)?;
    }
    configure_orchestrator(store,execution,api,claude,config_directory)?;
    let agent = command.agent_spec.as_ref().context("Orchestrator agent missing")?;
    if factory_opencode::native_access::integration(&agent.profile.provider_id).is_some() {
        gateway.prepare_native_merger(store.clone(),&agent.profile.provider_id,path).await?;
    }
    if agent.profile.provider_id==factory_protocol::models::CLAUDE_AGENT_ACCESS {
        connect_claude_agent(client,path,&agent.profile.model_id,command.id).await?;
    }
    let session = command.session_id();
    let message = agent_message_id(command.id);
    if let Some(native) = client.session(&session).await? {
        ensure!(native["metadata"]["factory_command"]==command.id.to_string(),
            "Orchestrator native session identity differs");
    } else {
        ensure!(!execution.prompt_admitted && !execution.prompt_attempted,
            "Factory-Orchestrator: bestehende OpenCode-Session nicht erreichbar");
        client.create_session(&session,path,&command.id.to_string(),&agent.profile.provider_id,
            &agent.profile.model_id,Some(serde_json::json!([
                {"action":"*","resource":"*","effect":"deny"},
                {"action":"factory_list_runners","resource":"*","effect":"allow"}
            ])),false).await?;
    }
    let projected = client.message(&session,&message).await?;
    let inbox = client.session_items(&session,"inbox").await?;
    let queued = inbox.as_array().context("Invalid Orchestrator inbox")?
        .iter().find(|item|item["id"]==message);
    if let Some(value) = projected.as_ref().or_else(||queued.map(|item|&item["payload"])) {
        validate_input(value,&agent.prompt,&[],&[])?;
        if !execution.prompt_admitted {
            store.factory_merger_receipt(command.id,true,execution.archive_cursor.as_deref(),None)
                .map_err(store_error)?;
        }
    } else {
        ensure!(!execution.prompt_admitted,"Factory-Orchestrator: bestätigte Nachricht fehlt in OpenCode");
        store.factory_merger_prompt_attempt(command.id).map_err(store_error)?;
        let admitted = deliver_missing_input(client,&session,&message,&agent.prompt,false,&[],&[]).await?;
        store.factory_merger_receipt(command.id,admitted,execution.archive_cursor.as_deref(),
            (!admitted).then_some("prompt_unconfirmed")).map_err(store_error)?;
        return Ok(());
    }
    use factory_opencode::InteractiveTurn;
    let turn = orchestrator_turn(client,&session,&message).await?;
    if turn==InteractiveTurn::Stopped && !execution.settlement_ready {
        archive_execution(store,client,execution,false,Some("execution_idle")).await?;
        store.factory_merger_progress(command.id,AgentPhase::Finalizing,
            "Factory-Orchestrator gleicht das OpenCode-Ergebnis ab.").map_err(store_error)?;
        return Ok(());
    }
    if !turn.terminal(execution.settlement_ready) {
        archive_execution(store,client,execution,false,None).await?;
        store.factory_merger_progress(command.id,AgentPhase::Running,
            "Factory-Orchestrator wertet den Auftrag aus.").map_err(store_error)?;
        return Ok(());
    }
    let success = turn==InteractiveTurn::Succeeded;
    let messages = client.live_archive_page(&session).await?;
    store.factory_merger_finished(command.id,CommandOutput::Agent {agent:AgentProgress {
        session_id:session,message_id:message,
        phase:if success {AgentPhase::Succeeded} else {AgentPhase::Failed},
        summary:orchestrator_result(&messages,success),
    }},None).map_err(store_error)?;
    Ok(())
}

#[derive(Default)]
struct PromptAdmission {
    staging: std::sync::atomic::AtomicBool,
    cancelled: std::sync::atomic::AtomicBool,
}

async fn run_command(store: &Store, client: &OpenCodeClient, execution: &Execution, api: &str, claude: Option<&Path>,
    gateway: &factoryd::model_gateway::Gateway, mcp_gateway: &factoryd::remote_mcp::Gateway, config_directory: &Path) -> Result<()> {
    let command = &execution.command;
    if factoryd::store::factory_orchestrator::is_command(command) {
        return run_orchestrator(store,client,execution,api,claude,gateway,config_directory).await;
    }
    if command.state == CommandState::Accepted && factory_protocol::session_interruptible(command) {
        let poll = factory_protocol::SessionInterruptPoll { ownership_epoch: command.ownership_epoch, settled: None,native_session_present:None };
        let pending = tokio::task::block_in_place(|| store.poll_session_interrupt(command.runner_id, command.id, poll.clone()))
            .map_err(store_error)?;
        if pending.is_none() {
            let cancelled_before = store.factory_initial_prompt_cancelled(command.id).map_err(store_error)?;
            let generation = store.factory_session_interrupt_generation(command.id).map_err(store_error)?;
            let stop = async {
                loop {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    if !cancelled_before && store.factory_initial_prompt_cancelled(command.id).map_err(store_error)?
                        || generation != store.factory_session_interrupt_generation(command.id).map_err(store_error)? {
                        return Ok(());
                    }
                    if tokio::task::block_in_place(|| store.poll_session_interrupt(command.runner_id, command.id, poll.clone()))
                        .map_err(store_error)?.is_some() { return Ok::<_,anyhow::Error>(()); }
                }
            };
            let admission = PromptAdmission::default();
            let running = run_command_inner(store,client,execution,api,claude,gateway,mcp_gateway,Some(&admission),config_directory);
            tokio::pin!(running);
            tokio::select! {
                biased;
                result = stop => {
                    result?;
                    admission.cancelled.store(true,Ordering::SeqCst);
                    if admission.staging.load(Ordering::SeqCst) {
                        store.cancel_factory_initial_prompt(command.id).map_err(store_error)?;
                        let _ = running.await;
                    }
                },
                result = &mut running => return result,
            }
        }
        // The independent priority lane owns delivery, including while another
        // execution or archival request is blocked.
        return Ok(());
    }
    run_command_inner(store,client,execution,api,claude,gateway,mcp_gateway,None,config_directory).await
}

async fn interrupt_factory_session(store: &Store, client: &OpenCodeClient, command: &RunnerCommand) -> Result<()> {
    let initial = store.factory_merger_latest_prompt(command.id).map_err(store_error)?.is_none();
    if initial { store.cancel_factory_initial_prompt(command.id).map_err(store_error)?; }
    let session = command.session_id();
    let native = client.session(&session).await?;
    if let Some(native) = &native {
        ensure!(native["id"] == session && native["metadata"]["factory_command"] == command.session_root().to_string(),
            "Session interrupt identity differs");
        if initial { client.cancel_inbox_prompt(&session, &agent_message_id(command.id)).await?; }
    }
    let busy = native.as_ref().and_then(|n| n.pointer("/time/busy")).and_then(serde_json::Value::as_f64);
    if let Some((request, pinned)) = store.pin_factory_session_interrupt(command, busy).map_err(store_error)? {
        if native.is_some() {
            if let Some(pinned) = pinned { client.interrupt_turn_if_current(&session, pinned).await?; }
            else { client.interrupt_turn(&session).await?; }
        }
        store.poll_session_interrupt(command.runner_id, command.id,
            factory_protocol::SessionInterruptPoll { ownership_epoch:command.ownership_epoch,settled:Some(request),native_session_present:Some(native.is_some()) }).map_err(store_error)?;
    }
    Ok(())
}

async fn run_command_inner(store: &Store, client: &OpenCodeClient, execution: &Execution, api: &str, claude: Option<&Path>,
    gateway: &factoryd::model_gateway::Gateway, _mcp_gateway: &factoryd::remote_mcp::Gateway,
    admission: Option<&PromptAdmission>, config_directory: &Path) -> Result<()> {
    let command=&execution.command;
    // Historical pages are recovered after publication too. Backfill never
    // delivers a prompt or changes a terminal native result.
    if matches!(command.state,CommandState::Succeeded|CommandState::Failed) {
        return archive_execution(store,client,execution,true,None).await;
    }
    if let Some(reason)=store.factory_agent_policy_stop(command.id).map_err(store_error)? {
        if command.state==CommandState::Accepted {
            let session=command.session_id();
            if let Some(native)=client.session(&session).await? {
                ensure!(native["metadata"]["factory_command"]==command.session_root().to_string(),
                    "Policy stop native session identity differs");
                client.interrupt(&session).await?;
                if client.active(&session).await? {return Ok(());}
            }
            let output=if command.kind==CommandKind::PrepareWorkspace {
                CommandOutput::WorkspaceError {workspace_error:reason}
            } else {
                CommandOutput::Agent {agent:AgentProgress {
                    session_id:session,message_id:agent_message_id(command.id),phase:AgentPhase::Interrupted,
                    summary:reason,
                }}
            };
            store.factory_merger_finished(command.id,output,None).map_err(store_error)?;
        }
        return Ok(());
    }
    let initial_cancelled = store.factory_initial_prompt_cancelled(command.id).map_err(store_error)?;
    if initial_cancelled && store.factory_merger_latest_prompt(command.id).map_err(store_error)?.is_none() {
        return store.factory_merger_finished(command.id, CommandOutput::Agent { agent: AgentProgress {
            session_id: command.session_id(), message_id: agent_message_id(command.id),
            phase: AgentPhase::Failed, summary: "Prompt cancelled by user".into(),
        }}, None).map_err(store_error);
    }
    let spec=command.workspace_spec.as_ref().context("Merger workspace missing")?;
    let project=spec.project_id;
    let path=execution.directory.to_str().context("Workspace path encoding")?;
    if command.kind==CommandKind::RunAgent
        && !store.factory_agent_start_permitted(command.id).map_err(store_error)? {return Ok(());}
    if command.state==CommandState::Pending {
        store.factory_merger_started(command.id,path).map_err(store_error)?;
    }
    if command.kind==CommandKind::PrepareWorkspace {
        let workspace=tokio::task::block_in_place(||prepare(store,execution))?;
        store.factory_merger_finished(command.id,CommandOutput::Workspace {workspace},None).map_err(store_error)?;
        return Ok(());
    }
    configure(store,execution,api,claude,config_directory)?;
    let agent=command.agent_spec.as_ref().context("Merger agent missing")?;
    if factory_opencode::native_access::integration(&agent.profile.provider_id).is_some() {
        gateway.prepare_native_merger(store.clone(),&agent.profile.provider_id,path).await?;
    }
    if agent.profile.provider_id==factory_protocol::models::CLAUDE_AGENT_ACCESS {
        connect_claude_agent(client,&execution.directory.to_string_lossy(),&agent.profile.model_id,command.id).await?;
    }
    let session=command.session_id();
    let message=agent_message_id(command.id);
    let observed = client.session(&session).await?;
    let mut permissions=serde_json::json!([{"action":"*","resource":"*","effect":"allow"}]);
    permissions.as_array_mut().context("Invalid Factory permissions")?.push(
        serde_json::json!({"action":"shell","resource":"git push *","effect":"deny"}));
    if observed.is_none() {
        ensure!(!execution.prompt_admitted && !execution.prompt_attempted && agent.continuation.is_none(),
            "Bestehende OpenCode-Session ist nicht erreichbar; automatische Wiederholung ohne neue Session oder Prompt-Ausführung");
        client.create_session(&session,path,&command.session_root().to_string(),&agent.profile.provider_id,&agent.profile.model_id,
            Some(permissions.clone()),false).await?;
    }
    let projected=client.message(&session,&message).await?;
    let inbox=client.session_items(&session,"inbox").await?;
    let queued=inbox.as_array().context("Invalid Merger inbox")?.iter().find(|m|m["id"]==message);
    if let Some(value)=projected.as_ref().or_else(||queued.map(|m|&m["payload"])) {
        validate_input(value,&agent.prompt,&agent.images,&agent.files)?;
        if !execution.prompt_admitted {
            store.factory_merger_receipt(command.id,true,execution.archive_cursor.as_deref(),None).map_err(store_error)?;
        }
    } else if !initial_cancelled {
        // A lost receipt is reconciled against history, inbox AND active state.
        // Never replay an admitted message or interrupt an active turn.
        let active=client.active(&session).await?;
        if execution.prompt_admitted && !active {
            // A confirmed admission cannot be replayed just because a native
            // projection is missing. Keep reconciling this same command.
            store.factory_merger_progress(command.id,AgentPhase::Unknown,
                "Die angenommene OpenCode-Nachricht fehlt in Verlauf und Inbox. Der Zugriff auf dieselbe Nachrichten-ID wird automatisch erneut versucht; keine erneute Ausführung.").map_err(store_error)?;
            return Ok(());
        }
        if !may_send_initial(execution.prompt_admitted,active) {
            store.factory_merger_receipt(command.id,execution.prompt_admitted,
                execution.archive_cursor.as_deref(),Some("prompt_unconfirmed")).map_err(store_error)?;
            store.factory_merger_progress(command.id,
                if execution.prompt_admitted {AgentPhase::Running} else {AgentPhase::Starting},
                if execution.prompt_admitted {"Arbeitet"} else {factory_protocol::directs::PROMPT_DELIVERY_WAIT})
                .map_err(store_error)?;
            return Ok(());
        }
        if let Some(observed) = observed.as_ref() {
            ensure!(observed["metadata"]["factory_command"] == command.session_root().to_string(),
                "Merger session identity differs");
            if observed["model"]["providerID"] != agent.profile.provider_id || observed["model"]["id"] != agent.profile.model_id {
                ensure!(agent.continuation.is_some(), "Merger model differs from its pinned profile");
                client.set_session_model(&session,&agent.profile.provider_id,&agent.profile.model_id).await?;
            }
        }
        tokio::task::block_in_place(|| -> Result<()> {
            let mut commits=Vec::new();
            let repairs=if let Some((sequence,_,_))=personal_merger(command) {
                store.engineer_repair_commits(project,sequence).map_err(store_error)?
            } else {vec![]};
            if let Some((_,base,source))=personal_merger(command) {commits.extend([base,source]);commits.extend(repairs.iter().map(String::as_str));}
            else if let Some(base)=project_merger_base(command) {commits.push(base);}
            for oid in commits {
                git(store,execution,&execution.directory,&["fetch","--no-tags","--no-write-fetch-head","--",
                    execution.repository.to_str().context("Factory Git path encoding")?,
                    &format!("{oid}:refs/factory/inputs/{oid}")])?;
            }
            if let Some(base)=project_merger_base(command) {
                advance_maintenance_base(&execution.directory,&spec.branch,base,
                    |path,args|git(store,execution,path,args))?;
            }
            Ok(())
        })?;
        store.factory_merger_prompt_attempt(command.id).map_err(store_error)?;
        let admitted = if let Some(admission) = admission {
            admission.staging.store(true,Ordering::SeqCst);
            let admitted = client.reconcile_staged_prompt(&session,&message,&agent.prompt,&agent.images,&agent.files,false).await?;
            if admission.cancelled.load(Ordering::SeqCst)
                || store.factory_initial_prompt_cancelled(command.id).map_err(store_error)? {
                client.cancel_inbox_prompt(&session,&message).await?;
                return Ok(());
            }
            if store.poll_session_interrupt(command.runner_id,command.id,factory_protocol::SessionInterruptPoll {
                ownership_epoch:command.ownership_epoch,settled:None,native_session_present:None,
            }).map_err(store_error)?.is_some() { return Ok(()); }
            if admitted { client.steer_inbox_prompt(&session,&message).await?; }
            admission.staging.store(false,Ordering::SeqCst);
            admitted
        } else { deliver_missing_input(client,&session,&message,&agent.prompt,false,&agent.images,&agent.files).await? };
        if !admitted {
            store.factory_merger_receipt(command.id,false,execution.archive_cursor.as_deref(),
                Some("prompt_unconfirmed")).map_err(store_error)?;
            store.factory_merger_progress(command.id,AgentPhase::Starting,
                factory_protocol::directs::PROMPT_DELIVERY_WAIT).map_err(store_error)?;
            return Ok(());
        }
        store.factory_merger_receipt(command.id,true,execution.archive_cursor.as_deref(),None).map_err(store_error)?;
        return Ok(());
    }
    let mut external=Vec::new();
    for (kind,name) in [(QuestionKind::Form,"form"),(QuestionKind::Permission,"permission")] {
        let values=client.session_items(&session,name).await?;
        for value in values.as_array().context("Invalid Merger questions")? {
            external.push(ExternalQuestion {kind,external_id:value["id"].as_str().context("Question ID missing")?.into(),payload:value.clone()});
        }
    }
    let questions=store.sync_questions(command.runner_id,command.id,
        QuestionSnapshot {ownership_epoch:command.ownership_epoch,questions:external}).map_err(store_error)?;
    for question in questions.iter().filter(|q|q.state==QuestionState::AnswerQueued) {
        if let (Some(answer),Some(request))=(&question.answer,question.answer_request) {
            let state=client.reply_question(&session,question.external.kind,&question.external.external_id,answer).await?;
            store.answer_delivery(command.runner_id,question.id,AnswerDelivery {request_id:RequestId::new(),
                ownership_epoch:command.ownership_epoch,answer_request:request,state}).map_err(store_error)?;
        }
    }
    let waiting=questions.iter().any(|q|q.state!=QuestionState::Answered);
    if client.resume_interactive_inbox(&session,usize::from(waiting),
        |id| id == message || id.starts_with("msg_factory_queue_")).await? {
        if execution.settlement_ready {
            store.factory_merger_receipt(command.id,true,execution.archive_cursor.as_deref(),None).map_err(store_error)?;
        }
    }
    let target=store.factory_merger_latest_prompt(command.id).map_err(store_error)?
        .map_or_else(||message.clone(),queued_prompt_message_id);
    use factory_opencode::InteractiveTurn;
    let turn=client.observe_interactive_turn(&session,&target).await?;
    if turn==InteractiveTurn::Stopped && !execution.settlement_ready {
        // Reuse the durable retry fence. Its deadline starts at the first idle
        // observation, not at prompt creation: long turns must get the same
        // projection-settlement grace as short turns. Restarts keep this fence.
        archive_execution(store,client,execution,false,Some("execution_idle")).await?;
        if execution.archive_complete {
            store.factory_merger_receipt(command.id,true,execution.archive_cursor.as_deref(),
                Some("execution_idle")).map_err(store_error)?;
        }
        store.factory_merger_progress(command.id,AgentPhase::Finalizing,
            "Die Factory wartet auf die native Ergebnisprojektion und gleicht dieselbe Ausführung nach 30 Sekunden automatisch erneut ab.").map_err(store_error)?;
        return Ok(());
    }
    let finished=turn.terminal(execution.settlement_ready);
    // A native completed turn and the exact Git ancestry/cleanliness checks
    // authorize publication. Copying old session pages is not a Git gate.
    if !finished || waiting {
        let (phase,summary)=interactive_progress(turn,waiting);
        archive_execution(store,client,execution,false,None).await?;
        store.factory_merger_progress(command.id,phase,summary).map_err(store_error)?;
        return Ok(());
    }
    let success=turn==InteractiveTurn::Succeeded;
    let result=if success {
        let result=tokio::task::block_in_place(|| -> Result<String> {
            ensure!(git(store,execution,&execution.directory,&["symbolic-ref","--short","HEAD"])?==spec.branch,
                "Merger changed its workspace branch; no publication performed");
            ensure!(git(store,execution,&execution.directory,&["status","--porcelain=v1","--untracked-files=all"])?.is_empty(),
                "Merger left uncommitted changes; preserve work and continue in the Merger tab");
            let oid=git(store,execution,&execution.directory,&["rev-parse","HEAD"])?;
            ensure!(valid_git_oid(&oid),"Invalid Merger commit");
            if let Some((sequence,base,source))=personal_merger(command) {
                git(store,execution,&execution.directory,&["merge-base","--is-ancestor",base,&oid])?;
                git(store,execution,&execution.directory,&["merge-base","--is-ancestor",source,&oid])?;
                for repair in store.engineer_repair_commits(project,sequence).map_err(store_error)? {
                    git(store,execution,&execution.directory,&["merge-base","--is-ancestor",&repair,&oid])?;
                }
            } else if let Some(base)=project_merger_base(command) {
                git(store,execution,&execution.directory,&["merge-base","--is-ancestor",base,&oid])?;
            }
            git(store,execution,&execution.repository,&["fetch","--no-tags","--no-write-fetch-head","--",path,
                &format!("{oid}:refs/factory/commits/{oid}")])?;
            Ok(oid)
        });
        match result {
            Ok(oid)=>Some(oid),
            Err(error)=>{
                store.factory_merger_finished(command.id,CommandOutput::Agent {agent:AgentProgress {
                    session_id:session,message_id:message,phase:AgentPhase::Failed,
                    summary:format!("Git-Prüfung fehlgeschlagen: {error:#}. Arbeitsstand bleibt erhalten."),
                }},None).map_err(store_error)?;
                return Ok(());
            }
        }
    } else {None};
    store.factory_merger_finished(command.id,CommandOutput::Agent {agent:AgentProgress {
        session_id:session,message_id:message,phase:if success {AgentPhase::Succeeded} else {AgentPhase::Failed},
        summary:if success {MERGER_HANDOFF_SUMMARY.into()} else {"Integrator fehlgeschlagen; Arbeitsstand und Verlauf bleiben erhalten.".into()},
    }},result.as_deref()).map_err(store_error)?;
    Ok(())
}

fn interactive_progress(turn: factory_opencode::InteractiveTurn, waiting: bool) -> (AgentPhase, &'static str) {
    use factory_opencode::InteractiveTurn;
    match turn {
        _ if waiting => (AgentPhase::WaitingInput, "OpenCode wartet auf eine Antwort."),
        InteractiveTurn::NeedsInput => (AgentPhase::WaitingInput, "OpenCode wartet auf eine Antwort."),
        InteractiveTurn::Working => (AgentPhase::Running, "Arbeitet"),
        InteractiveTurn::Delivering => (AgentPhase::Starting, factory_protocol::directs::PROMPT_QUEUED_WAIT),
        _ => (AgentPhase::Finalizing, "Die Factory gleicht das native Turn-Ergebnis automatisch ab."),
    }
}

fn execution_failure_blocker(error: &anyhow::Error, kind: CommandKind, claude_unconfigured: bool) -> &'static str {
    if claude_unconfigured {"claude_agent_unconfigured"}
    else if kind==CommandKind::PrepareWorkspace {"workspace_failed"}
    else if error.downcast_ref::<factory_opencode::ObservationReadFailed>().is_some()
        || error.downcast_ref::<reqwest::Error>().is_some()
        || error.downcast_ref::<factory_opencode::RequestFailure>().is_some_and(|failure|!failure.permanent()) {
        "opencode_unavailable"
    } else {"internal_failure"}
}

pub async fn run(store: Store, client: OpenCodeClient, api: String, stopping: Arc<AtomicBool>, claude: Option<std::path::PathBuf>,
    gateway: factoryd::model_gateway::Gateway, mcp_gateway: factoryd::remote_mcp::Gateway,
    config_directory: std::path::PathBuf) {
    let interrupts = {
        let (store,client,stopping) = (store.clone(),client.clone(),stopping.clone());
        tokio::spawn(async move {
            let channel = store.session_interrupt_wakeup(factoryd::store::factory_merger::actor());
            while !stopping.load(Ordering::Relaxed) {
                let changed = channel.notified();
                tokio::pin!(changed);
                changed.as_mut().enable();
                let pending = tokio::task::block_in_place(||store.pending_session_interrupts(factoryd::store::factory_merger::actor()));
                let retry = pending.as_ref().map_or(true,|ids|!ids.is_empty());
                if let Ok(pending) = pending {
                    for id in pending {
                        let command = tokio::task::block_in_place(||store.command_payload(id));
                        if let Ok(command) = command {
                            if let Err(error) = interrupt_factory_session(&store,&client,&command).await {
                                eprintln!("Factory prompt cancellation {id} will be retried: {error:#}");
                            }
                        }
                    }
                }
                if retry {
                    let _=tokio::time::timeout(Duration::from_millis(100),changed).await;
                } else {
                    changed.await;
                }
            }
        })
    };
    // A separate task, not join! within the Integrator task: block_in_place
    // during Git preparation must not suspend the control-plane worker.
    let orchestrator = {
        let (store,client,api,stopping,claude,gateway,mcp_gateway,config_directory) =
            (store.clone(),client.clone(),api.clone(),stopping.clone(),claude.clone(),
                gateway.clone(),mcp_gateway.clone(),config_directory.clone());
        tokio::spawn(async move {
            run_lane(&store,&client,&api,&stopping,claude.as_deref(),&gateway,
                &mcp_gateway,&config_directory,true).await;
        })
    };
    run_lane(&store,&client,&api,&stopping,claude.as_deref(),&gateway,
        &mcp_gateway,&config_directory,false).await;
    let _ = orchestrator.await;
    interrupts.abort();
}

async fn run_lane(store: &Store, client: &OpenCodeClient, api: &str, stopping: &AtomicBool,
    claude: Option<&Path>, gateway: &factoryd::model_gateway::Gateway,
    mcp_gateway: &factoryd::remote_mcp::Gateway, config_directory: &Path, orchestrator: bool) {
    let mut after=None;
    let work=store.factory_session_wakeup();
    let cleanup=store.factory_session_cleanup_wakeup();
    while !stopping.load(Ordering::Relaxed) {
        let command_changed=work.notified();
        let cleanup_changed=cleanup.notified();
        tokio::pin!(command_changed,cleanup_changed);
        command_changed.as_mut().enable();
        cleanup_changed.as_mut().enable();
        let changed=async {tokio::select! {
            _=&mut command_changed=>{},
            _=&mut cleanup_changed=>{},
        }};
        tokio::pin!(changed);
        let runner = factoryd::store::factory_merger::actor();
        let mut deletion_processed=false;
        if !orchestrator {
        let deletion=tokio::task::block_in_place(||store.next_project_agent_session_deletion(runner));
        let deletion=match deletion {
            Ok(job)=>job,
            Err(error)=>{
                eprintln!("Factory session cleanup queue unavailable: {error:?}; retrying the failed read");
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            },
        };
        if let Some(job) = deletion {
            deletion_processed=true;
            let result = async {
                if job.may_have_native_session {
                    if client.session(&agent_session_id(job.root)).await?.is_none() {
                        return Ok(());
                    }
                    let directory = tokio::task::block_in_place(|| store.factory_agent_session_directory(job.execution)).map_err(store_error)?;
                    client.delete_idle_factory_session(&agent_session_id(job.root), &job.root.to_string(),
                        |session| session["location"]["directory"] == directory).await?;
                }
                Ok::<_, anyhow::Error>(())
            }.await;
            let report = factory_protocol::project_agents::DeletionReport { error: result.err().map(|e| format!(
                "Session {}: Löschung wartet. {e:#}. OpenCode-Zugriff und ursprünglichen Arbeitsordner prüfen; laufende Turns und offene Eingaben abschließen. Factory versucht es automatisch erneut.",
                agent_session_id(job.root))) };
            if let Err(error) = tokio::task::block_in_place(|| store.report_project_agent_session_deletion(runner, job.root, report)) {
                eprintln!("Integrator session deletion deferred: {error:?}");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
        }
        let jobs=tokio::task::block_in_place(||store.factory_session_executions(after.clone(),orchestrator));
        let Ok(jobs)=jobs else {
            eprintln!("Factory Merger queue unavailable; retrying the failed read");
            tokio::time::sleep(Duration::from_secs(2)).await;
            continue;
        };
        if jobs.is_empty() {
            if deletion_processed {continue;}
            if after.take().is_some() {continue;}
            if stopping.load(Ordering::Relaxed) {break;}
            match tokio::task::block_in_place(||store.factory_session_deadline(orchestrator)) {
                Ok(deadline)=>factoryd::background::wait_for_change(changed,deadline).await,
                Err(error)=>{
                    eprintln!("Factory execution retry deadline unavailable: {error:?}");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                },
            }
            continue;
        }
        after=jobs.last().map(|e|(e.rowid,e.command.id.to_string()));
        for execution in jobs {
            if stopping.load(Ordering::Relaxed) {break;}
            if let Err(error)=run_command(store,client,&execution,api,claude,gateway,mcp_gateway,config_directory).await {
                eprintln!("Factory Merger {}: {error:#}",execution.command.id);
                if matches!(execution.command.state,CommandState::Succeeded|CommandState::Failed) {
                    // Retry archival without relabeling or reopening a completed
                    // integration and without exposing an execution blocker.
                    continue;
                }
                let claude_unconfigured=error.downcast_ref::<ClaudeAgentUnavailable>().is_some()
                    || claude.is_none() && execution.command.agent_spec.as_ref()
                    .is_some_and(|spec|spec.profile.provider_id==factory_protocol::models::CLAUDE_AGENT_ACCESS);
                let blocker=execution_failure_blocker(&error,execution.command.kind,claude_unconfigured);
                let _=store.factory_merger_receipt(execution.command.id,execution.prompt_admitted,
                    execution.archive_cursor.as_deref(),Some(blocker));
                let agent=if orchestrator {"Factory-Orchestrator"} else {"Factory-Merger"};
                let summary=format!("{agent}: {error:#}. Die Factory versucht den Zugriff auf dieselbe Ausführung automatisch erneut.");
                let _=store.factory_merger_progress(execution.command.id,AgentPhase::Unknown,&summary);
            }
        }
        // Active executions still reconcile their native progress. Empty
        // executors above have no recurring timer or database transaction.
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

#[derive(Debug)]
struct ClaudeAgentUnavailable;
impl std::fmt::Display for ClaudeAgentUnavailable {
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result { f.write_str("Claude Agent meldet das Merger-Modell nicht") }
}
impl std::error::Error for ClaudeAgentUnavailable {}

/// Every successful connect adds a global OpenCode credential, so connect only while OpenCode
/// holds none. A fresh OpenCode answers 404 until the integration has loaded, and a new
/// directory lists the models several seconds after the credential exists.
/// The wait has one overall deadline because this blocks the only Merger loop.
async fn connect_claude_agent(client:&OpenCodeClient,directory:&str,model:&str,command:CommandId) -> Result<()> {
    let mut connected=false;
    let deadline=tokio::time::Instant::now()+Duration::from_secs(30);
    while tokio::time::Instant::now()<deadline {
        if client.claude_agent_models(Some(directory)).await.is_ok_and(|models|models.iter().any(|id|id==model)) { return Ok(()); }
        if !connected {
            // An unreadable integration list must not add another credential.
            let attempt=match client.claude_agent_connected(directory).await {
                Ok(present)=>{connected=present; !present}
                Err(error)=>{eprintln!("Factory Merger {command}: {error:#}"); false}
            };
            if attempt {
                match client.connect_claude_agent(directory).await {
                    Ok(())=>connected=true,
                    Err(error)=>eprintln!("Factory Merger {command}: {error:#}"),
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Err(ClaudeAgentUnavailable.into())
}

#[cfg(test)]
#[path = "../tests/unit/factory_sessions/tests.rs"]
mod tests;
