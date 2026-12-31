use super::*;

// The workspace has been validated and the accepted command owns its lease.
// Establish transports alongside native session setup, without delaying it.
pub(super) fn start_remote_mcps(
    client: &OpenCodeClient,
    record: &mut Record,
    factory: Option<(&FactoryClient, RegistrationId)>,
) {
    let (Some((_, registration)), Some(execution), Some(spec)) = (
        factory,
        record.agent.as_mut(),
        record.command.agent_spec.as_ref(),
    ) else {
        return;
    };
    if spec.read_only
        || spec.discussion
        || spec.remote_mcps.is_empty()
        || execution.remote_mcp_registration == Some(registration)
    {
        return;
    }
    execution.remote_mcp_registration = Some(registration);
    crate::local_mcp::configure_remote(
        client,
        &execution.workspace.path,
        factory,
        &record.command,
        spec,
    );
}

pub(super) async fn register_prompt_mcps(
    client: &OpenCodeClient,
    record: &mut Record,
    factory: Option<(&FactoryClient, RegistrationId)>,
) -> Result<()> {
    let execution = record.agent.as_mut().context("Agent journal missing")?;
    execution.mcp_retry_after_ms = 0;
    if !execution.prompt_attempted {
        let spec = record
            .command
            .agent_spec
            .as_ref()
            .context("Missing agent spec")?;
        crate::local_mcp::configure_local(client, &execution.workspace.path, &record.command, spec);
    }
    start_remote_mcps(client, record, factory);
    Ok(())
}

pub(super) async fn admit_prepared_prompt_cancellable(
    client: &OpenCodeClient,
    journal: &Journal,
    record: &mut Record,
    prompt: &str,
    factory: Option<(&FactoryClient, RegistrationId)>,
    admission: Option<&PromptAdmission>,
) -> Result<()> {
    let execution = record.agent.as_mut().context("Agent journal missing")?;
    if execution.prompt_attempted {
        return Ok(());
    }
    execution.input_prompt = Some(prompt.to_owned());
    execution.prompt_attempted = true;
    execution.recovery = Some(factory_protocol::AgentRecoveryAction::DeliverPrompt);
    tokio::task::block_in_place(|| journal.save(record))?;
    send_current_prompt(client, journal, &record.command, prompt, factory, admission).await?;
    record.agent.as_mut().unwrap().recovery = None;
    Ok(())
}

pub(super) async fn send_current_prompt(
    client: &OpenCodeClient,
    journal: &Journal,
    command: &RunnerCommand,
    prompt: &str,
    factory: Option<(&FactoryClient, RegistrationId)>,
    admission: Option<&PromptAdmission>,
) -> Result<()> {
    let spec = command.agent_spec.as_ref().context("Agent spec missing")?;
    let session = command.session_id();
    let message = agent_message_id(command.id);
    if let Some(admission) = admission {
        admission
            .staging
            .store(true, std::sync::atomic::Ordering::SeqCst);
        client
            .stage_materialized_prompt(&session, &message, prompt, &spec.images, &spec.files)
            .await?;
        if admission
            .cancelled
            .load(std::sync::atomic::Ordering::SeqCst)
            || tokio::task::block_in_place(|| journal.initial_prompt_cancelled(command.id))?
        {
            client.cancel_inbox_prompt(&session, &message).await?;
            return Ok(());
        }
        if let Some((factory, registration)) = factory {
            if factory
                .poll_session_interrupt(
                    command.runner_id,
                    registration,
                    command.id,
                    &factory_protocol::SessionInterruptPoll {
                        ownership_epoch: command.ownership_epoch,
                        settled: None,
                        native_session_present: None,
                    },
                )
                .await?
                .is_some()
            {
                return Ok(()); // The next priority pass settles and removes this item.
            }
        }
        // Wake only after the staging receipt and the final cancellation read.
        client.steer_inbox_prompt(&session, &message).await?;
        admission
            .staging
            .store(false, std::sync::atomic::Ordering::SeqCst);
    } else {
        client
            .prompt_with_materialized_files(
                &session,
                &message,
                prompt,
                &spec.images,
                &spec.files,
                false,
            )
            .await?;
    }
    Ok(())
}

