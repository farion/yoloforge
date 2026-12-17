//! Read-only evidence for commands whose write-ahead history has been lost.
//! Worker observations never authorize replay. Tool-denied controllers may
//! reattach to their exact native prompt and retained workspace binding.
use crate::{journal::Record, Args};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_opencode::OpenCodeClient;

/// Reattach only to a fully identified, already delivered automatic evaluation.
/// This does not create a session, submit a prompt, or touch checkout files.
/// The caller must end its observation-only pass after this commits so the next
/// pass acquires the normal session/worktree concurrency lane.
pub async fn restore_controller(
    journal: &crate::journal::Journal, record: &mut Record, args: &Args,
) -> Result<bool> {
    let command=&record.command;
    let Some(spec)=command.agent_spec.as_ref().filter(|spec|
        crate::agent::restartable_controller(spec)
            && spec.files.is_empty() && spec.images.is_empty()
            && spec.repo_skills.is_none() && spec.factory_skills.is_empty()
            && spec.local_mcps.is_empty() && spec.remote_mcps.is_empty()) else {return Ok(false);};
    if !record.recovery_required || record.agent.is_some()
        || command.kind!=CommandKind::RunAgent || command.requires_target_git()
        || command.state!=CommandState::Accepted {return Ok(false);}
    let Some(plan)=journal.workspace_plan(&crate::workspace::key(command))?
        .filter(|plan|plan.ready && Some(&plan.spec)==command.workspace_spec.as_ref())
        else {return Ok(false);};
    let Some(registration)=args.opencode_registration.as_ref() else {return Ok(false);};
    let client=OpenCodeClient::from_registration(registration)?;
    let Some(session)=client.session(&command.session_id()).await? else {return Ok(false);};
    let prompt=client.message(&command.session_id(),&agent_message_id(command.id)).await?;
    let permissions=factory_opencode::session_permissions(true,None,&[],&[],args.managed_opencode.is_some());
    if !controller_receipt_matches(command,&plan,&session,prompt.as_ref(),permissions.as_ref()) {
        return Ok(false);
    }
    let execution=crate::agent::Execution {
        recovery:None,model:Some((spec.profile.provider_id.clone(),spec.profile.model_id.clone())),
        runtime:None,
        workspace:Workspace {path:plan.path.to_str().context("Workspace path is not UTF-8")?.into(),
            branch:plan.spec.branch.clone(),base_commit:plan.commit},
        endpoint:client.endpoint().into(),session_attempted:true,prompt_attempted:true,
        interrupt_attempted:false,previous_assistant:None,mcp_retry_after_ms:0,
        remote_mcp_registration:None,idle_without_result_since_ms:None,
        legacy_idle_result_fingerprint:Default::default(),queued_prompt:None,queued_input_prompt:None,
        input_prompt:Some(spec.prompt.clone()),input_batches:Default::default(),
        inputs_cleaned:false,input_cleanup_after_ms:0,
    };
    // Save a clone first: a failed transaction must leave the in-memory
    // recovery fence in place as well as the durable one.
    let mut restored=record.clone();
    restored.agent=Some(execution);
    restored.recovery_required=false;
    tokio::task::block_in_place(||journal.save(&restored))?;
    *record=restored;
    Ok(true)
}

fn controller_receipt_matches(
    command:&RunnerCommand, plan:&crate::workspace::Plan, session:&serde_json::Value,
    prompt:Option<&serde_json::Value>, permissions:Option<&serde_json::Value>,
) -> bool {
    let Some(spec)=command.agent_spec.as_ref() else {return false;};
    !spec.profile.provider_id.is_empty() && !spec.profile.model_id.is_empty()
        && session["id"]==command.session_id()
        && session["metadata"]["factory_command"]==command.session_root().to_string()
        && session["location"]["directory"].as_str()==plan.path.to_str()
        && session["model"]["providerID"]==spec.profile.provider_id
        && session["model"]["id"]==spec.profile.model_id
        && permissions.is_some() && session.get("permissions")==permissions
        && prompt.is_some_and(|prompt|prompt["type"]=="user" && prompt["text"]==spec.prompt)
}

pub async fn observe(record: &Record, args: &Args) -> AgentProgress {
    let detail = match inspect(record, args).await {
        Ok(detail) => detail,
        Err(error) => format!("Die bestehende OpenCode-Ausführung kann nicht gelesen werden: {error:#}"),
    };
    AgentProgress {
        session_id: record.command.session_id(),
        message_id: agent_message_id(record.command.id),
        phase: AgentPhase::Unknown,
        summary: format!("Das lokale Ausführungsjournal für diesen Auftrag fehlt; der Runner liest die bestehende Session ohne den Auftrag erneut zu senden. {detail}"),
    }
}

