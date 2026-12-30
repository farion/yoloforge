//! Temporary, transactional bridge from the release-0.2.142 schema.
use super::*;

// Keep the shipped idempotent convergence for divergent 168/169/170 branches.
const ACTIVITY: &str = include_str!("../../../postgres/168_statistics_activity_lookup.sql");

pub(super) fn upgrade(tx: &Transaction<'_>, mut version: u32) -> anyhow::Result<()> {
    for (from, sql) in pending_steps(version) {
        if version == from {
            tx.execute_batch(sql)?;
            version += 1;
            tx.execute("UPDATE factory_schema SET version=$1", [version])?;
        }
    }
    if version == 186 {
        // Additive closed historical contracts preserve every older history row.
        structured_storage::migrate_event_replay_contracts(tx)?;
        version = 187;
    }
    if version == 187 {
        version = 188;
    }
    if version == 188 {
        // Version 188 shipped attachments and navigation on separate branches.
        // Both migrations are idempotent, preserving either installed variant.
        tx.execute_batch(include_str!("../../../postgres/188_history_attachments.sql"))?;
        tx.execute_batch(include_str!("../../../postgres/189_session_navigation.sql"))?;
        // Deliberate downgrade fence. No replay or reactivation of stored work.
        version = 189;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 189 {
        tx.execute_batch(include_str!("../../../postgres/current/integration_reads.sql"))?;
        version = 190;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 190 {
        tx.execute_batch(INTERRUPT_HISTORY)?;
        version = 191;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 191 {
        tx.execute_batch(include_str!("../../../postgres/current/checkout_repairs.sql"))?;
        version = 192;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 192 {
        tx.execute_batch(include_str!("../../../postgres/current/purge_events.sql"))?;
        version = 193;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 193 {
        // Schema 193 shipped purge notifications and model reasoning separately.
        // Reasoning DDL is transactional, so its root relation marks that variant.
        let reasoning_installed: bool = tx.query_row(
            "SELECT to_regclass(format('%I.factory_reasoning',current_schema())) IS NOT NULL",
            [], |row| row.get(0))?;
        if !reasoning_installed {
            tx.execute_batch(include_str!("../../../postgres/current/model_reasoning.sql"))?;
        }
        structured_storage::migrate_event_replay_contracts(tx)?;
        tx.execute_batch(include_str!("../../../postgres/current/purge_events.sql"))?;
        version = 194;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 194 {
        tx.execute_batch(include_str!("../../../postgres/current/deferred_releases.sql"))?;
        structured_storage::migrate_event_replay_contracts(tx)?;
        version = 195;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 195 {
        tx.execute_batch(include_str!("../../../postgres/196_targeted_work.sql"))?;
        tx.execute_batch(include_str!("../../../postgres/196_purge_inputs.sql"))?;
        version = 196;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 196 {
        tx.execute_batch(include_str!("../../../postgres/current/chat_checkout_sync.sql"))?;
        structured_storage::migrate_event_replay_contracts(tx)?;
        version = 197;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 197 {
        tx.execute_batch("ALTER TABLE direct_result_intents ADD COLUMN message_id text,
            ADD UNIQUE(direct_id,message_id)")?;
        version = 198;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 198 {
        tx.execute_batch("DROP INDEX IF EXISTS project_merger_git_integration_preview;
            DROP TRIGGER IF EXISTS integration_read_merger ON project_mergers;
            DROP FUNCTION IF EXISTS factory_integration_read_merger();
            DROP TRIGGER IF EXISTS integration_read_git_arguments ON project_merger_git_arguments;
            DROP TRIGGER IF EXISTS integration_read_git_output ON project_merger_git_output;")?;
        tx.execute_batch(include_str!("../../../postgres/current/integration_lookup.sql"))?;
        // Older installations can have repair prompts predating explicit ownership.
        tx.execute_batch("INSERT INTO integration_merger_commands(integration,command_id)
            SELECT i.sequence,e.command_id FROM factory_merger_executions e
            JOIN command_agents a ON a.command_id=e.command_id AND a.role='merger'
            JOIN project_integrations i ON i.project_id=e.project_id
              AND split_part(factory_native_text(substring(a.prompt_utf8 FROM 1 FOR 48)), ' ', 1)
                    ='factory_personal_merge='||i.sequence::text
            WHERE NOT EXISTS (SELECT 1 FROM integration_merger_commands own WHERE own.command_id=e.command_id)
            ON CONFLICT(command_id) DO NOTHING")?;
        version = 199;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 199 {
        tx.execute_batch(include_str!("../../../postgres/current/scoped_owners.sql"))?;
        version = 200;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 200 {
        tx.execute_batch("ALTER TABLE projects ADD COLUMN cross_project_logs boolean NOT NULL DEFAULT false")?;
        structured_storage::migrate_event_replay_contracts(tx)?;
        version = 201;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 201 {
        tx.execute_batch("ALTER TABLE tickets ADD COLUMN keep_active boolean NOT NULL DEFAULT false")?;
        tx.execute_batch(include_str!("../../../postgres/current/archived_intents.sql"))?;
        version = 202;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 202 {
        tx.execute_batch(include_str!("../../../postgres/current/archive_body_source.sql"))?;
        version = 203;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 203 {
        tx.execute_batch(include_str!("../../../postgres/204_chat_admin_history.sql"))?;
        version = 204;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 204 {
        tx.execute_batch(include_str!("../../../postgres/current/release_tag.sql"))?;
        version = 205;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    if version == 205 {
        tx.execute_batch(include_str!("../../../postgres/current/direct_feedback.sql"))?;
        version = 206;
        tx.execute("UPDATE factory_schema SET version=$1", [version])?;
    }
    anyhow::ensure!(version == CURRENT_SCHEMA, "Factory PostgreSQL bridge stopped at schema {version}");
    Ok(())
}

// Schema 186's generated additive bridge already creates this relation. Later
// entry versions need the same generated contract, without replaying older DDL.
const INTERRUPT_HISTORY: &str = concat!(
    include_str!("../../../postgres/event_replay_history/187_history_interrupt_session.sql"),
    include_str!("../../../postgres/event_replay_history/187_history_interrupt_session_guard.sql"),
    include_str!("../../../postgres/event_replay_history/187_event_source_guard.sql"),
);

fn pending_steps(version: u32) -> impl Iterator<Item=(u32,&'static str)> {
    STEPS.iter().copied().filter(move |(from,_)|*from>=version)
}

const STEPS: &[(u32, &str)] = &[
    (166, include_str!("../../../postgres/167_intent_inputs.sql")),
    (167, ACTIVITY),
    (168, concat!(include_str!("../../../postgres/current/chat_admin.sql"),
        include_str!("../../../postgres/168_statistics_activity_lookup.sql"),
        include_str!("../../../postgres/169_token_assignment_event_lookup.sql"))),
    (169, concat!(include_str!("../../../postgres/current/chat_admin.sql"),
        include_str!("../../../postgres/168_statistics_activity_lookup.sql"),
        include_str!("../../../postgres/169_token_assignment_event_lookup.sql"),
        include_str!("../../../postgres/170_purge_history_lookup.sql"))),
    (170, concat!(include_str!("../../../postgres/current/chat_admin.sql"),
        include_str!("../../../postgres/168_statistics_activity_lookup.sql"),
        include_str!("../../../postgres/169_token_assignment_event_lookup.sql"),
        include_str!("../../../postgres/170_purge_history_lookup.sql"))),
    (171, include_str!("../../../postgres/168_statistics_measurements.sql")),
    (172, include_str!("../../../postgres/173_scoped_scheduler_purge_lookup.sql")),
    (173, include_str!("../../../postgres/current/decisions.sql")),
    (174, include_str!("../../../postgres/175_background_work.sql")),
    (175, include_str!("../../../postgres/176_event_notifications.sql")),
    (176, include_str!("../../../postgres/177_maintenance_notifications.sql")),
    (177, concat!("ALTER TABLE background_work DROP CONSTRAINT background_work_kind_check;
        ALTER TABLE background_work ADD CONSTRAINT background_work_kind_check CHECK
        (kind IN ('orchestration','statistics','decisions','tokens','purges','desktop','capacity'));",
        include_str!("../../../postgres/current/capacity.sql"),
        "INSERT INTO background_work(kind,project_id) SELECT 'capacity',id FROM projects
         ON CONFLICT(kind,project_id) DO UPDATE SET revision=excluded.revision,ready_ms=0;")),
    (178, include_str!("../../../postgres/179_release_tag_error.sql")),
    (179, concat!(include_str!("../../../postgres/current/purge_events.sql"),
        include_str!("../../../postgres/current/purge_sources.sql"),
        "UPDATE input_purges SET checked_ms=0 WHERE complete=0 AND prepared=0;")),
    (180, include_str!("../../../postgres/181_purge_retry_policy.sql")),
    (181, include_str!("../../../postgres/182_input_purge_notifications.sql")),
    (182, include_str!("../../../postgres/183_runner_observations.sql")),
    (183, include_str!("../../../postgres/184_scoped_notifications.sql")),
    (184, include_str!("../../../postgres/185_sync_observation_scope.sql")),
    (185, include_str!("../../../postgres/186_work_input_scope.sql")),
];

#[cfg(test)]
#[path = "../../../tests/unit/store/bootstrap_bridge.rs"]
mod tests;
