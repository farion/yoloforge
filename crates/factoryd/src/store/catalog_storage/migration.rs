use super::*;

pub(in super::super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../../postgres/071_relational_catalogs.sql"))?;
    tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE")?;

    // Devices
    {
        let mut stmt = tx.prepare("SELECT id,revoked<>0,data FROM devices ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?, r.get::<_, String>(2)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (id, revoked, raw) in rows {
            let d: Device = serde_json::from_str(&raw)?;
            anyhow::ensure!(d.id.to_string() == id && d.revoked == revoked, "Device mismatch for {id}");
            tx.execute(
                "UPDATE devices SET name=$2,role=$3,runner_id=$4,created_ms=$5 WHERE id=$1",
                params![id, d.name, device_role_str(d.role), d.runner_id.map(|r| r.to_string()), d.created_unix_ms],
            )?;
        }
    }

    // Knowledge
    {
        let mut stmt = tx.prepare("SELECT id,data FROM knowledge ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (id, raw) in rows {
            let n: KnowledgeNote = serde_json::from_str(&raw)?;
            anyhow::ensure!(n.id.to_string() == id, "Knowledge ID mismatch for {id}");
            save_knowledge(tx, &n).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Notifications
    {
        let mut stmt = tx.prepare("SELECT id,data FROM notifications ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, u64>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (id, raw) in rows {
            let n: Notification = serde_json::from_str(&raw)?;
            anyhow::ensure!(n.id == id, "Notification ID mismatch for {id}");
            tx.execute(
                "UPDATE notifications SET project_id=$2,command_id=$3,question_id=$4,ticket_id=$5,title=$6,kind=$7,created_ms=$8 WHERE id=$1",
                params![
                    id,
                    n.project_id.map(|v| v.to_string()),
                    n.command_id.map(|v| v.to_string()),
                    n.question_id.map(|v| v.to_string()),
                    n.ticket_id.map(|v| v.to_string()),
                    n.title,
                    n.kind,
                    n.created_unix_ms,
                ],
            )?;
        }
    }

    // Project releases
    {
        let mut stmt = tx.prepare("SELECT id,project_id,data FROM project_releases ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (id, project_id, raw) in rows {
            let r: Release = serde_json::from_str(&raw)?;
            anyhow::ensure!(r.id.to_string() == id && r.project.to_string() == project_id, "Release mismatch for {id}");
            tx.execute(
                "UPDATE project_releases SET runner_id=$2,status=$3,started_ms=$4,script=$5,checkout_commit=$6,checkout_dirty=$7 WHERE id=$1",
                params![id, r.runner.to_string(), release_status_str(r.status), r.started_unix_ms, r.script, r.checkout_commit, r.checkout_dirty],
            )?;
            write_release_attributes(tx, r.id, &r.attributes).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Factory model settings
    if let Some(raw) = tx.query_row("SELECT data FROM factory_model_settings WHERE id=1", [], |r| r.get::<_, String>(0)).optional()? {
        let s: FactoryModelSettings = serde_json::from_str(&raw)?;
        save_factory_models(tx, &s).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    }

    // Project model settings
    {
        let mut stmt = tx.prepare("SELECT project_id,data FROM project_model_settings ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (project_id, raw) in rows {
            let s: ProjectModelSettings = serde_json::from_str(&raw)?;
            save_project_models(tx, &project_id, &s).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Task models
    {
        let mut stmt = tx.prepare("SELECT ticket_id,data FROM task_models ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (ticket_id, raw) in rows {
            let m: TaskModels = serde_json::from_str(&raw)?;
            let tid: TicketId = ticket_id.parse().map_err(|_| anyhow::anyhow!("Invalid ticket_id {ticket_id}"))?;
            save_task_models(tx, tid, &m).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Model OAuth completions
    {
        let mut stmt = tx.prepare("SELECT access_id,attempt_id,result FROM model_oauth_completions WHERE result IS NOT NULL")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (access, attempt, raw) in rows {
            let val: serde_json::Value = serde_json::from_str(&raw)?;
            save_oauth_outcome(tx, &access, &attempt, &val).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Project skills
    {
        let mut stmt = tx.prepare("SELECT project_id,data FROM project_skills ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (project_id, raw) in rows {
            let s: ProjectSkills = serde_json::from_str(&raw)?;
            let pid: ProjectId = project_id.parse().map_err(|_| anyhow::anyhow!("Invalid project_id"))?;
            save_project_skills(tx, pid, &s).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Task skills
    {
        let mut stmt = tx.prepare("SELECT ticket_id,data FROM task_skills ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (ticket_id, raw) in rows {
            let profile = if raw.starts_with('{') {
                serde_json::from_str::<super::super::skills::SkillProfile>(&raw)?
            } else {
                super::super::skills::SkillProfile { repo: serde_json::from_str(&raw)?, factory: Vec::new() }
            };
            let tid: TicketId = ticket_id.parse().map_err(|_| anyhow::anyhow!("Invalid ticket_id"))?;
            save_task_skills(tx, tid, &profile).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Factory skill versions
    {
        let mut stmt = tx.prepare("SELECT id,version,summary,files FROM factory_skill_versions ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (id, version, sum_raw, files_raw) in rows {
            let sum: FactorySkillSummary = serde_json::from_str(&sum_raw)?;
            let files: BTreeMap<String, String> = serde_json::from_str(&files_raw)?;
            anyhow::ensure!(sum.reference.id == id && sum.reference.version == version, "Factory skill mismatch");
            tx.execute("UPDATE factory_skill_versions SET name=$3,description=$4 WHERE id=$1 AND version=$2",
                params![id, version, sum.name, sum.description])?;
            for (pos, (path, content)) in files.iter().enumerate() {
                tx.execute(
                    "INSERT INTO factory_skill_files(skill_id,version,position,path,content_utf8) VALUES($1,$2,$3,$4,$5)",
                    params![id, version, pos, path, content.as_bytes()],
                )?;
            }
        }
    }

    // Local MCP catalog
    if let Some(raw) = tx.query_row("SELECT data FROM local_mcp_catalog WHERE id=1", [], |r| r.get::<_, String>(0)).optional()? {
        let mut val: serde_json::Value = serde_json::from_str(&raw)?;
        if let Some(entries) = val["entries"].as_array_mut() {
            for e in entries {
                if e.get("all_runners").is_none() {
                    e["all_runners"] = serde_json::json!(true);
                }
            }
        }
        let catalog: LocalMcpCatalog = serde_json::from_value(val)?;
        save_local_mcp_catalog(tx, &catalog).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    }

    // Project local MCPs
    {
        let mut stmt = tx.prepare("SELECT project_id,data FROM project_local_mcps ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (project_id, raw) in rows {
            let s: ProjectLocalMcps = serde_json::from_str(&raw)?;
            let pid: ProjectId = project_id.parse().map_err(|_| anyhow::anyhow!("Invalid project_id"))?;
            save_project_mcps(tx, pid, &s).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Task local MCPs
    {
        #[derive(serde::Deserialize)]
        struct LegacyTaskMcps {
            entries: Vec<LocalMcp>,
            #[serde(default)]
            remote: Vec<RemoteMcpRef>,
            optional: Vec<String>,
        }
        let mut stmt = tx.prepare("SELECT ticket_id,data FROM task_local_mcps ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (ticket_id, raw) in rows {
            let m: LegacyTaskMcps = serde_json::from_str(&raw)?;
            let tid: TicketId = ticket_id.parse().map_err(|_| anyhow::anyhow!("Invalid ticket_id"))?;
            save_task_mcps(tx, tid, &McpProfile { local: m.entries, remote: m.remote }, &m.optional)
                .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Remote MCPs
    {
        let mut stmt = tx.prepare("SELECT id,data,sealed FROM remote_mcps ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<Vec<u8>>>(2)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (id, raw, sealed) in rows {
            let val: serde_json::Value = serde_json::from_str(&raw)?;
            if val.get("deleted") == Some(&serde_json::Value::Bool(true)) {
                let rev = val["revision"].as_u64().ok_or_else(|| anyhow::anyhow!("Missing revision on deleted remote_mcp {id}"))?;
                tombstone_remote_mcp(tx, &id, Revision(rev)).map_err(|e| anyhow::anyhow!("{e:?}"))?;
            } else {
                let meta: RemoteMcp = serde_json::from_value(val)?;
                anyhow::ensure!(meta.reference.id == id, "RemoteMcp ID mismatch for {id}");
                save_remote_mcp_row(tx, &meta, sealed).map_err(|e| anyhow::anyhow!("{e:?}"))?;
            }
        }
    }

    tx.execute_batch("
        ALTER TABLE devices DROP COLUMN data,
            ALTER COLUMN name SET NOT NULL, ALTER COLUMN role SET NOT NULL, ALTER COLUMN created_ms SET NOT NULL;
        ALTER TABLE knowledge DROP COLUMN data,
            ALTER COLUMN revision SET NOT NULL, ALTER COLUMN title SET NOT NULL,
            ALTER COLUMN content SET NOT NULL, ALTER COLUMN source SET NOT NULL, ALTER COLUMN created_ms SET NOT NULL;
        ALTER TABLE notifications DROP COLUMN data,
            ALTER COLUMN title SET NOT NULL, ALTER COLUMN kind SET NOT NULL, ALTER COLUMN created_ms SET NOT NULL;
        ALTER TABLE project_releases DROP COLUMN data,
            ALTER COLUMN runner_id SET NOT NULL, ALTER COLUMN status SET NOT NULL,
            ALTER COLUMN started_ms SET NOT NULL, ALTER COLUMN script SET NOT NULL;
        ALTER TABLE factory_model_settings DROP COLUMN data, ALTER COLUMN revision SET NOT NULL;
        ALTER TABLE project_model_settings DROP COLUMN data, ALTER COLUMN revision SET NOT NULL;
        ALTER TABLE task_models DROP COLUMN data;
        ALTER TABLE model_oauth_completions DROP COLUMN result;
        ALTER TABLE project_skills DROP COLUMN data, ALTER COLUMN revision SET NOT NULL;
        ALTER TABLE task_skills DROP COLUMN data, ALTER COLUMN repo_selected SET NOT NULL;
        ALTER TABLE factory_skill_versions DROP COLUMN summary, DROP COLUMN files,
            ALTER COLUMN name SET NOT NULL, ALTER COLUMN description SET NOT NULL;
        ALTER TABLE local_mcp_catalog DROP COLUMN data, ALTER COLUMN revision SET NOT NULL;
        ALTER TABLE project_local_mcps DROP COLUMN data, ALTER COLUMN revision SET NOT NULL;
        ALTER TABLE task_local_mcps DROP COLUMN data;
        ALTER TABLE remote_mcps DROP COLUMN data,
            ALTER COLUMN revision SET NOT NULL, ALTER COLUMN deleted SET NOT NULL,
            ADD CONSTRAINT remote_mcps_active_complete CHECK(
                deleted OR (name IS NOT NULL AND url IS NOT NULL AND auth_kind IS NOT NULL AND has_key IS NOT NULL));
    ")?;
    Ok(())
}