async fn inspect(record: &Record, args: &Args) -> Result<String> {
    let command = &record.command;
    let spec = command
        .agent_spec
        .as_ref()
        .context("Agent specification missing")?;
    ensure!(
        !spec.profile.provider_id.is_empty() && !spec.profile.model_id.is_empty(),
        "Explicit model missing"
    );
    let client = OpenCodeClient::from_registration(
        args.opencode_registration
            .as_ref()
            .context("Registration missing")?,
    )?;
    let id = command.session_id();
    let Some(session) = client.session(&id).await? else {
        return Ok("Die zugehörige OpenCode-Session ist ebenfalls nicht mehr vorhanden".into());
    };
    let root = args
        .workspace_root
        .as_ref()
        .context("Workspace root missing")?;
    let expected = crate::workspace::expected_paths(command, root);
    ensure!(
        session["id"] == id
            && session["metadata"]["factory_command"] == command.session_root().to_string()
            && expected.iter().any(|path| session["location"]["directory"].as_str()
                == path.to_str())
            && session["model"]["providerID"] == spec.profile.provider_id
            && session["model"]["id"] == spec.profile.model_id,
        "Native identity differs"
    );
    let prompt = client.message(&id, &agent_message_id(command.id)).await?;
    let projected = prompt.as_ref().is_some_and(|m| {
        m["type"] == "user"
            && m["text"] == spec.prompt
            && (spec.images.is_empty()
                || m["metadata"]["factory_images"] == image_digest(&spec.images))
    });
    ensure!(prompt.is_none() || projected, "Projected prompt differs");
    let active = client.active(&id).await?;
    let inbox = client.session_items(&id, "inbox").await?;
    let pending = inbox.as_array().context("Invalid inbox")?.len();
    let outcome = match session["outcome"].as_str() {
        Some("succeeded") => "succeeded",
        Some("failed") => "failed",
        Some("interrupted") => "interrupted",
        _ => "unconfirmed",
    };
    Ok(format!("Native identity matches; prompt_projected={projected}, active={active}, inbox={pending}, outcome={outcome}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::Request, response::IntoResponse, Json, Router};
    use clap::Parser;
    use serde_json::json;
    use std::sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    };

    #[test]
    fn controller_reattachment_requires_exact_native_identity_prompt_and_tool_denials() {
        let command:RunnerCommand=serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"role":"reviewer","read_only":true,"prompt":"review",
                "profile":{"provider_id":"openai","model_id":"explicit","toolchain":"","start_command":"","test_command":""}}
        })).unwrap();
        let permissions=factory_opencode::session_permissions(true,None,&[],&[],false).unwrap();
        let plan=crate::workspace::Plan {
            spec:WorkspaceSpec {project_id:ProjectId::new(),branch:"review".into(),base_branch:"main".into(),
                target_git:None,checkpoint:None,setup:None},
            repository:"/repo".into(),common_dir:"/repo/.git".into(),path:"/work/review".into(),
            commit:"a".repeat(40),ready:true,
        };
        let session=json!({"id":command.session_id(),"metadata":{"factory_command":command.id},
            "location":{"directory":"/work/review"},"model":{"providerID":"openai","id":"explicit"},
            "permissions":permissions});
        let prompt=json!({"type":"user","text":"review"});
        let matches=|session:&serde_json::Value,prompt:Option<&serde_json::Value>|
            controller_receipt_matches(&command,&plan,session,prompt,Some(&permissions));
        assert!(matches(&session,Some(&prompt)));
        for pointer in ["/id","/metadata/factory_command","/location/directory","/model/providerID","/model/id"] {
            let mut changed=session.clone();
            *changed.pointer_mut(pointer).unwrap()=json!("different");
            assert!(!matches(&changed,Some(&prompt)),"{pointer}");
        }
        let mut changed=session.clone();
        changed["permissions"]=json!([]);
        assert!(!matches(&changed,Some(&prompt)));
        assert!(!matches(&session,None),"An absent message is not a delivery receipt");
        assert!(!matches(&session,Some(&json!({"type":"user","text":"other"}))));
        assert!(!matches(&session,Some(&json!({"type":"assistant","text":"review"}))));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn lost_journal_observation_is_read_only_and_never_releases_success() {
        let dir = tempfile::tempdir().unwrap();
        let runner = RunnerId::new();
        let stream = StreamId::new();
        let id = CommandId::new();
        let session = agent_session_id(id);
        let root = dir.path().join("work");
        let workspace = root.join(stream.to_string().replace('-',""));
        let legacy_workspace=root.join(stream.to_string());
        let legacy=Arc::new(AtomicBool::new(false));
        let writes = Arc::new(AtomicUsize::new(0));
        let mismatch = Arc::new(AtomicBool::new(false));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let w = writes.clone();
        let m = mismatch.clone();
        let l = legacy.clone();
        let app = Router::new().fallback(move |request: Request| {
            let session = session.clone(); let w = w.clone(); let m = m.clone();
            let workspace = if l.load(Ordering::SeqCst) {legacy_workspace.clone()} else {workspace.clone()};
            async move {
                if request.method() != axum::http::Method::GET {
                    w.fetch_add(1, Ordering::SeqCst);
                    return axum::http::StatusCode::METHOD_NOT_ALLOWED.into_response();
                }
                let path = request.uri().path();
                Json(if path.ends_with(&format!("/session/{session}")) {
                    json!({"data":{"id":session,"metadata":{"factory_command":id},"location":{"directory":workspace},
                        "permissions":factory_opencode::session_permissions(true,None,&[],&[],false),
                        "model":{"providerID":"openai","id":if m.load(Ordering::SeqCst) {"other"} else {"explicit"}},"outcome":"succeeded"}})
                } else if path.ends_with("/active") {json!({"data":{}})}
                else if path.contains("/message/") {json!({"data":{"type":"user","text":"task"}})}
                else {json!({"data":[]})}).into_response()
            }
        });
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let reg = dir.path().join("registration");
        std::fs::write(
            &reg,
            json!({"url":endpoint,"password":"fixture"}).to_string(),
        )
        .unwrap();
        let command: RunnerCommand = serde_json::from_value(json!({"id":id,"runner_id":runner,"stream_id":stream,"ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"prompt":"task","profile":{"provider_id":"openai","model_id":"explicit","toolchain":"","start_command":"","test_command":""}}})).unwrap();
        let journal =
            crate::journal::Journal::open(&dir.path().join("db"), "http://factory.invalid", runner)
                .unwrap();
        let record = journal.receive(command).unwrap();
        assert!(record.recovery_required);
        let args = Args::try_parse_from([
            "factory-runner",
            "--id",
            &runner.to_string(),
            "--name",
            "fixture",
            "--workspace-root",
            root.to_str().unwrap(),
            "--opencode-registration",
            reg.to_str().unwrap(),
        ])
        .unwrap();
        let observed = observe(&record, &args).await;
        assert_eq!(observed.phase, AgentPhase::Unknown);
        assert!(observed.summary.contains("prompt_projected=true"));
        assert!(observed.summary.contains("outcome=succeeded"));
        assert!(record.agent.is_none() && record.result.is_none());
        legacy.store(true,Ordering::SeqCst);
        assert!(observe(&record,&args).await.summary.contains("prompt_projected=true"),
            "Both journalled legacy paths and current compact worktree paths remain valid");
        mismatch.store(true, Ordering::SeqCst);
        assert!(observe(&record, &args)
            .await
            .summary
            .contains("identity differs"));
        let mut worker=record.clone();
        assert!(!restore_controller(&journal,&mut worker,&args).await.unwrap(),
            "A missing worker journal must never authorize a replay");
        mismatch.store(false,Ordering::SeqCst);
        legacy.store(false,Ordering::SeqCst);
        let restored_journal=crate::journal::Journal::open(
            &dir.path().join("controller-db"),"http://factory.invalid",runner).unwrap();
        let mut command=record.command.clone();
        let spec=command.agent_spec.as_mut().unwrap();
        spec.role="reviewer".into();
        spec.read_only=true;
        let workspace_spec=WorkspaceSpec {project_id:ProjectId::new(),branch:"review".into(),
            base_branch:"main".into(),setup:None,checkpoint:None,target_git:None};
        command.workspace_spec=Some(workspace_spec.clone());
        let mut controller=restored_journal.receive(command.clone()).unwrap();
        assert!(!restore_controller(&restored_journal,&mut controller,&args).await.unwrap(),
            "A missing workspace binding cannot be invented from the native path");
        restored_journal.save_workspace_plan(&crate::workspace::key(&command),&crate::workspace::Plan {
            spec:workspace_spec,repository:root.clone(),common_dir:root.join(".git"),
            path:root.join(stream.to_string().replace('-',"")),commit:"a".repeat(40),ready:true,
        }).unwrap();
        mismatch.store(true,Ordering::SeqCst);
        assert!(!restore_controller(&restored_journal,&mut controller,&args).await.unwrap());
        assert!(controller.recovery_required && controller.agent.is_none());
        mismatch.store(false,Ordering::SeqCst);
        assert!(restore_controller(&restored_journal,&mut controller,&args).await.unwrap());
        let replay=restored_journal.receive(command).unwrap();
        assert!(!replay.recovery_required);
        let execution=replay.agent.unwrap();
        assert!(execution.session_attempted && execution.prompt_attempted);
        assert_eq!(execution.input_prompt.as_deref(),Some("task"));
        assert!(!restore_controller(&restored_journal,&mut controller,&args).await.unwrap());
        assert_eq!(writes.load(Ordering::SeqCst), 0);
        server.abort();
    }
}