pub(super) fn same_review_intent(spec: &AgentSpec, previous: &RunnerCommand) -> bool {
    spec.role == "reviewer"
        && spec.read_only
        && !spec.discussion
        && !spec.manual_turn
        && spec.review_of.is_some()
        && previous.agent_spec.as_ref().is_some_and(|prior| {
            prior.role == spec.role
                && prior.read_only
                && !prior.discussion
                && !prior.manual_turn
                && prior.review_of == spec.review_of
        })
}

pub(super) fn failed_prompt_outcome(
    session: &serde_json::Value,
    prompt_created: Option<f64>,
    queued: bool,
) -> bool {
    if queued || session["outcome"] != "failed" {
        return false;
    }
    let idle = session
        .pointer("/time/idle")
        .and_then(serde_json::Value::as_f64);
    prompt_created.zip(idle).is_some_and(|(prompt, idle)| {
        idle >= prompt
            && session
                .pointer("/time/busy")
                .and_then(serde_json::Value::as_f64)
                .is_none_or(|busy| busy <= idle)
    })
}

pub(super) fn failed_inbox_resolution(queued: bool, delivered: bool) -> FailedInboxResolution {
    if delivered {
        FailedInboxResolution::Delivered
    } else if queued {
        FailedInboxResolution::Pending
    } else {
        FailedInboxResolution::Cancelled
    }
}

// Called only after native recovery and active execution have relinquished the turn.
pub(super) async fn failure_summary(
    client: &OpenCodeClient,
    command: &RunnerCommand,
    last: Option<&serde_json::Value>,
    prompt_created: Option<f64>,
) -> Result<String> {
    if last.is_some_and(transient_provider_failure) {
        return Ok(PROVIDER_INTERRUPTED_SUMMARY.into());
    }
    if is_implementer(command)
        && !command.requires_target_git()
        && command
            .agent_spec
            .as_ref()
            .is_some_and(|s| !s.read_only && !s.discussion)
    {
        if let Some(prompt) = prompt_created {
            let tail = client
                .session_items(&command.session_id(), "message?order=desc&limit=8")
                .await?;
            if restart_ended_turn(&tail, prompt) {
                return Ok(format!("{SESSION_STOPPED_PREFIX}\nOpenCode-Server neu gestartet; bestehende Session im selben Arbeitsbereich fortsetzen."));
            }
        }
    }
    Ok("OpenCode execution failed; inspect session history".into())
}

#[cfg(test)]
#[path = "../../tests/unit/agent/restart_recovery.rs"]
mod restart_recovery;

fn restart_ended_turn(tail: &serde_json::Value, prompt: f64) -> bool {
    // A restart notice is synthetic, not an assistant reply. Never look past
    // another turn, resumed assistant work or an older idle boundary.
    let mut items = tail.as_array().into_iter().flatten();
    let Some(idle) = items.next().filter(|m| m["type"] == "idle") else {
        return false;
    };
    if idle["error"]["type"] != "unknown" {
        return false;
    }
    let Some(notice) = items.find(|m| m["type"] != "system") else {
        return false;
    };
    notice["type"] == "synthetic"
        && notice["time"]["created"]
            .as_f64()
            .is_some_and(|time| time >= prompt)
        && notice["text"]
            .as_str()
            .is_some_and(|text| text.starts_with("The server restarted while you were working."))
}

pub(super) fn transient_provider_failure(message: &serde_json::Value) -> bool {
    let error = &message["error"];
    let text = error["message"]
        .as_str()
        .or_else(|| error.as_str())
        .unwrap_or_default();
    if matches!(error["status"].as_u64(), Some(502 | 503 | 504))
        && error["type"]
            .as_str()
            .is_some_and(|kind| kind.starts_with("provider."))
    {
        return true;
    }
    text.contains("Provider request failed with HTTP")
        && (text.contains("HTTP 404: 404 page not found")
            || [502, 503, 504]
                .iter()
                .any(|status| text.contains(&format!("HTTP {status}:"))))
}

