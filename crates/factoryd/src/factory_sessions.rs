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

/// Final native reconciliation immediately before retrying a durable message
/// ID. Reads must all succeed; absence or activity is never inferred from an
/// HTTP failure. OpenCode also deduplicates admission by this same ID.
#[cfg(test)]
async fn deliver_missing(client: &OpenCodeClient, session: &str, message: &str,
    prompt: &str, queue: bool) -> Result<bool> {
    deliver_missing_input(client,session,message,prompt,queue,&[],&[]).await
}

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
                let wait = if retry {Duration::from_millis(100)} else {Duration::from_secs(20)};
                let _ = tokio::time::timeout(wait,changed).await;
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
    while !stopping.load(Ordering::Relaxed) {
        let changed=store.events_changed().notified();
        tokio::pin!(changed);
        changed.as_mut().enable();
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
mod tests {
    #[test]
    fn orchestrator_first_start_creates_its_owned_directory_hierarchy_and_preserves_it() {
        let root=tempfile::tempdir().unwrap();
        let directory=root.path().join("factory-control").join("model-profile");
        let (plugin,grants)=super::orchestrator_directories(&directory).unwrap();
        for path in [directory.parent().unwrap(),directory.as_path(),plugin.as_path(),grants.as_path()] {
            assert!(path.is_dir());
            factory_platform::ensure_private(path).unwrap();
        }
        std::fs::write(grants.join("retained.json"),"original grant").unwrap();
        assert_eq!(super::orchestrator_directories(&directory).unwrap(),(plugin,grants.clone()));
        assert_eq!(std::fs::read_to_string(grants.join("retained.json")).unwrap(),"original grant");
    }

    #[tokio::test]
    async fn orchestrator_resumes_accepted_input_without_replaying_or_interrupting_work() {
        use axum::{extract::State,http::{Method,StatusCode,Uri},response::IntoResponse,Json,Router};
        use factory_opencode::InteractiveTurn;
        use serde_json::{json,Value};
        use std::sync::Mutex;
        struct Native {
            inbox: Option<Value>, active: bool, delivered: bool,
            question: Option<&'static str>, failed_read: Option<&'static str>,
            lose_receipt: bool, wakes: usize,
        }
        async fn native(State(state): State<Arc<Mutex<Native>>>, method: Method, uri: Uri,
            body: axum::body::Bytes) -> axum::response::Response {
            let mut state=state.lock().unwrap();
            let path=uri.path();
            if method==Method::GET {
                if state.failed_read.is_some_and(|suffix|path.ends_with(suffix)) {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
                let data=match path {
                    "/api/session/ses_orchestrator/inbox"=>json!(state.inbox.iter().collect::<Vec<_>>()),
                    "/api/session/active"=>if state.active {json!({"ses_orchestrator":{}})} else {json!({})},
                    "/api/session/ses_orchestrator/form"|"/api/session/ses_orchestrator/permission"=>{
                        if state.question.is_some_and(|kind|path.ends_with(kind)) {json!([{"id":"waiting"}])}
                        else {json!([])}
                    },
                    "/api/session/ses_orchestrator/message/msg_orchestrator"=>{
                        if !state.delivered {return StatusCode::NOT_FOUND.into_response();}
                        json!({"id":"msg_orchestrator","type":"user","text":"evaluate intent","time":{"created":100}})
                    },
                    "/api/session/ses_orchestrator/message"=>json!([]),
                    "/api/session/ses_orchestrator"=>json!({"id":"ses_orchestrator",
                        "time":{"busy":110,"idle":if state.active {0} else {200}},
                        "outcome":if state.delivered && !state.active {Some("succeeded")} else {None}}),
                    _=>panic!("Unexpected native read: {path}"),
                };
                return Json(json!({"data":data})).into_response();
            }
            assert!(!state.active && state.question.is_none(),"Never interrupt active work or skip user input");
            let body:Value=serde_json::from_slice(&body).unwrap();
            assert_eq!(body["delivery"],"steer");
            let item=state.inbox.take().expect("Wake only an existing native input");
            assert_eq!(item["id"],"msg_orchestrator");
            if method==Method::POST {
                assert_eq!(path,"/api/session/ses_orchestrator/prompt");
                assert_eq!(body["id"],item["id"]);
                assert_eq!(body["text"],item["payload"]["text"]);
                assert_eq!(body["resume"],true);
                assert_eq!(item["delivery"],"steer","Same-mode recovery uses native ID deduplication");
            } else {
                assert_eq!(method,Method::PATCH);
                assert_eq!(path,"/api/session/ses_orchestrator/inbox/msg_orchestrator");
                assert_eq!(item["delivery"],"queue");
            }
            state.wakes+=1;
            state.delivered=true;
            state.active=true;
            if state.lose_receipt {return StatusCode::SERVICE_UNAVAILABLE.into_response();}
            if method==Method::PATCH {return StatusCode::NO_CONTENT.into_response();}
            Json(json!({"data":item})).into_response()
        }
        for delivery in ["steer","queue"] {
            for scenario in ["idle","active","form","permission","foreign","inbox_failed","active_failed","lost_receipt"] {
                let state=Arc::new(Mutex::new(Native {
                    inbox:Some(json!({"id":if scenario=="foreign" {"msg_other"} else {"msg_orchestrator"},
                        "type":"user","delivery":delivery,"payload":{"text":"evaluate intent"}})),
                    active:scenario=="active",delivered:false,
                    question:match scenario {"form"=>Some("form"),"permission"=>Some("permission"),_=>None},
                    failed_read:match scenario {"inbox_failed"=>Some("/inbox"),"active_failed"=>Some("/active"),_=>None},
                    lose_receipt:scenario=="lost_receipt",wakes:0,
                }));
                let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let url=format!("http://{}",listener.local_addr().unwrap());
                let client=OpenCodeClient::from_credentials(url.clone(),"test".into()).unwrap();
                let app=Router::new().fallback(native).with_state(state.clone());
                let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
                let result=super::orchestrator_turn(&client,"ses_orchestrator","msg_orchestrator").await;
                let blocked=matches!(scenario,"active"|"form"|"permission"|"foreign"|"inbox_failed"|"active_failed");
                assert_eq!(state.lock().unwrap().wakes,usize::from(!blocked),"{delivery}: {scenario}");
                match scenario {
                    "inbox_failed"|"active_failed"|"lost_receipt"=>assert!(result.is_err(),"{scenario}"),
                    "active"=>assert_eq!(result.unwrap(),InteractiveTurn::Delivering),
                    "form"|"permission"=>assert_eq!(result.unwrap(),InteractiveTurn::NeedsInput),
                    "foreign"=>assert_eq!(result.unwrap(),InteractiveTurn::Recovering),
                    _=>assert_eq!(result.unwrap(),InteractiveTurn::Working),
                }
                if scenario!="foreign" {
                    {
                        let mut state=state.lock().unwrap();
                        if blocked {state.active=false;}
                        state.question=None;
                        state.failed_read=None;
                        state.lose_receipt=false;
                    }
                    // A fresh worker/client retains the exact accepted input.
                    let client=OpenCodeClient::from_credentials(url,"test".into()).unwrap();
                    for _ in 0..2 {
                        assert_eq!(super::orchestrator_turn(&client,"ses_orchestrator","msg_orchestrator")
                            .await.unwrap(),InteractiveTurn::Working,"{delivery}: {scenario}");
                        assert_eq!(state.lock().unwrap().wakes,1,"Only one turn may start");
                    }
                    state.lock().unwrap().active=false;
                    assert_eq!(super::orchestrator_turn(&client,"ses_orchestrator","msg_orchestrator")
                        .await.unwrap(),InteractiveTurn::Succeeded);
                    assert_eq!(state.lock().unwrap().wakes,1,"Completed input is never replayed");
                }
                server.abort();
            }
        }
        let source=include_str!("factory_sessions.rs");
        let runtime=source.split("async fn run_orchestrator(").nth(1).unwrap()
            .split("#[derive(Default)]").next().unwrap();
        assert!(runtime.contains("orchestrator_turn(client,&session,&message)"));
    }

    #[test]
    fn orchestrator_retains_model_answer_or_concrete_native_error_without_git() {
        let response=serde_json::json!([
            {"id":"prompt","type":"user","text":"name this"},
            {"id":"interim","type":"assistant","text":"interim"},
            {"id":"answer","type":"assistant","content":[{"type":"text","text":"{\"intent_title\":\"Factory Orchestrator\"}"}]},
            {"id":"idle","type":"idle","outcome":"succeeded"}
        ]);
        assert_eq!(super::orchestrator_result(response.as_array().unwrap(),true),
            "{\"intent_title\":\"Factory Orchestrator\"}");
        let error=serde_json::json!([
            {"type":"idle","outcome":"failed","error":{"message":"Provider rejected the selected model"}}
        ]);
        assert_eq!(super::orchestrator_result(error.as_array().unwrap(),false),
            "Provider rejected the selected model");
        let source=include_str!("factory_sessions.rs");
        let runtime=source.split("async fn run_orchestrator(").nth(1).unwrap()
            .split("#[derive(Default)]").next().unwrap();
        for forbidden in ["prepare(", "git(", "configure(store", "sync_questions(", "mcp_gateway"] {
            assert!(!runtime.contains(forbidden), "{forbidden}");
        }
        assert!(runtime.contains("configure_orchestrator("));
        assert!(runtime.contains("orchestrator_result(&messages,success)"));
    }

    #[test]
    fn storage_and_contract_errors_are_not_reported_as_connection_loss() {
        use factory_core::CommandKind;
        let internal=anyhow::anyhow!("tickets_status_check rejected integration_agent_merge")
            .context("Merger receipt");
        assert_eq!(super::execution_failure_blocker(&internal,CommandKind::RunAgent,false),"internal_failure");
        let observation:anyhow::Error=factory_opencode::ObservationReadFailed("connection refused".into()).into();
        assert_eq!(super::execution_failure_blocker(&observation,CommandKind::RunAgent,false),"opencode_unavailable");
        assert_eq!(super::execution_failure_blocker(&internal,CommandKind::PrepareWorkspace,false),"workspace_failed");
        assert_eq!(super::execution_failure_blocker(&internal,CommandKind::RunAgent,true),"claude_agent_unconfigured");
    }

    #[test]
    fn archive_batches_keep_full_live_tail_and_the_added_prompt_within_message_limit() {
        let messages=(0..17).map(|id|serde_json::json!({"id":format!("msg_{id}"),"text":"native"}))
            .collect::<Vec<_>>();
        let batches=super::archive_batches("ses_integrator",46,1,messages.clone(),true,8*1024*1024).unwrap();
        assert_eq!(batches.iter().map(|b|b.messages.len()).collect::<Vec<_>>(),vec![16,1]);
        assert_eq!(batches.iter().map(|b|b.revision).collect::<Vec<_>>(),vec![47,48]);
        assert!(!batches[0].final_scan_complete);
        assert!(batches[1].final_scan_complete);
        assert_eq!(batches.into_iter().flat_map(|b|b.messages).collect::<Vec<_>>(),messages);
    }

    #[test]
    fn archive_batches_bound_encoded_bytes_without_dropping_or_truncating_native_messages() {
        let messages=(0..5).map(|id|serde_json::json!({"id":id,"text":"ä\\\"\n".repeat(12)}))
            .collect::<Vec<_>>();
        let batches=super::archive_batches("ses_integrator",9,1,messages.clone(),false,400).unwrap();
        assert!(batches.len()>1);
        for batch in &batches {
            assert!(serde_json::to_vec(batch).unwrap().len()<=400);
            assert!(!batch.final_scan_complete);
        }
        assert_eq!(batches.into_iter().flat_map(|b|b.messages).collect::<Vec<_>>(),messages);
        let too_large=serde_json::json!({"id":"large","text":"x".repeat(500)});
        assert!(super::archive_batches("ses_integrator",0,1,vec![too_large],false,400).is_err());
    }

    #[test]
    fn archive_batches_empty_final_page_still_acknowledges_completion() {
        let batches=super::archive_batches("ses_integrator",46,1,vec![],true,400).unwrap();
        assert_eq!(batches.len(),1);
        assert_eq!(batches[0].revision,47);
        assert!(batches[0].messages.is_empty());
        assert!(batches[0].final_scan_complete);
    }

    #[tokio::test]
    async fn native_archive_keeps_prompt_before_answer_even_outside_the_live_page() {
        use super::*;
        use axum::{routing::get,Json,Router};
        use serde_json::json;
        use std::sync::atomic::AtomicUsize;
        let prompt=json!({"id":"msg_current","type":"user","text":"Bitte ändern",
            "metadata":{"factory_files":["native-attachment"]},"time":{"created":1}});
        let native=prompt.clone();
        let reads=Arc::new(AtomicUsize::new(0));
        let observed=reads.clone();
        let router=Router::new().route("/api/session/ses_engineer/message/msg_current",get(move || {
            let native=native.clone();
            observed.fetch_add(1,Ordering::SeqCst);
            async move {Json(json!({"data":native}))}
        }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client=OpenCodeClient::from_credentials(format!("http://{}",listener.local_addr().unwrap()),"test".into()).unwrap();
        let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
        let answer=json!({"id":"reply","type":"assistant","finish":"stop","model":{"id":"gpt-6.1-sol"},
            "time":{"created":2,"completed":3},"content":[{"type":"text","text":"Geändert"}]});
        let mut tail=vec![answer.clone()];
        include_live_prompt(&client,"ses_engineer","msg_current",&mut tail).await.unwrap();
        assert_eq!(tail,vec![prompt,answer],"Preserve the exact native messages and completion metadata");
        include_live_prompt(&client,"ses_engineer","msg_current",&mut tail).await.unwrap();
        assert_eq!(reads.load(Ordering::SeqCst),1,"Do not reread or duplicate a prompt already present");
        let source=include_str!("factory_sessions.rs");
        let archive=source.split("async fn archive_execution(").nth(1).unwrap()
            .split("fn archive_batches(").next().unwrap();
        assert!(archive.find("include_live_prompt(").unwrap()<archive.find("store.report_archive(").unwrap(),
            "The native prompt is included before publishing the archive");
        server.abort();
    }

    #[test]
    fn factory_agents_and_tools_are_published_as_explicit_private_location_configuration() {
        let temp=tempfile::tempdir().unwrap();
        let workspace=temp.path().join("factory-merger/project/repository");
        let private=temp.path().join("runtime/config");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir(private.parent().unwrap()).unwrap();
        factory_platform::private_dir(&private).unwrap();
        std::fs::write(workspace.join("opencode.json"),"user configuration").unwrap();
        let config=serde_json::json!({"plugins":["/private/factory-tools"],
            "agents":{"build":{"mode":"primary","system":"test build configuration"}}});
        super::write_location_config(&private,&workspace,&config).unwrap();
        let file=factory_opencode::isolated_runtime::location_config_file(&private,&workspace).unwrap();
        let loaded:serde_json::Value=serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(loaded,config);
        assert_eq!(loaded["agents"]["build"]["mode"],"primary");
        assert_eq!(loaded["plugins"][0],"/private/factory-tools");
        assert_eq!(std::fs::read_to_string(workspace.join("opencode.json")).unwrap(),"user configuration");
        assert!(!workspace.parent().unwrap().join("opencode.json").exists());
        let modified=std::fs::metadata(&file).unwrap().modified().unwrap();
        super::write_location_config(&private,&workspace,&config).unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(),modified,
            "Polling must not continuously reload unchanged configuration");
    }

    use super::*;

    #[tokio::test]
    async fn engineer_archive_refreshes_live_revisions_and_walks_final_history() {
        use axum::{extract::Query,routing::get,Json,Router};
        use serde_json::json;
        use std::{collections::HashMap,sync::atomic::AtomicUsize};
        let calls=Arc::new(AtomicUsize::new(0));
        let observed=calls.clone();
        let server=Router::new().route("/api/session/ses_engineer/message",get(
            move |Query(query):Query<HashMap<String,String>>| {
                let call=observed.fetch_add(1,Ordering::SeqCst);
                async move {
                    if call<2 {
                        assert_eq!(query.get("order").map(String::as_str),Some("desc"));
                        assert!(!query.contains_key("cursor"));
                        let mut reply=json!({"id":"reply","type":"assistant","model":{"id":"gpt-6.1-sol"},
                            "time":{"created":1000},"content":[{"type":"text","text":"Hallo, ich bin da."}]});
                        if call==1 {
                            reply["finish"]=json!("stop");
                            reply["time"]["completed"]=json!(2000);
                            reply["tokens"]=json!({"output":10});
                        }
                        Json(json!({"data":[reply],"positions":{"reply":1},"cursor":{"next":"older"}}))
                    } else if call==2 {
                        assert_eq!(query.get("order").map(String::as_str),Some("asc"));
                        assert!(!query.contains_key("cursor"));
                        Json(json!({"data":[{"id":"prompt","type":"user","text":"Hallo?"}],"positions":{"prompt":0},
                            "cursor":{"next":"final-next"}}))
                    } else {
                        assert_eq!(query.get("cursor").map(String::as_str),Some("final-next"));
                        assert!(!query.contains_key("order"));
                        Json(json!({"data":[{"id":"idle","type":"idle","outcome":"succeeded"}],"positions":{"idle":2},
                            "cursor":{"next":null}}))
                    }
                }
            }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client=OpenCodeClient::from_credentials(format!("http://{}",listener.local_addr().unwrap()),"test".into()).unwrap();
        let server=tokio::spawn(async move {axum::serve(listener,server).await.unwrap()});
        let (first,next)=execution_archive_page(&client,"ses_engineer",Some("stale"),false).await.unwrap();
        assert!(next.is_none());
        assert!(first[0]["time"]["completed"].is_null());
        let (updated,next)=execution_archive_page(&client,"ses_engineer",None,false).await.unwrap();
        assert!(next.is_none());
        assert_eq!(updated[0]["id"],first[0]["id"]);
        assert_eq!(updated[0]["model"]["id"],"gpt-6.1-sol");
        assert_eq!(updated[0]["time"]["completed"],2000);
        assert_eq!(updated[0]["tokens"]["output"],10);
        let (history,next)=execution_archive_page(&client,"ses_engineer",None,true).await.unwrap();
        assert_eq!(history[0]["id"],"prompt");
        let (end,next)=execution_archive_page(&client,"ses_engineer",next.as_deref(),true).await.unwrap();
        assert_eq!(end[0]["outcome"],"succeeded");
        assert!(next.is_none());
        assert_eq!(calls.load(Ordering::SeqCst),4);
        server.abort();
    }

    #[test]
    fn accepted_engineer_with_inactive_native_turn_releases_followup_without_reexecution() {
        use factory_opencode::{interactive_turn,InteractiveTurn};
        use factory_core::direct_recovery::{next_prompt,NextPrompt};
        let prompt=serde_json::json!({"id":"msg_factory_original","type":"user","time":{"created":100}});
        let native=serde_json::json!({"id":"ses_factory_original","outcome":"succeeded","time":{"idle":20,"busy":10}});
        for role in [factory_protocol::releases::AGENT_ROLE,factory_protocol::directs::ROLE,"implementer"] {
            assert_eq!(next_prompt(CommandKind::RunAgent,CommandState::Accepted,false,false),NextPrompt::Wait);
            assert_eq!(interactive_turn(&prompt,&native,None,false,false,false,30100.0),InteractiveTurn::Stopped,"{role}");
            assert!(!InteractiveTurn::Stopped.terminal(false));
            assert!(InteractiveTurn::Stopped.terminal(true));
            // The executor writes Failed, never Succeeded, for a stopped turn.
            // The existing FIFO admission then continues the next saved input.
            assert_eq!(next_prompt(CommandKind::RunAgent,CommandState::Failed,false,false),NextPrompt::StartFollowup);
            assert_eq!(interactive_turn(&prompt,&native,None,true,false,false,30100.0),InteractiveTurn::Working);
            assert_eq!(interactive_turn(&prompt,&native,None,false,false,true,30100.0),InteractiveTurn::NeedsInput);
            assert_eq!(interactive_turn(&prompt,&native,None,false,true,false,30100.0),InteractiveTurn::Delivering);
        }
        let source=include_str!("factory_sessions.rs").replace("\r\n","\n");
        let production=source.split("#[cfg(test)]\nmod tests").next().unwrap();
        assert!(production.contains("client.observe_interactive_turn"));
        assert!(production.contains("client.resume_interactive_inbox"));
        assert!(!production.contains("stalled && !engineer"));
    }

    #[test]
    fn prompt_queue_and_active_execution_project_distinct_wait_and_work_states() {
        use factory_opencode::InteractiveTurn;
        use factory_protocol::interactive::{self, InteractiveState};
        let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
        })).unwrap();
        for (turn, expected, label) in [
            (InteractiveTurn::Delivering, InteractiveState::WaitingTurn, "In Warteschlange"),
            (InteractiveTurn::Working, InteractiveState::Working, "Arbeitet"),
        ] {
            let (phase, summary) = interactive_progress(turn, false);
            assert_eq!(summary, label);
            command.agent_progress = Some(AgentProgress {session_id:command.session_id(),
                message_id:agent_message_id(command.id),phase,summary:summary.into()});
            assert_eq!(interactive::state(&command,false,false), expected);
            assert_eq!(interactive_progress(turn,true).0, AgentPhase::WaitingInput);
        }
    }

    #[test]
    fn retired_engineer_has_no_workspace_preparation_or_execution_lane() {
        let queue=include_str!("store/factory_merger.rs");
        assert!(queue.contains("AND (w.branch IS NULL OR w.branch<>$5 OR (c.state='accepted' AND EXISTS("));
        assert!(queue.contains("agent_policy_stops stopped WHERE stopped.command_id=c.id"));
        assert!(!queue.contains("join(\"factory-engineer\")"));
        let source=include_str!("factory_sessions.rs").replace("\r\n","\n");
        // Checkout line endings must not pull the assertions themselves into
        // the production-code scan. Exercise both Unix and Windows sources.
        for source in [source.clone(),source.replace("\n","\r\n")] {
            let source=source.replace("\r\n","\n");
            let runtime=source.split("#[cfg(test)]\nmod tests").next().unwrap();
            assert!(!runtime.contains("fn prepare_engineer_with"));
            assert!(!runtime.contains("engineer_lane"));
            let execution=runtime.split("async fn run_command_inner(").nth(1).unwrap();
            assert!(execution.find("if let Some(reason)=store.factory_agent_policy_stop").unwrap()
                < execution.find("if initial_cancelled").unwrap(),
                "Retired native turns must actually stop before any initial-prompt shortcut settles them");
        }
    }

    #[test]
    fn stateless_completed_merger_publishes_without_waiting_for_archive_pages() {
        use factory_opencode::{interactive_turn,InteractiveTurn};
        let prompt=serde_json::json!({"time":{"created":100}});
        let session=serde_json::json!({"outcome":"succeeded","time":{"idle":120}});
        assert_eq!(interactive_turn(&prompt,&session,None,false,false,false,200.0),InteractiveTurn::Succeeded);
        assert_eq!(interactive_turn(&prompt,&session,None,true,false,false,200.0),InteractiveTurn::Working);
        assert_eq!(interactive_turn(&prompt,&session,None,false,false,true,200.0),InteractiveTurn::NeedsInput);
    }

    #[tokio::test]
    async fn native_delivery_recovers_lost_receipts_without_duplicate_turns_or_failed_read_replays() {
        use axum::{extract::State,http::{Method,StatusCode,Uri},response::IntoResponse,Json,Router};
        use serde_json::json;
        use std::sync::atomic::AtomicUsize;
        #[derive(Clone,Default)]
        struct Native {
            mode: Arc<AtomicUsize>,
            posts: Arc<AtomicUsize>,
            admitted: Arc<AtomicBool>,
        }
        async fn native(State(state): State<Native>, method: Method, uri: Uri,
            body: axum::body::Bytes) -> axum::response::Response {
            let mode=state.mode.load(Ordering::SeqCst);
            let path=uri.path();
            if method==Method::POST {
                let body:serde_json::Value=serde_json::from_slice(&body).unwrap();
                assert_eq!(path,"/api/session/ses_test/prompt");
                assert_eq!(body["id"],"msg_test");
                assert_eq!(body["text"],"merge the reviewed commit");
                if mode==0 {assert_eq!(body["delivery"],"queue");}
                state.posts.fetch_add(1,Ordering::SeqCst);
                state.admitted.store(true,Ordering::SeqCst);
                if mode==5 {return StatusCode::SERVICE_UNAVAILABLE.into_response();}
                return Json(json!({"data":{"id":"msg_test","payload":{"text":"merge the reviewed commit"}}})).into_response();
            }
            if mode==4 {return StatusCode::SERVICE_UNAVAILABLE.into_response();}
            if path.ends_with("/message/msg_test") {
                if state.admitted.load(Ordering::SeqCst) || mode==1 || mode==6 {
                    return Json(json!({"data":{"text":if mode==6 {"different prompt"} else {"merge the reviewed commit"}}})).into_response();
                }
                return StatusCode::NOT_FOUND.into_response();
            }
            if path.ends_with("/inbox") {
                if mode==7 {return StatusCode::SERVICE_UNAVAILABLE.into_response();}
                return Json(json!({"data":if mode==2 {vec![json!({"id":"msg_test","payload":{"text":"merge the reviewed commit"}})]} else {vec![]}})).into_response();
            }
            if path.ends_with("/form") || path.ends_with("/permission") {
                return Json(json!({"data":[]})).into_response();
            }
            assert_eq!(path,"/api/session/active");
            if mode==8 {return StatusCode::SERVICE_UNAVAILABLE.into_response();}
            Json(json!({"data":if mode==3 {json!({"ses_test":{"type":"running"}})} else {json!({})}})).into_response()
        }
        let state=Native::default();
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client=OpenCodeClient::from_credentials(format!("http://{}",listener.local_addr().unwrap()),"test".into()).unwrap();
        let app=Router::new().fallback(native).with_state(state.clone());
        let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
        for queue in [false,true] {
            state.admitted.store(false,Ordering::SeqCst);
            for mode in [1,2,3,4,6,7,8] {
                state.mode.store(mode,Ordering::SeqCst);
                let result=deliver_missing(&client,"ses_test","msg_test","merge the reviewed commit",queue).await;
                match mode {1|2=>assert!(result.unwrap()),3=>assert!(!result.unwrap()),_=>assert!(result.is_err())}
                assert_eq!(state.posts.load(Ordering::SeqCst),0);
            }
        }
        state.mode.store(5,Ordering::SeqCst);
        assert!(deliver_missing(&client,"ses_test","msg_test","merge the reviewed commit",false).await.is_err());
        assert_eq!(state.posts.load(Ordering::SeqCst),1);
        state.mode.store(0,Ordering::SeqCst);
        assert!(deliver_missing(&client,"ses_test","msg_test","merge the reviewed commit",false).await.unwrap());
        assert_eq!(state.posts.load(Ordering::SeqCst),1,"Lost admission receipt is reconciled, not replayed");
        state.admitted.store(false,Ordering::SeqCst);
        assert!(deliver_missing(&client,"ses_test","msg_test","merge the reviewed commit",true).await.unwrap());
        assert_eq!(state.posts.load(Ordering::SeqCst),2,"Truly absent, idle input is delivered automatically");
        server.abort();
    }

    fn test_git(path: &Path,args: &[&str]) -> Result<String> {
        let output=std::process::Command::new("git").current_dir(path)
            .args(["-c","user.name=YoloForge","-c","user.email=factory@yoloforge.invalid",
                "-c","core.hooksPath=/dev/null"]).args(args).output()?;
        ensure!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
        Ok(String::from_utf8(output.stdout)?.trim().to_owned())
    }

    #[test]
    fn maintenance_advances_stale_clean_base_but_preserves_dirty_and_diverged_work() {
        let temp=tempfile::tempdir().unwrap();
        let path=temp.path();
        test_git(path,&["init","--initial-branch=main"]).unwrap();
        test_git(path,&["commit","--allow-empty","-m","old base"]).unwrap();
        let old=test_git(path,&["rev-parse","HEAD"]).unwrap();
        test_git(path,&["checkout","-b","factory/test"]).unwrap();
        test_git(path,&["checkout","main"]).unwrap();
        test_git(path,&["commit","--allow-empty","-m","new Factory base"]).unwrap();
        let base=test_git(path,&["rev-parse","HEAD"]).unwrap();
        test_git(path,&["checkout","factory/test"]).unwrap();
        let draft=path.join("draft.txt");
        std::fs::write(&draft,"keep this work").unwrap();
        advance_maintenance_base(path,"factory/test",&base,test_git).unwrap();
        assert_eq!(test_git(path,&["rev-parse","HEAD"]).unwrap(),old);
        assert_eq!(std::fs::read_to_string(&draft).unwrap(),"keep this work");
        std::fs::remove_file(draft).unwrap();
        advance_maintenance_base(path,"factory/test",&base,test_git).unwrap();
        assert_eq!(test_git(path,&["rev-parse","HEAD"]).unwrap(),base);
        test_git(path,&["commit","--allow-empty","-m","saved repair"]).unwrap();
        let repair=test_git(path,&["rev-parse","HEAD"]).unwrap();
        test_git(path,&["checkout","main"]).unwrap();
        test_git(path,&["commit","--allow-empty","-m","another Factory base"]).unwrap();
        let newer=test_git(path,&["rev-parse","HEAD"]).unwrap();
        test_git(path,&["checkout","factory/test"]).unwrap();
        advance_maintenance_base(path,"factory/test",&newer,test_git).unwrap();
        assert_eq!(test_git(path,&["rev-parse","HEAD"]).unwrap(),repair);
        assert!(advance_maintenance_base(path,"other-branch",&newer,test_git).is_err());
    }

    #[test]
    fn workspace_preparation_creates_private_parents_and_preserves_existing_work() {
        let temp=tempfile::tempdir().unwrap();
        let repository=temp.path().join("repository");
        std::fs::create_dir(&repository).unwrap();
        test_git(&repository,&["init","--initial-branch=main"]).unwrap();
        test_git(&repository,&["commit","--allow-empty","-m","base"]).unwrap();
        let base=test_git(&repository,&["rev-parse","HEAD"]).unwrap();
        let directory=temp.path().join("factory-merger-workspaces").join("project").join("stream");
        let spec=WorkspaceSpec {
            project_id:ProjectId::new(),branch:"factory/test".into(),base_branch:"main".into(),
            checkpoint:None,target_git:None,setup:Some(ProjectSetup {
                repository_source:format!("{SYNC_REPOSITORY_PREFIX}{base}"),
                runner_id:FACTORY_EXECUTOR_ID.parse().unwrap(),repository_path:String::new(),
                service_registration:String::new(),harness:None,
            }),
        };
        let prepared=prepare_with(&spec,&repository,&directory,test_git).unwrap();
        assert_eq!(prepared.base_commit,base);
        assert_eq!(prepared.branch,spec.branch);
        factory_platform::ensure_private(directory.parent().unwrap()).unwrap();
        factory_platform::ensure_private(directory.parent().unwrap().parent().unwrap()).unwrap();
        assert_eq!(prepare_with(&spec,&repository,&directory,test_git).unwrap(),prepared);
        let draft=directory.join("uncommitted.txt");
        std::fs::write(&draft,"Preserve this work").unwrap();
        assert!(prepare_with(&spec,&repository,&directory,test_git).is_err());
        assert_eq!(std::fs::read_to_string(&draft).unwrap(),"Preserve this work");
        std::fs::remove_file(draft).unwrap();
        test_git(&directory,&["commit","--allow-empty","-m","keep this new commit"]).unwrap();
        let changed=test_git(&directory,&["rev-parse","HEAD"]).unwrap();
        assert!(prepare_with(&spec,&repository,&directory,test_git).is_err());
        assert_eq!(test_git(&directory,&["rev-parse","HEAD"]).unwrap(),changed);
    }

    #[test]
    fn missing_unadmitted_prompts_retry_automatically_but_active_or_admitted_turns_do_not() {
        for admitted in [false,true] {
            for active in [false,true] {
                assert_eq!(may_send_initial(admitted,active),!(admitted||active));
            }
        }
    }

    #[test]
    fn a_previous_turns_idle_receipt_cannot_finish_a_new_merger_prompt() {
        use factory_opencode::{interactive_turn,InteractiveTurn};
        for (prompt,idle,expected) in [
            (Some(200.0),Some(100.0),InteractiveTurn::Recovering),
            (Some(200.0),None,InteractiveTurn::Recovering),
            (None,Some(300.0),InteractiveTurn::Recovering),
            (Some(200.0),Some(200.0),InteractiveTurn::Succeeded),
            (Some(200.0),Some(300.0),InteractiveTurn::Succeeded),
        ] {
            assert_eq!(interactive_turn(&serde_json::json!({"time":{"created":prompt}}),
                &serde_json::json!({"outcome":"succeeded","time":{"idle":idle}}),
                None,false,false,false,400.0),expected);
        }
    }

    #[test]
    fn factory_reuses_one_native_service_without_runner_processes_or_sidecars() {
        let main=include_str!("main.rs");
        assert!(main.contains("opencode.execution_client()"));
        assert!(!main.contains("merger_worker::"));
        for compose in [include_str!("../../../deploy/compose.yaml"),include_str!("../../../deploy/package/compose.yaml")] {
            assert!(!compose.contains("  merger:"));
            assert!(!compose.contains("FACTORY_MERGER_EXTERNAL"));
            assert!(!compose.contains("merger-access"));
        }
        let schema=include_str!("../postgres/083_factory_merger.sql");
        for forbidden in ["json","payload","CREATE VIEW","CREATE TRIGGER"] {assert!(!schema.contains(forbidden));}
    }

    #[test]
    fn merger_uses_direct_native_providers_for_every_supported_access() {
        use factory_protocol::models::{KeyModelProvider,COPILOT_ACCESS_PREFIX};
        let mut providers = KeyModelProvider::ALL.into_iter()
            .filter(|provider| *provider != KeyModelProvider::OpenCodeConsole)
            .map(|provider|provider.new_access_id()).collect::<Vec<_>>();
        providers.push(format!("{COPILOT_ACCESS_PREFIX}{}",RequestId::new()));
        for provider_id in providers {
            let profile=ExecutionProfile {context_planning:None,toolchain:String::new(),
                start_command:String::new(),test_command:String::new(),
                provider_id:provider_id.clone(),model_id:"native-model".into()};
            let config=model_configuration(&profile,"https://factory.example",None).unwrap();
            let native=&config["providers"][&provider_id];
            assert_eq!(native["canonical"],factory_opencode::native_access::integration(&provider_id).unwrap());
            assert_eq!(native["settings"]["apiKey"],"");
            assert!(native["settings"].get("baseURL").is_none());
            assert_eq!(native["models"]["native-model"],serde_json::json!({}));
            assert!(!config.to_string().contains("model-gateway"));
        }
    }

    #[test]
    fn merger_configuration_uses_the_existing_factory_key_without_persisting_credentials() {
        let mut profile=ExecutionProfile {context_planning:None,toolchain:String::new(),
            start_command:String::new(),test_command:String::new(),
            provider_id:format!("factory-openai-{}",RequestId::new()),model_id:"gpt-6.2-sol".into()};
        let config=model_configuration(&profile,"http://127.0.0.1:7432",None).unwrap();
        assert_eq!(config["providers"][&profile.provider_id]["settings"]["apiKey"],"");
        assert!(config["providers"][&profile.provider_id]["settings"].get("baseURL").is_none());
        assert_eq!(config["providers"][&profile.provider_id]["canonical"],"openai");
        assert_eq!(config["providers"][&profile.provider_id]["package"],"@opencode/ai/providers/openai/responses");
        profile.provider_id="opencode".into();
        let free=model_configuration(&profile,"http://127.0.0.1:7432",None).unwrap();
        assert!(free.get("providers").is_none(),"Signed-out free models must not acquire a proxy credential");
        profile.provider_id=factory_protocol::models::CLAUDE_AGENT_ACCESS.into();
        assert!(model_configuration(&profile,"http://127.0.0.1:7432",None).is_err());
        let claude=model_configuration(&profile,"http://127.0.0.1:7432",Some(Path::new("/Users/me/.claude"))).unwrap();
        assert_eq!(claude["providers"]["claude-agent"],serde_json::json!({"settings":{"configDir":"/Users/me/.claude"}}));
        assert!(claude["providers"]["claude-agent"].get("settings").and_then(|s|s.get("apiKey")).is_none());
    }
    #[test]
    fn engineer_native_input_identity_includes_attachments() {
        let files=vec![PromptFile {name:"note.txt".into(),mime:"text/plain".into(),data:"dGVzdA==".into()}];
        let receipt=serde_json::json!({"text":"repair","metadata":{
            "factory_images":image_digest(&[]),"factory_files":files_digest(&files),
        }});
        assert!(validate_input(&receipt,"repair",&[],&files).is_ok());
        assert!(validate_input(&receipt,"repair",&[],&[]).is_err());
        assert!(validate_input(&receipt,"other",&[],&files).is_err());
        assert!(validate_input(&serde_json::json!({"text":"repair"}),"repair",&[],&files).is_err());
    }
    #[test]
    fn engineer_release_requests_come_from_full_assistant_text_not_tool_output() {
        let line="FACTORY_RELEASE_REQUEST:{}";
        let text=format!("{}\n{line}","x".repeat(9000));
        let message=serde_json::json!({"type":"assistant","content":[
            {"type":"tool","state":{"content":[{"type":"text","text":"FACTORY_RELEASE_REQUEST:{\"UNTRUSTED\":true}"}]}},
            {"type":"text","text":text},
        ]});
        assert_eq!(assistant_text(&message).as_deref(),Some(text.as_str()));
        assert!(assistant_text(&message).unwrap().ends_with(line));
        assert!(assistant_text(&serde_json::json!({"type":"user","text":line})).is_none());
        assert!(assistant_text(&serde_json::json!({"type":"assistant","content":[
            {"type":"tool","state":{"content":[{"type":"text","text":line}]}}
        ]})).is_none());
    }
}
