use super::*;

/// Keep explanatory turns inside automatic implementation. The existing native
/// handoff, not a text heuristic or a manual-session flag, authorizes completion.
pub(super) async fn continue_without_handoff(
    client: &OpenCodeClient,
    journal: &Journal,
    record: &mut Record,
    prompt_created: Option<f64>,
    last: &serde_json::Value,
    session: &serde_json::Value,
) -> Result<Option<AgentProgress>> {
    let command = record.command.clone();
    if !agent_can_handoff(&command)
        || command
            .agent_spec
            .as_ref()
            .is_some_and(|spec| spec.manual_turn)
        || crate::questions::completed_handoff(client, record, prompt_created).await?
    {
        return Ok(None);
    }
    if !session["permissions"].as_array().is_some_and(|rules| {
        rules.iter().any(|rule| {
            rule["action"] == FACTORY_HANDOFF_ACTION
                && rule["resource"] == "*"
                && rule["effect"] == "ask"
        })
    }) {
        return Ok(Some(progress(&command, AgentPhase::Failed,
            "factory_handoff ist in dieser Implementer-Session nicht eingerichtet; Runner-Konfiguration für das Übergabetool korrigieren. Kein Review gestartet.")));
    }
    let reply_id = last["id"]
        .as_str()
        .context("Assistant message ID missing")?;
    let message_id = format!(
        "msg_factory_completion_{}",
        reply_id.trim_start_matches("msg_")
    );
    // Native immutable prompt IDs reconcile a lost HTTP response or Runner
    // restart. Do not invent another queue or replay the user's answer.
    client
        .prompt(
            &command.session_id(),
            &message_id,
            factory_core::embedded_prompt!("implementer/complete-or-ask.md"),
        )
        .await?;
    record_idle_observation(journal, record, false)?;
    Ok(Some(progress(&command, AgentPhase::Running,
        "Implementer setzt den Auftrag fort und holt ausstehende Entscheidungen über das Fragetool ein")))
}

pub(super) async fn continue_without_turn_signal(
    client: &OpenCodeClient,
    command: &RunnerCommand,
    prompt_created: Option<f64>,
    last: &serde_json::Value,
) -> Result<Option<AgentProgress>> {
    let spec = command
        .agent_spec
        .as_ref()
        .context("Agent specification missing")?;
    if factory_protocol::directs::is_chat(command)
        || !(factory_protocol::directs::is_manual_role(&spec.role)
            || spec.manual_turn
            || spec.discussion)
    {
        return Ok(None);
    }
    let session_id = command.session_id();
    let session = client
        .session(&session_id)
        .await?
        .context("OpenCode session missing")?;
    let signal = factory_opencode::turn_signal::TurnSignal::parse(
        &session["metadata"]["factory_turn_signal"],
    );
    if let Some(signal) = signal {
        if let Some(source) = client.message(&session_id, &signal.message_id).await? {
            if prompt_created.is_some_and(|prompt| signal.belongs_to_turn(&source, prompt, last)) {
                // Attention is not execution: both valid signals end an inactive
                // response. Actual native questions keep their waiter alive.
                return Ok(None);
            }
        }
    }
    let reply_id = last["id"]
        .as_str()
        .context("Assistant message ID missing")?;
    let repair_id = format!("msg_factory_signal_{}", reply_id.trim_start_matches("msg_"));
    client.prompt(&session_id, &repair_id,
        "Factory turn metadata is missing or invalid. Correct it now using factory_turn_signal (completed or needs_input with a short reason). Default to needs_input for continuation, acceptance, next-step/archive decisions, answers, approvals or offered actions such as Intent/Release creation. completed means the entire request is genuinely finished with no user action remaining, not merely that the answer ended. Do not execute offered actions, repeat, shorten or replace your previous answer; it remains visible. This is a protocol repair in the same conversation, not a new user task.").await?;
    Ok(Some(progress(
        command,
        AgentPhase::Running,
        "Turn-Metadaten werden automatisch nachgeliefert",
    )))
}

#[cfg(test)]
#[path = "../../tests/unit/agent/completion_tests.rs"]
mod tests;
