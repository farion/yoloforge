//! Stop reconciliation precedes both native execution and Git-only publication.
use crate::{
    agent, archive, compaction, containment,
    journal::{Journal, Record},
    Args,
};
use anyhow::Result;
use factory_core::*;
use factory_protocol::{client::FactoryClient, *};

pub(crate) fn terminal_ack(record: &mut Record, ack: &RunnerCommand) -> bool {
    if !matches!(ack.state, CommandState::Succeeded | CommandState::Failed) {
        return false;
    }
    // Keep an already produced local result/snapshot even when the Factory
    // closed the command independently. The server result stays on command.
    if record.result.is_none() {
        record.result = ack.result.clone();
    }
    record.command = ack.clone();
    record.reported = true;
    true
}

pub(crate) async fn deliver_retained(
    client: &FactoryClient,
    journal: &Journal,
    mut record: Record,
    args: &Args,
    registration: RegistrationId,
) -> Result<()> {
    let ack = client
        .acknowledge(
            record.command.runner_id,
            registration,
            record.command.id,
            &AckCommand {
                request_id: record.ack_request,
                ownership_epoch: record.command.ownership_epoch,
            },
        )
        .await?;
    if terminal_ack(&mut record, &ack) {
        crate::local_mcp::release(args, &record);
        tokio::task::block_in_place(|| journal.save(&record))?;
        return Ok(());
    }
    record.command = ack;
    crate::report(client, journal, registration, record, args).await
}

pub(crate) async fn reconcile(
    client: &FactoryClient,
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    registration: RegistrationId,
    live_output: &std::collections::HashMap<CommandId, factory_opencode::LiveOutput>,
) -> Result<bool> {
    if record.command.kind != CommandKind::RunAgent {
        return Ok(false);
    }
    containment::publish_binding(client, journal, record, registration).await?;
    if containment::control(client, journal, record, args, registration).await? {
        return Ok(true);
    }
    let Some(control) = client
        .runner_control(
            args.id,
            registration,
            record.command.id,
            record.command.ownership_epoch,
        )
        .await?
        .filter(|control| {
            control.state != PauseState::Released && control.command_id == Some(record.command.id)
        })
    else {
        return Ok(false);
    };
    if record
        .agent
        .as_ref()
        .is_some_and(|agent| agent.prompt_attempted && agent.runtime.is_some())
    {
        containment::control(client, journal, record, args, registration).await?;
        return Ok(true);
    }
    let chat = factory_protocol::directs::is_chat(&record.command);
    if chat && control.state == PauseState::SessionInterrupted && record.result.is_some() {
        return Ok(false);
    }
    let (state, mut summary, native_session) = match agent::pause(journal, record, args).await {
        Ok(result) => result,
        Err(error) => {
            client.observe_agent_report(args.id, registration, record.command.id, &ObserveAgentReport {
                ownership_epoch:record.command.ownership_epoch,
                recovery:Some(AgentRecoveryAction::ControlFailure),
                progress:AgentProgress {session_id:record.command.session_id(),message_id:agent_message_id(record.command.id),
                    phase:AgentPhase::Unknown,summary:format!("Der angeforderte Session-Stopp konnte nicht verarbeitet werden: {error:#}")},
            }).await?;
            return Err(error);
        }
    };
    if crate::publication::is_approved_publication(&record.command) && !native_session {
        summary="Git publication held before the next attempt; retained snapshot and pending result are unchanged".into();
    }
    if native_session && !chat {
        compaction::process(client, journal, record, args, registration, false).await?;
        if agent::capture(record, args).await.is_ok() {
            tokio::task::block_in_place(|| journal.save(record))?;
        }
        crate::sync_excerpt(client, journal, registration, record).await?;
        archive::step_with_live_output(
            client,
            journal,
            record,
            args,
            registration,
            live_output.get(&record.command.id),
        )
        .await?;
    }
    let reported = client
        .report_control(
            args.id,
            registration,
            record.command.id,
            &ReportControl {
                native_session_present: (state == PauseState::SessionInterrupted)
                    .then_some(native_session),
                proof: None,
                control_request: control.request_id,
                ownership_epoch: record.command.ownership_epoch,
                state,
                summary,
            },
        )
        .await;
    if matches!(
        &reported,
        Err(client::ClientError::Http {
            code: Some(ErrorCode::WorkConflict | ErrorCode::WorkOwnershipChanged),
            ..
        })
    ) {
        let latest = client
            .runner_control(
                args.id,
                registration,
                record.command.id,
                record.command.ownership_epoch,
            )
            .await?;
        if latest.is_some_and(|latest| {
            latest.request_id != control.request_id || latest.state == PauseState::Released
        }) {
            // A newer control superseded this observation while it was in flight.
            // Leave all execution/result receipts untouched and process it next pass.
            return Ok(true);
        }
    }
    let confirmed = reported?;
    if chat
        && confirmed.state == PauseState::SessionInterrupted
        && confirmed.request_id == control.request_id
    {
        // Use the ordinary durable result outbox. A lost control response is
        // reconciled on the same request; never replay the prompt.
        if record.result.is_none() {
            record.result = Some(CommandOutput::Agent {
                agent: AgentProgress {
                    session_id: record.command.session_id(),
                    message_id: agent_message_id(record.command.id),
                    phase: AgentPhase::Interrupted,
                    summary: "Chat gestoppt.".into(),
                },
            });
            tokio::task::block_in_place(|| journal.save(record))?;
        }
        return Ok(false);
    }
    Ok(true)
}

#[cfg(test)]
#[path = "../tests/unit/command_control/tests.rs"]
mod tests;
