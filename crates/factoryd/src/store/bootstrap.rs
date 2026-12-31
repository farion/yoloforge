//! Direct current-schema installation and the explicitly bounded release bridge.
use super::*;
mod bridge;
mod current;

/// Release 0.2.142 is the oldest supported bridge input. The next cleanup
/// release must raise this to 190 and remove `bridge`, not use a calendar switch.
pub(super) const MINIMUM_SCHEMA: u32 = 166;
pub(super) const CURRENT_SCHEMA: u32 = 207;

fn validate_existing(version: i64) -> anyhow::Result<()> {
    anyhow::ensure!((i64::from(MINIMUM_SCHEMA)..=i64::from(CURRENT_SCHEMA)).contains(&version),
        "Factory PostgreSQL schema {version} is not supported; this release accepts existing schemas {MINIMUM_SCHEMA}..={CURRENT_SCHEMA}. Upgrade older installations through release 0.2.142 (schema 166); newer installations require their matching Factory release.");
    Ok(())
}

fn existing_version(rows: u64, version: Option<i64>) -> anyhow::Result<u32> {
    anyhow::ensure!(rows==1,
                "Factory PostgreSQL factory_schema must contain exactly one version row, found {rows}; refusing to modify this installation");
    let version=version.ok_or_else(||anyhow::anyhow!(
                "Factory PostgreSQL factory_schema contains a NULL version; refusing to modify this installation"))?;
    validate_existing(version)?;
    Ok(version as u32)
}

impl Store {
    pub(super) fn initialize(path: &Path, mut db: Connection) -> anyhow::Result<Self> {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Only competing schema installers need serialization, including first install.
        tx.execute_batch(
            "SELECT pg_advisory_xact_lock(hashtextextended(current_schema(),74320196))",
        )?;
        let initialized: bool = tx.query_row(
            "SELECT to_regclass(format('%I.factory_schema',current_schema())) IS NOT NULL",
            [],
            |row| row.get(0),
        )?;
        if initialized {
            // No schema, history, file or state writes before the version fence.
            let (rows, version): (u64, Option<i64>) = tx.query_row(
                "SELECT COUNT(*),MIN(version) FROM factory_schema",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            bridge::upgrade(&tx, existing_version(rows, version)?)?;
        } else {
            // A missing marker is only a fresh installation in an empty schema.
            let existing: Option<String> = tx.query_row(
                "SELECT (SELECT pg_describe_object(d.classid,d.objid,d.objsubid)
                 FROM pg_depend d WHERE d.refclassid='pg_namespace'::regclass
                     AND d.refobjid=current_schema()::regnamespace
                 ORDER BY d.classid,d.objid,d.objsubid LIMIT 1)",
                [],
                |row| row.get(0),
            )?;
            anyhow::ensure!(existing.is_none(),
                "Factory PostgreSQL schema has existing object {} but no factory_schema version; refusing to modify an unversioned installation",
                existing.as_deref().unwrap_or_default());
            current::install(&tx)?;
        }
        intent_state::ensure_contract(&tx).map_err(|error| {
            anyhow::anyhow!("Current Intent state contract installation failed: {error:?}")
        })?;
        verify_current(&tx)?;
        releases::fail_active(&tx, None).map_err(|error| {
            anyhow::anyhow!("Could not recover interrupted releases: {error:?}")
        })?;
        let has_secrets = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM settings_values WHERE ciphertext IS NOT NULL)
            OR EXISTS(SELECT 1 FROM google_usage_settings)",
            [],
            |row| row.get::<_, bool>(0),
        )?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let mut key_path = path.as_os_str().to_os_string();
        key_path.push(".values-key");
        let vault = settings_values::Vault::open(std::path::Path::new(&key_path), has_secrets)?;
        tx.commit()?;
        let pool = pg::Pool::new(db)?;
        let mut retired_push_path = path.as_os_str().to_os_string();
        retired_push_path.push(".android-push.json");
        match std::fs::remove_file(retired_push_path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(anyhow::anyhow!(
                    "Could not remove retired Android Inbox push settings: {error}"
                ))
            }
        }
        let mut sync_path = path.as_os_str().to_os_string();
        sync_path.push(".project-sync");
        Ok(Self(
            Arc::new(pool),
            Arc::new(tokio::sync::Notify::new()),
            Arc::new(sync_path.into()),
            Some(Arc::new(vault)),
            Default::default(),
            Default::default(),
        ))
    }
}

fn verify_current(tx: &Transaction<'_>) -> anyhow::Result<()> {
    let version: u32 = tx.query_row("SELECT version FROM factory_schema", [], |row| row.get(0))?;
    anyhow::ensure!(
        version == CURRENT_SCHEMA,
        "Factory PostgreSQL initialization produced schema {version}, expected {CURRENT_SCHEMA}"
    );
    let json_columns: u64 = tx.query_row(
        "SELECT COUNT(*) FROM information_schema.columns
         WHERE table_schema=current_schema() AND data_type IN ('json','jsonb')",
        [],
        |row| row.get(0),
    )?;
    anyhow::ensure!(
        json_columns == 0,
        "Database schema contains {json_columns} JSON/JSONB column(s); zero JSON is permitted."
    );
    let is_json_checks: u64 = tx.query_row(
        "SELECT COUNT(*) FROM pg_constraint c JOIN pg_namespace n ON n.oid=c.connamespace
         WHERE n.nspname=current_schema() AND c.contype='c' AND pg_get_constraintdef(c.oid) ILIKE '%IS JSON%'",
        [], |row| row.get(0))?;
    anyhow::ensure!(is_json_checks == 0, "Database schema contains {is_json_checks} IS JSON check constraint(s); zero JSON is permitted.");
    let legacy_doc_columns: u64 = tx.query_row(
        "SELECT COUNT(*) FROM information_schema.columns WHERE table_schema=current_schema()
         AND ((table_name<>'archive_blob_chunks' AND column_name='data')
              OR column_name IN ('payload','response','pending_turn','archive_metadata','desktop_metadata','snapshot_metadata','input_hashes','scope_ids'))",
        [], |row| row.get(0))?;
    anyhow::ensure!(legacy_doc_columns == 0, "Database schema contains {legacy_doc_columns} legacy document column(s); zero JSON is permitted.");
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/bootstrap.rs"]
mod tests;