pub(super) async fn settle_inactive(
    journal: &Journal,
    record: &mut Record,
    client: &OpenCodeClient,
    command: &RunnerCommand,
) -> Result<AgentProgress> {
    // A confirmed answer can briefly disappear before execution becomes active.
    if crate::questions::recently_answered(record) {
        record_idle_observation(journal, record, false)?;
        return Ok(progress(
            command,
            AgentPhase::Running,
            "OpenCode resuming after a confirmed answer",
        ));
    }
    if record_idle_observation(journal, record, true)? {
        let session = command.session_id();
        if command.agent_spec.as_ref().is_some_and(|spec| {
            factory_protocol::directs::is_manual_role(&spec.role) || spec.manual_turn
        }) {
            let message = record
                .agent
                .as_ref()
                .and_then(|e| e.queued_prompt)
                .map_or_else(
                    || agent_message_id(command.id),
                    |(_, request)| queued_prompt_message_id(request),
                );
            use factory_opencode::InteractiveTurn;
            match client.observe_interactive_turn(&session, &message).await? {
                InteractiveTurn::Interrupted | InteractiveTurn::Stopped => return Ok(progress(command, AgentPhase::Failed,
                    format!("{SESSION_STOPPED_PREFIX}\nOpenCode execution stopped; session, history and worktree retained. Queued prompts continue automatically."))),
                InteractiveTurn::Failed => return Ok(progress(command, AgentPhase::Failed,
                    "OpenCode execution failed; session and worktree retained")),
                InteractiveTurn::NeedsInput => return Ok(progress(command, AgentPhase::WaitingInput,
                    "OpenCode is waiting for an answer")),
                InteractiveTurn::Working => return Ok(progress(command, AgentPhase::Running,
                    "OpenCode execution active")),
                InteractiveTurn::Recovering | InteractiveTurn::Delivering =>
                    return Ok(progress(command, AgentPhase::Finalizing,
                    "Reconciling the native turn result; automatic retry")),
                // Native success alone cannot bypass the Runner's attention /
                // handoff contract. Its bounded settlement below still applies.
                InteractiveTurn::Succeeded => {}
            }
        }
        for kind in ["inbox", "form", "permission"] {
            // A synthetic steer notification is background context, not a
            // pending user prompt. It cannot keep an idle turn alive forever.
            if client
                .session_items(&session, kind)
                .await?
                .as_array()
                .context("Invalid session items")?
                .iter()
                .any(|item| blocks_session_completion(kind, item))
            {
                record_idle_observation(journal, record, false)?;
                return Ok(progress(
                    command,
                    AgentPhase::Finalizing,
                    "OpenCode has pending session items; checking their status",
                ));
            }
        }
        if client.active(&session).await? {
            record_idle_observation(journal, record, false)?;
            return Ok(progress(
                command,
                AgentPhase::Running,
                "OpenCode execution active",
            ));
        }
        return Ok(progress(command, AgentPhase::Failed,
            format!("{SESSION_STOPPED_PREFIX}\nOpenCode session stopped without a final response; worktree retained.")));
    }
    Ok(progress(
        command,
        AgentPhase::Finalizing,
        "OpenCode session is idle; checking for a final response",
    ))
}

pub(super) fn same_continuation_workspace(
    role: &str,
    prior: &Workspace,
    current: &Workspace,
) -> bool {
    // The Release Agent uses the live checkout. Its base_commit is the HEAD
    // observed at the start of each turn, not a pinned worktree base.
    if role == factory_protocol::releases::AGENT_ROLE {
        prior.path == current.path && prior.branch == current.branch
    } else {
        prior == current
    }
}

pub(super) fn blocks_session_completion(kind: &str, item: &serde_json::Value) -> bool {
    kind != "inbox" || item["type"] != "synthetic" || item["delivery"] != "steer"
}

