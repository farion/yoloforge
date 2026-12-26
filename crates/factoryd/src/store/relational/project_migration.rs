use super::*;

/// One-time migration only. Runtime readers never inspect a serialized record.
/// Unknown fields abort the enclosing transaction instead of disappearing
/// through serde's forward-compatible defaults.
pub(super) fn legacy_project(raw: &str) -> anyhow::Result<Project> {
    fn fields(value: &serde_json::Value, allowed: &[&str]) -> anyhow::Result<()> {
        let object = value
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("Expected a legacy project object"))?;
        anyhow::ensure!(
            object.keys().all(|key| allowed.contains(&key.as_str())),
            "Legacy project contains unmodeled fields; add typed columns before migrating"
        );
        Ok(())
    }
    let value: serde_json::Value = serde_json::from_str(raw)?;
    fields(
        &value,
        &[
            "id",
            "revision",
            "key",
            "name",
            "repository",
            "base_branch",
            "created_unix_ms",
            "deleted",
            "paused",
            "max_sessions",
            "runner_mapping",
            "runner_bindings",
            "mirrors",
            "setup",
            "profile",
            "logo",
        ],
    )?;
    for (name, allowed) in [
        (
            "runner_bindings",
            &["repository_path", "service_registration"][..],
        ),
        ("mirrors", &["path"][..]),
    ] {
        if let Some(map) = value.get(name) {
            for entry in map
                .as_object()
                .ok_or_else(|| anyhow::anyhow!("Invalid project relationship"))?
                .values()
            {
                fields(entry, allowed)?;
            }
        }
    }
    if let Some(logo) = value.get("logo").filter(|v| !v.is_null()) {
        fields(logo, &["png_base64"])?;
    }
    if let Some(setup) = value.get("setup").filter(|v| !v.is_null()) {
        fields(
            setup,
            &[
                "repository_source",
                "runner_id",
                "repository_path",
                "service_registration",
                "harness",
            ],
        )?;
    }
    // ExecutionProfile and ContextPlanning already deny unknown fields.
    Ok(serde_json::from_value(value)?)
}

pub(in super::super) fn migrate_projects(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../../postgres/relational_binary.sql"))?;
    tx.execute_batch(include_str!("../../../postgres/071_relational_projects.sql"))?;
    tx.execute_batch(include_str!("../../../postgres/074_project_harness.sql"))?;
    tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE")?;
    let mut after = 0_u64;
    loop {
        let mut statement = tx
            .prepare("SELECT rowid,id,data FROM projects WHERE rowid>$1 ORDER BY rowid LIMIT 64")?;
        let rows = statement
            .query_map([after], |r| {
                Ok((
                    r.get::<_, u64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<pg::Result<Vec<_>>>()?;
        if rows.is_empty() {
            break;
        }
        for (rowid, key, raw) in rows {
            let project = legacy_project(&raw).map_err(|error| {
                anyhow::anyhow!("Project migration blocked at row {rowid}: {error}")
            })?;
            anyhow::ensure!(
                project.id.to_string() == key,
                "Project migration blocked: record identity mismatch at row {rowid}"
            );
            save_project(tx, &project).map_err(|error| {
                anyhow::anyhow!("Project migration blocked at row {rowid}: {error:?}")
            })?;
            let restored = query_projects(tx, "WHERE p.id=$1", [key]).map_err(|error| {
                anyhow::anyhow!("Project migration readback failed at row {rowid}: {error:?}")
            })?;
            anyhow::ensure!(
                restored == vec![project],
                "Project migration blocked: relational round-trip differs at row {rowid}"
            );
            after = rowid;
        }
    }
    refresh_legacy_project_views(tx)?;
    tx.execute_batch("ALTER TABLE projects
        ALTER COLUMN revision SET NOT NULL,ALTER COLUMN key SET NOT NULL,
        ALTER COLUMN name SET NOT NULL,ALTER COLUMN repository SET NOT NULL,
        ALTER COLUMN base_branch SET NOT NULL,ALTER COLUMN created_ms SET NOT NULL,
        ALTER COLUMN deleted SET NOT NULL,ALTER COLUMN paused SET NOT NULL,
        ALTER COLUMN max_sessions SET NOT NULL,ALTER COLUMN profile_toolchain SET NOT NULL,
        ALTER COLUMN profile_start_command SET NOT NULL,ALTER COLUMN profile_test_command SET NOT NULL,
        ALTER COLUMN profile_provider_id SET NOT NULL,ALTER COLUMN profile_model_id SET NOT NULL,
        DROP COLUMN data;
        CREATE UNIQUE INDEX projects_ticket_key ON projects(key) WHERE key<>''")?;
    Ok(())
}

/// Crash leftovers can retain the old instance-local view even after a Factory
/// process is stopped. Refresh only those existing, strictly identified views;
/// never CASCADE into user objects, drop schemas, or add parallel read views.
pub(super) fn factory_project_view(schema: &str, name: &str, default_grants: bool) -> bool {
    default_grants
        && name == "active_projects"
        && schema.strip_prefix("factory_runtime_").is_some_and(|tail| {
            let parts = tail.split('_').collect::<Vec<_>>();
            parts.len() == 3
                && parts
                    .iter()
                    .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        })
}

pub(super) fn refresh_legacy_project_views(tx: &Transaction<'_>) -> anyhow::Result<()> {
    let mut statement = tx.prepare(
        "SELECT DISTINCT n.nspname,c.relname,c.relacl IS NULL
        FROM pg_depend d
        JOIN pg_attribute a ON a.attrelid=d.refobjid AND a.attnum=d.refobjsubid
        JOIN pg_rewrite r ON r.oid=d.objid
        JOIN pg_class c ON c.oid=r.ev_class JOIN pg_namespace n ON n.oid=c.relnamespace
        WHERE d.classid='pg_rewrite'::regclass AND d.refclassid='pg_class'::regclass
            AND d.refobjid='projects'::regclass AND a.attname='data' AND c.relkind IN ('v','m')",
    )?;
    let views = statement
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    for (schema, name, default_grants) in views {
        anyhow::ensure!(factory_project_view(&schema,&name,default_grants),
            "Project migration blocked by a custom dependent view: {schema}.{name}; adapt this view and its grants explicitly before removing projects.data");
        // Identifiers have just been restricted to the Factory-owned numeric
        // runtime naming convention; no arbitrary identifier is interpolated.
        tx.execute_batch(&format!(
            "DROP VIEW \"{schema}\".\"active_projects\";
            CREATE VIEW \"{schema}\".\"active_projects\" AS
            SELECT id,rowid,revision,key,name,repository,base_branch,created_ms,deleted,
                paused,max_sessions,mapping_kind,mapping_runner FROM projects WHERE NOT deleted"
        ))?;
    }
    Ok(())
}
