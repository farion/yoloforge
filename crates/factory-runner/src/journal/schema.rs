//! One current schema and the bounded, lossless 0.2.142 upgrade bridge.
use super::*;

/// Read-only admission. No pragma that writes, transaction, DDL, or sidecar
/// creation may precede this check for an existing journal.
pub(super) fn validate(db: &Connection, server: &str, runner: RunnerId) -> Result<u32> {
    let version: u32 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    ensure!(
        version <= SCHEMA_VERSION,
        "runner journal schema is too new: {version}"
    );
    if version == 0 {
        let objects: i64 =
            db.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
        ensure!(objects == 0, "runner journal schema 0 is not empty");
        return Ok(version);
    }
    ensure!(
        matches!(version, 36..=SCHEMA_VERSION),
        "unsupported runner journal schema {version}; upgrade through release 0.2.142 first"
    );
    let (saved_server, saved_runner): (String, String) =
        db.query_row("SELECT server,runner FROM identity WHERE id=1", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
    ensure!(
        saved_server == server.trim_end_matches('/') && saved_runner == runner.to_string(),
        "journal belongs to a different runner or server"
    );
    Ok(version)
}

pub(super) fn install(
    tx: &Transaction<'_>,
    version: u32,
    server: &str,
    runner: RunnerId,
) -> Result<()> {
    match version {
        0 => {
            // Fresh databases never pass through an obsolete schema or codec.
            for ddl in [
                include_str!("schema.sql"),
                checkpoints::DDL,
                repositories::DDL,
                crate::hosting::receipts::DDL,
                operations::DDL,
                observations::DDL,
                command_inputs::DDL,
                executions::DDL,
                outcomes::DDL,
                review_evidence::DDL,
                question_receipts::DDL,
                archive_outbox::DDL,
                statistics::DDL,
                statistics::LOCAL_MEASUREMENTS_DDL,
            ] {
                tx.execute_batch(ddl)?;
            }
            tx.execute_batch("CREATE INDEX command_agent_result_recovery
                ON command_agent_results(source,phase,runner_publication_blocked(summary),command_id);
                CREATE INDEX command_inputs_merger_policy
                ON command_inputs(runner_merger_publication_eligible(agent_role,agent_prompt),command_id);")?;
            tx.execute(
                "INSERT INTO identity VALUES(1,?1,?2)",
                params![server.trim_end_matches('/'), runner.to_string()],
            )?;
        }
        36 => {
            // Only add measurement storage. Do not reset source cursors,
            // delivery receipts, command state, or historical execution facts.
            tx.execute_batch(statistics::LOCAL_MEASUREMENTS_DDL)?;
            tx.execute_batch("ALTER TABLE statistics_sessions ADD COLUMN import_error TEXT NOT NULL DEFAULT '';
                ALTER TABLE statistics_sessions ADD COLUMN import_registration TEXT NOT NULL DEFAULT '';")?;
        }
        37..=41 => {}
        SCHEMA_VERSION => return Ok(()),
        _ => anyhow::bail!("unsupported runner journal schema {version}"),
    }
    if version < 39 {
        tx.execute_batch(
            "ALTER TABLE command_inputs ADD COLUMN agent_reasoning_variant TEXT;
            ALTER TABLE checkpoint_operations ADD COLUMN reasoning_variant TEXT;",
        )?;
    }
    if version < 40 {
        tx.execute_batch(chat_sync::DDL)?;
    }
    if version < 41 {
        tx.execute_batch("ALTER TABLE chat_checkout_turns ADD COLUMN unfinished_contents TEXT;")?;
    }
    tx.execute_batch("ALTER TABLE identity ADD COLUMN last_registration TEXT;")?;
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(())
}

impl Journal {
    pub(crate) fn previous_registration(&self) -> Result<Option<RegistrationId>> {
        let value: Option<String> = self.db.query_row(
            "SELECT last_registration FROM identity WHERE id=1",
            [],
            |row| row.get(0),
        )?;
        Ok(value.map(|id| id.parse()).transpose()?)
    }

    pub(crate) fn remember_registration(&self, id: RegistrationId) -> Result<()> {
        self.db.execute(
            "UPDATE identity SET last_registration=?1 WHERE id=1 AND last_registration IS NOT ?1",
            [id.to_string()],
        )?;
        Ok(())
    }
}
