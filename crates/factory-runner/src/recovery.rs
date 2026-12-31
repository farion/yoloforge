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
    journal: &crate::journal::Journal,
    record: &mut Record,
    args: &Args,
) -> Result<bool> {
    let command = &record.command;
    let Some(spec) = command.agent_spec.as_ref().filter(|spec| {
        crate::agent::restartable_controller(spec)
            && spec.files.is_empty()
            && spec.images.is_empty()
            && spec.repo_skills.is_none()
            && spec.factory_skills.is_empty()
            && spec.local_mcps.is_empty()
            && spec.remote_mcps.is_empty()
    }) else {
        return Ok(false);
    };
    if !record.recovery_required
        || record.agent.is_some()
        || command.kind != CommandKind::RunAgent
        || command.requires_target_git()
        || command.state != CommandState::Accepted
    {
        return Ok(false);
    }
    let Some(plan) = journal
        .workspace_plan(&crate::workspace::key(command))?
        .filter(|plan| plan.ready && Some(&plan.spec) == command.workspace_spec.as_ref())
    else {
        return Ok(false);
    };
    let Some(registration) = args.opencode_registration.as_ref() else {
        return Ok(false);
    };
    let client = OpenCodeClient::from_registration(registration)?;
    let Some(session) = client.session(&command.session_id()).await? else {
        return Ok(false);
    };
    let prompt = client
        .message(&command.session_id(), &agent_message_id(command.id))
        .await?;
    let permissions = factory_opencode::session_permissions(
        true,
        None,
        &[],
        &[],
        args.managed_opencode.is_some(),
    );
    if !controller_receipt_matches(
        command,
        &plan,
        &session,
        prompt.as_ref(),
        permissions.as_ref(),
    ) {
        return Ok(false);
    }
    let execution = crate::agent::Execution {
        recovery: None,
        model: Some((
            spec.profile.provider_id.clone(),
            spec.profile.model_id.clone(),
        )),
        runtime: None,
        workspace: Workspace {
            path: plan
                .path
                .to_str()
                .context("Workspace path is not UTF-8")?
                .into(),
            branch: plan.spec.branch.clone(),
            base_commit: plan.commit,
        },
        endpoint: client.endpoint().into(),
        session_attempted: true,
        prompt_attempted: true,
        interrupt_attempted: false,
        previous_assistant: None,
        mcp_retry_after_ms: 0,
        remote_mcp_registration: None,
        idle_without_result_since_ms: None,
        legacy_idle_result_fingerprint: Default::default(),
        queued_prompt: None,
        queued_input_prompt: None,
        input_prompt: Some(spec.prompt.clone()),
        input_batches: Default::default(),
        inputs_cleaned: false,
        input_cleanup_after_ms: 0,
    };
    // Save a clone first: a failed transaction must leave the in-memory
    // recovery fence in place as well as the durable one.
    let mut restored = record.clone();
    restored.agent = Some(execution);
    restored.recovery_required = false;
    tokio::task::block_in_place(|| journal.save(&restored))?;
    *record = restored;
    Ok(true)
}

fn controller_receipt_matches(
    command: &RunnerCommand,
    plan: &crate::workspace::Plan,
    session: &serde_json::Value,
    prompt: Option<&serde_json::Value>,
    permissions: Option<&serde_json::Value>,
) -> bool {
    let Some(spec) = command.agent_spec.as_ref() else {
        return false;
    };
    !spec.profile.provider_id.is_empty()
        && !spec.profile.model_id.is_empty()
        && session["id"] == command.session_id()
        && session["metadata"]["factory_command"] == command.session_root().to_string()
        && session["location"]["directory"].as_str() == plan.path.to_str()
        && session["model"]["providerID"] == spec.profile.provider_id
        && session["model"]["id"] == spec.profile.model_id
        && permissions.is_some()
        && session.get("permissions") == permissions
        && prompt.is_some_and(|prompt| prompt["type"] == "user" && prompt["text"] == spec.prompt)
}

pub async fn observe(record: &Record, args: &Args) -> AgentProgress {
    let detail = match inspect(record, args).await {
        Ok(detail) => detail,
        Err(error) => {
            format!("Die bestehende OpenCode-Ausführung kann nicht gelesen werden: {error:#}")
        }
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
    let expected = crate::workspace::expected_paths(command, root)?;
    ensure!(
        session["id"] == id
            && session["metadata"]["factory_command"] == command.session_root().to_string()
            && expected
                .iter()
                .any(|path| session["location"]["directory"].as_str() == path.to_str())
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
#[path = "../tests/unit/recovery/tests.rs"]
mod tests;
