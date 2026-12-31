use crate::{
    journal::{Journal, Record},
    Args,
};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_opencode::OpenCodeClient;
use factory_protocol::{client::FactoryClient, ReportCompaction};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub(crate) request: Compaction,
    pub(crate) attempted: bool,
    pub(crate) state: CompactionState,
}
fn summary(state: CompactionState) -> &'static str {
    match state {
        CompactionState::Requested => "Awaiting compaction admission",
        CompactionState::Admitted => {
            "OpenCode admitted compaction; the Runner is reading its current state"
        }
        CompactionState::Running => "Native compaction is running",
        CompactionState::Succeeded => "Native compaction completed; original session retained",
        CompactionState::Failed => "Native compaction failed; inspect archived session",
        CompactionState::Aborted => "Runtime removed; compaction processing stopped",
        CompactionState::Rejected => {
            "Compaction not submitted or definitively rejected; no automatic retry"
        }
        CompactionState::Unknown => {
            "The Runner is rereading the existing compaction request without resubmitting it"
        }
    }
}
/// A read failure is not an empty inbox. External writes are attempted at most once per request.
pub async fn process(
    factory: &FactoryClient,
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    registration: RegistrationId,
    allow_new: bool,
) -> Result<bool> {
    crate::containment::ready(record, args).await?;
    if record.command.kind != CommandKind::RunAgent {
        return Ok(true);
    }
    let request = factory
        .runner_compaction(
            record.command.runner_id,
            registration,
            record.command.id,
            record.command.ownership_epoch,
        )
        .await?;
    let Some(request) = request.filter(|r| !r.state.terminal()) else {
        return Ok(true);
    };
    ensure!(
        request.command_id == record.command.id
            && request.session_id == record.command.session_id()
            && request.message_id == compaction_message_id(request.request_id),
        "Compaction request identity differs"
    );
    let mut receipt = record
        .compactions
        .get(&request.request_id)
        .cloned()
        .unwrap_or(Receipt {
            request: request.clone(),
            attempted: false,
            state: CompactionState::Requested,
        });
    ensure!(
        receipt.request.reason == request.reason
            && receipt.request.message_id == request.message_id
            && receipt.request.command_id == request.command_id,
        "Compaction request changed"
    );
    let mut observation_error = None;
    if !receipt.state.terminal() {
        if !receipt.attempted && !allow_new {
            receipt.state = CompactionState::Rejected;
        } else {
            receipt.state = match advance(
                factory,
                journal,
                record,
                args,
                registration,
                &mut receipt,
                allow_new,
            )
            .await
            {
                Ok(state) => state,
                Err(error) => {
                    let mut detail = format!("Compaction-Abgleich: {error:#}")
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    let mut end = detail.len().min(240);
                    while !detail.is_char_boundary(end) {
                        end -= 1;
                    }
                    detail.truncate(end);
                    observation_error = Some(detail);
                    CompactionState::Unknown
                }
            };
        }
        record
            .compactions
            .insert(request.request_id, receipt.clone());
        tokio::task::block_in_place(|| journal.save(record))?;
    }
    let observed = factory
        .report_compaction(
            record.command.runner_id,
            registration,
            record.command.id,
            &ReportCompaction {
                request_id: request.request_id,
                ownership_epoch: record.command.ownership_epoch,
                state: receipt.state,
                summary: observation_error.unwrap_or_else(|| summary(receipt.state).into()),
            },
        )
        .await?;
    Ok(observed.state.terminal())
}
async fn advance(
    factory: &FactoryClient,
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    registration: RegistrationId,
    receipt: &mut Receipt,
    allow_new: bool,
) -> Result<CompactionState> {
    let execution = record.agent.as_ref().context("No session execution")?;
    ensure!(execution.prompt_attempted, "No agent prompt admitted yet");
    let client = OpenCodeClient::from_registration(
        args.opencode_registration
            .as_ref()
            .context("No OpenCode registration")?,
    )?;
    ensure!(
        execution.endpoint == client.endpoint(),
        "Compaction endpoint changed"
    );
    let session = client
        .session(&receipt.request.session_id)
        .await?
        .context("Compaction session missing")?;
    ensure!(
        session["id"] == receipt.request.session_id
            && session["metadata"]["factory_command"] == record.command.session_root().to_string()
            && execution.matches_session_directory(&record.command, &session),
        "Compaction session identity changed"
    );
    let observed = client
        .compaction_state(&receipt.request.session_id, &receipt.request.message_id)
        .await?;
    if observed != CompactionState::Unknown {
        receipt.attempted = true;
        return Ok(observed);
    }
    if receipt.attempted {
        return Ok(observed);
    }
    ensure!(allow_new, "Compaction admission no longer allowed");
    let held = factory
        .runner_control(
            record.command.runner_id,
            registration,
            record.command.id,
            record.command.ownership_epoch,
        )
        .await?
        .is_some_and(|c| c.state != PauseState::Released);
    if held {
        return Ok(CompactionState::Rejected);
    }
    receipt.attempted = true;
    receipt.state = CompactionState::Unknown;
    record
        .compactions
        .insert(receipt.request.request_id, receipt.clone());
    tokio::task::block_in_place(|| journal.save(record))?;
    client
        .compact(&receipt.request.session_id, &receipt.request.message_id)
        .await
}

#[cfg(test)]
#[path = "../tests/unit/compaction/tests.rs"]
mod tests;
