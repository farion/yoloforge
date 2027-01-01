//! Declarative fresh schema. No numbered upgrade scripts or source documents.
use super::*;
#[path = "../event_replay/current_schema.rs"]
mod history;
#[path = "native_schema.rs"]
mod native;

pub(super) const SQL: &str = concat!(
    include_str!("../../../postgres/current/core.sql"),
    include_str!("../../../postgres/current/session_navigation.sql"),
    include_str!("../../../postgres/current/runtime_records.sql"),
    include_str!("../../../postgres/current/commands.sql"),
    include_str!("../../../postgres/current/deferred_releases.sql"),
    include_str!("../../../postgres/current/catalogs.sql"),
    include_str!("../../../postgres/current/workflows.sql"),
    include_str!("../../../postgres/current/ancillary.sql"),
    include_str!("../../../postgres/current/direct_feedback.sql"),
    include_str!("../../../postgres/current/purges.sql"),
    include_str!("../../../postgres/current/relationships.sql"),
    include_str!("../../../postgres/current/projects.sql"),
    include_str!("../../../postgres/current/tickets.sql"),
    include_str!("../../../postgres/current/intent_order.sql"),
    include_str!("../../../postgres/current/streams.sql"),
    include_str!("../../../postgres/current/checkpoints.sql"),
    include_str!("../../../postgres/current/project_sync.sql"),
    include_str!("../../../postgres/current/question_answers.sql"),
    include_str!("../../../postgres/076_question_payloads.sql"),
    include_str!("../../../postgres/current/question_answer_images.sql"),
    include_str!("../../../postgres/current/history_attachments.sql"),
    include_str!("../../../postgres/current/integrations.sql"),
    include_str!("../../../postgres/current/integration_support.sql"),
    include_str!("../../../postgres/current/factory_merger.sql"),
    include_str!("../../../postgres/current/main_targets.sql"),
    include_str!("../../../postgres/current/merger_git_output.sql"),
    include_str!("../../../postgres/current/direct_cleanup.sql"),
    include_str!("../../../postgres/current/validation.sql"),
    include_str!("../../../postgres/current/intent_checks.sql"),
    include_str!("../../../postgres/current/handoffs.sql"),
    include_str!("../../../postgres/current/settings_values.sql"),
    include_str!("../../../postgres/current/google_usage.sql"),
    include_str!("../../../postgres/current/intent_inferred_mcps.sql"),
    include_str!("../../../postgres/current/engineer_origins.sql"),
    include_str!("../../../postgres/current/agent_cleanup.sql"),
    include_str!("../../../postgres/current/intent_interviews.sql"),
    include_str!("../../../postgres/current/direct_queue_retries.sql"),
    include_str!("../../../postgres/current/agent_repairs.sql"),
    include_str!("../../../postgres/current/integration_ownership.sql"),
    include_str!("../../../postgres/current/prompt_cancellation.sql"),
    include_str!("../../../postgres/current/release_returns.sql"),
    include_str!("../../../postgres/current/statistics.sql"),
    include_str!("../../../postgres/current/token_projection.sql"),
    include_str!("../../../postgres/current/conversation_order.sql"),
    include_str!("../../../postgres/current/runner_checkouts.sql"),
    include_str!("../../../postgres/current/checkout_repairs.sql"),
    include_str!("../../../postgres/current/chat_admin.sql"),
    include_str!("../../../postgres/current/decisions.sql"),
    include_str!("../../../postgres/current/purge_events.sql"),
    include_str!("../../../postgres/current/purge_sources.sql"),
    include_str!("../../../postgres/current/background.sql"),
    include_str!("../../../postgres/current/release_tag.sql"),
    include_str!("../../../postgres/current/capacity.sql"),
    include_str!("../../../postgres/current/notifications.sql"),
    include_str!("../../../postgres/current/integration_reads.sql"),
    include_str!("../../../postgres/current/model_reasoning.sql"),
    include_str!("../../../postgres/current/chat_checkout_sync.sql"),
    include_str!("../../../postgres/current/indexes.sql"),
    include_str!("../../../postgres/current/archived_intents.sql"),
    include_str!("../../../postgres/current/integration_lookup.sql"),
);

pub(super) const INSTALL: &[&str] = &[
    SQL,
    native::SQL,
    include_str!("../../../postgres/current/archive_body_source.sql"),
    history::SQL,
    include_str!("../../../postgres/196_targeted_work.sql"),
    include_str!("../../../postgres/196_purge_inputs.sql"),
    include_str!("../../../postgres/current/scoped_owners.sql"),
];

pub(super) fn install(tx: &Transaction<'_>) -> anyhow::Result<()> {
    for batch in INSTALL {
        tx.execute_batch(batch)?;
    }
    Ok(())
}