pub(super) fn final_response_follows_form(
    message: &serde_json::Value,
    summary: &str,
    boundary: Option<u64>,
) -> bool {
    boundary.is_none_or(|boundary| {
        !summary.trim().is_empty()
            && message
                .pointer("/time/created")
                .and_then(|v| v.as_f64())
                .is_some_and(|created| created >= boundary as f64)
    })
}

pub(super) fn managed_mcp_denials() -> Vec<serde_json::Value> {
    ["yf-", "yfr-"].into_iter().flat_map(|prefix| [
        serde_json::json!({"action":format!("{prefix}*_*"),"resource":"*","effect":"deny"}),
        serde_json::json!({"action":"opencode_list_mcp_resources","resource":format!("{prefix}*"),"effect":"deny"}),
        serde_json::json!({"action":"opencode_read_mcp_resource","resource":format!("{prefix}*"),"effect":"deny"}),
    ]).collect()
}

pub(super) fn project_knowledge_permission() -> serde_json::Value {
    serde_json::json!({"action":factory_protocol::project_knowledge::TOOL,"resource":"*","effect":"allow"})
}

pub(super) fn chat_analysis_permissions() -> Vec<serde_json::Value> {
    factory_protocol::settings_values::ANALYSIS_TOOLS
        .iter()
        .copied()
        // Tool visibility is not authority: every write requires a live,
        // explicit server-side Chat capability and resource grant.
        .chain(factory_protocol::chat_admin::TOOLS.iter().copied())
        .chain(
            factory_protocol::settings_values::TOOLS[..2]
                .iter()
                .copied(),
        )
        .chain([
            factory_protocol::project_knowledge::TOOL,
            "factory_list_runners",
            "factory_runner_logs",
        ])
        .map(|action| serde_json::json!({"action":action,"resource":"*","effect":"allow"}))
        .collect()
}

pub(super) fn prepend_mcp_denials(
    permissions: &mut Option<serde_json::Value>,
    scope: &[serde_json::Value],
) {
    let mut rules = scope.to_vec();
    if let Some(serde_json::Value::Array(existing)) = permissions.take() {
        rules.extend(existing);
    }
    *permissions = Some(serde_json::Value::Array(rules));
}

pub(super) fn known_mcp_change(
    journal: &Journal,
    command: &RunnerCommand,
    args: &Args,
    names: &[String],
    observed: Option<&serde_json::Value>,
    desired: Option<&serde_json::Value>,
) -> Result<bool> {
    let Some(spec) = command.agent_spec.as_ref().filter(|spec| !spec.read_only) else {
        return Ok(false);
    };
    let matches = |prior: &AgentSpec, id| {
        let old =
            crate::local_mcp::runtime_names(prior, args.id, true, args.containment.is_some(), id);
        mcp_permission_change(&old, names, observed, desired)
    };
    let Some(continuation) = &spec.continuation else {
        // A pre-upgrade session can already exist before its first submission.
        return Ok(matches(spec, None));
    };
    let previous = journal.record(continuation.previous_command_id)?;
    let prior = previous
        .as_ref()
        .filter(|prior| {
            prior.command.session_root() == command.session_root()
                && prior.command.stream_id == command.stream_id
                && prior.command.runner_id == command.runner_id
                && prior.command.ownership_epoch == command.ownership_epoch
                && (prior.archive.finished
                    || prior.reported
                        && (factory_protocol::directs::is_chat(&prior.command)
                            || journal.has_conversation_archive(prior.command.id)))
        })
        .and_then(|prior| prior.command.agent_spec.as_ref());
    Ok(prior.is_some_and(|prior| {
        !prior.read_only
            && (matches(prior, Some(continuation.previous_command_id)) || matches(prior, None))
    }))
}

