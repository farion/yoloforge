use super::*;
use crate::store::{intent_inputs, manual_sessions, scheduler, tasks};

// A completed answer can settle a user decision even when the file snapshot
// failed. Never infer that decision from keywords in the assistant's report.
pub(super) fn snapshot_pending(source: &RunnerCommand) -> bool {
    review_snapshot_retry_pending(source) && !legacy_dirty_checkout(source)
}

fn report_available(source: &RunnerCommand) -> bool {
    snapshot_pending(source)
        && response(source).is_some_and(|summary| {
            summary.starts_with(PUBLICATION_BLOCKED_PREFIX)
                && summary
                    .split_once("\n\nAgentenergebnis:\n")
                    .is_some_and(|(_, report)| {
                        !report.trim().is_empty() && !report.starts_with(SESSION_STOPPED_PREFIX)
                    })
        })
}

pub(in crate::store) fn can_review_report(
    tx: &Transaction<'_>,
    source: &RunnerCommand,
) -> Result<bool> {
    if !report_available(source)
        || tasks::stopped_recovery_blocked(tx, source)?
        || !intent_inputs::review_ready(tx, source.id)?
        || !manual_sessions::idle(tx, source)?
        || manual_sessions::has_deferred(tx, source.session_root())?
    {
        return Ok(false);
    }
    // At most one preliminary review per source. After a non-decision the
    // retired validation leaves the original command eligible for recovery.
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM archive_status WHERE command_id=$1 AND final_scan_complete)
        AND NOT EXISTS(SELECT 1 FROM validations WHERE source_id=$1)
        AND ($2 OR EXISTS(SELECT 1 FROM questions WHERE command_id=$1 AND state='answered')
            OR EXISTS(SELECT 1 FROM session_prompt_queue WHERE command_id=$1))",
        params![
            source.id.to_string(),
            source.agent_spec.as_ref().is_some_and(|s| s.manual_turn)
        ],
        |r| r.get(0),
    )?)
}

// Match only user-authored values. Question wording, options, tool output and
// the Implementer's own summary cannot authorize a stop.
pub(super) fn user_quote(directions: &serde_json::Value, quote: &str) -> bool {
    use serde_json::Value;
    fn contains(value: &Value, quote: &str) -> bool {
        match value {
            Value::String(text) => text.contains(quote),
            Value::Array(values) => values.iter().any(|v| contains(v, quote)),
            Value::Object(fields) => fields.values().any(|v| contains(v, quote)),
            _ => false,
        }
    }
    valid_followup(quote)
        && directions.as_array().is_some_and(|turns| {
            turns.iter().any(|turn| {
                contains(&turn["user"], quote)
                    || contains(&turn["followup_prompts"], quote)
                    || turn["answered_questions"].as_array().is_some_and(|items| {
                        items.iter().any(|item| contains(&item["answer"], quote))
                    })
                    || turn["intent_requirements"].as_array().is_some_and(|items| {
                        items.iter().any(|item| contains(&item["user"], quote))
                    })
            })
        })
}

pub(super) fn for_review(
    decision: Option<Decision>,
    implementation_requested: bool,
    source: &RunnerCommand,
    quoted: impl FnOnce(&str) -> Result<bool>,
) -> Result<Option<Decision>> {
    let pending = snapshot_pending(source);
    Ok(match decision {
        Some(Decision::ApproveStop {
            ref no_change_reason,
        }) if !implementation_complete(source)
            || pending && !report_available(source)
            || !quoted(no_change_reason.trim())? =>
        {
            None
        }
        Some(Decision::RequestSnapshot {}) if !pending => None,
        Some(
            Decision::Approve { .. } | Decision::Rework { .. } | Decision::ApproveDecision { .. },
        ) if pending => Some(Decision::RequestSnapshot {}),
        Some(Decision::ApproveDecision { .. }) if implementation_requested => None,
        other => other,
    })
}

pub(super) fn resume_snapshot(
    tx: &Transaction<'_>,
    ticket: &mut Ticket,
    reviewer: CommandId,
) -> Result<()> {
    tx.execute(
        "UPDATE validations SET retired=1 WHERE reviewer_id=$1",
        [reviewer.to_string()],
    )?;
    ticket.status = TicketState::SnapshotRetry;
    ticket.routing_note = SNAPSHOT_RETRY_NOTE.into();
    scheduler::save_ticket(tx, ticket)?;
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/unit/store/validation/decision.rs"]
mod tests;