pub(super) fn mcp_permission_change(
    old: &[String],
    new: &[String],
    observed: Option<&serde_json::Value>,
    desired: Option<&serde_json::Value>,
) -> bool {
    fn split(
        names: &[String],
        rules: Option<&serde_json::Value>,
    ) -> Option<Vec<serde_json::Value>> {
        let scope = factory_opencode::session_permissions(false, None, &[], names, false);
        let rules = match rules {
            Some(rules) => rules.as_array()?.as_slice(),
            None => &[],
        };
        let denials = managed_mcp_denials();
        let mut rules = rules
            .strip_prefix(denials.as_slice())
            .unwrap_or(rules)
            .to_vec();
        if let Some(scope) = scope.as_ref().and_then(|rules| rules.as_array()) {
            for rule in scope {
                let position = rules.iter().position(|candidate| candidate == rule)?;
                rules.remove(position);
            }
        }
        Some(rules)
    }
    old != new
        && split(old, observed)
            .zip(split(new, desired))
            .is_some_and(|(old, new)| old == new)
}

pub(super) fn legacy_chat_permissions(
    spec: &AgentSpec,
    observed: Option<&serde_json::Value>,
    desired: Option<&serde_json::Value>,
) -> bool {
    if spec.role != factory_protocol::directs::ROLE || spec.continuation.is_none() || spec.read_only
    {
        return false;
    }
    let Some(desired) = desired.and_then(|rules| rules.as_array()) else {
        return false;
    };
    let tools = chat_analysis_permissions();
    // Recognize exactly the pre-administration, pre-analysis and old native
    // question rulesets. Never override a user denial or other custom rule.
    // Exposing the transport grants no server-side administrative authority.
    for generation in 0..3 {
        let mut legacy = desired.clone();
        for rule in &tools {
            let admin = factory_protocol::chat_admin::TOOLS
                .iter()
                .any(|name| rule["action"] == *name);
            if generation == 2 || generation == 1 && admin {
                if let Some(position) = legacy.iter().position(|candidate| candidate == rule) {
                    legacy.remove(position);
                }
            }
        }
        if observed == Some(&serde_json::Value::Array(legacy.clone())) {
            return true;
        }
        if let Some(position) = legacy
            .iter()
            .position(|rule| rule["action"] == factory_protocol::directs::INTENT_APPROVAL)
        {
            legacy.insert(
                position,
                serde_json::json!({"action":"question","resource":"*","effect":"deny"}),
            );
            if observed == Some(&serde_json::Value::Array(legacy)) {
                return true;
            }
        }
    }
    false
}

pub(super) fn continuation_permission_upgrade(
    spec: &AgentSpec,
    skills: &[String],
    mcps: &[String],
    observed: Option<&serde_json::Value>,
) -> bool {
    if spec.continuation.is_none() || spec.read_only {
        return false;
    }
    let matches = |expected: Option<serde_json::Value>| {
        expected.as_ref() == observed
            || (expected.is_none()
                && observed.is_some_and(|v| v.as_array().is_some_and(Vec::is_empty)))
    };
    // Only add the scoped handoff action to an exactly known existing ruleset;
    // never replace arbitrary user permissions or upgrade another agent role.
    if spec.factory_handoff
        && !spec.discussion
        && matches!(spec.role.as_str(), "" | "implementer")
        && matches(factory_opencode::session_permissions(
            false,
            spec.repo_skills.as_deref(),
            skills,
            mcps,
            true,
        ))
    {
        return true;
    }
    if skills.is_empty()
        && matches(factory_opencode::session_permissions(
            false,
            spec.repo_skills.as_deref(),
            &[],
            mcps,
            false,
        ))
    {
        return true;
    }
    // An older session may not yet have a repo allowlist. Only replace a
    // verified known old ruleset, and only with an empty repo allowlist.
    spec.repo_skills.as_ref().is_some_and(Vec::is_empty)
        && (matches(factory_opencode::session_permissions(
            false, None, skills, mcps, true,
        )) || (skills.is_empty()
            && matches(factory_opencode::session_permissions(
                false,
                None,
                &[],
                mcps,
                false,
            ))))
}
