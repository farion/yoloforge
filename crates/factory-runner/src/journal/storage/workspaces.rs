use super::*;

pub(super) fn encode_spec(spec: &WorkspaceSpec) -> Result<SpecCols> {
    let setup_harness_enabled = match spec.setup.as_ref().map(|s| &s.harness) {
        None => None,
        Some(None) => Some(0),
        Some(Some(value)) => {
            NativeHarness::parse(Some(value)).map_err(anyhow::Error::msg)?;
            Some(1)
        },
    };
    let (git_tag_kind, git_tag_name) = match spec.target_git.as_ref().and_then(|g| g.tag.as_ref()) {
        None => (None, None),
        Some(TargetTag::Named { name }) => (Some("named"), Some(name.clone())),
        Some(TargetTag::Patch) => (Some("patch"), None),
        Some(TargetTag::Minor) => (Some("minor"), None),
        Some(TargetTag::Major) => (Some("major"), None),
    };
    let cp = spec.checkpoint.as_ref();
    let setup = spec.setup.as_ref();
    let git = spec.target_git.as_ref();
    Ok(SpecCols {
        project_id: spec.project_id.to_string(),
        branch: spec.branch.clone(),
        base_branch: spec.base_branch.clone(),
        checkpoint_command: cp.map(|c| c.command_id.to_string()),
        checkpoint_commit: cp.map(|c| c.commit.clone()),
        checkpoint_sha256: cp.map(|c| c.bundle_sha256.clone()),
        checkpoint_bytes: cp.map(|c| c.bundle_bytes.to_string()),
        setup_runner: setup.map(|s| s.runner_id.to_string()),
        setup_source: setup.map(|s| s.repository_source.clone()),
        setup_path: setup.map(|s| s.repository_path.clone()),
        setup_registration: setup.map(|s| s.service_registration.clone()),
        setup_harness_enabled,
        git_present: i64::from(git.is_some()),
        git_resume: git.map(|g| i64::from(g.resume)),
        git_commit: git.map(|g| i64::from(g.commit)),
        git_commit_message: git.and_then(|g| g.commit_message.clone()),
        git_tag_kind,
        git_tag_name,
        git_push: git.map(|g| i64::from(g.push)),
        git_remote: git.and_then(|g| g.remote.clone()),
    })
}

pub(super) fn decode_spec(r: &Row<'_>, offset: usize) -> Result<WorkspaceSpec> {
    let project_id: ProjectId = r.get::<_, String>(offset)?.parse()?;
    let branch: String = r.get(offset + 1)?;
    let base_branch: String = r.get(offset + 2)?;
    let checkpoint = match r.get::<_, Option<String>>(offset + 3)? {
        Some(cmd) => Some(CheckpointImport {
            command_id: cmd.parse()?,
            commit: r.get(offset + 4)?,
            bundle_sha256: r.get(offset + 5)?,
            bundle_bytes: r.get::<_, String>(offset + 6)?.parse()?,
        }),
        None => None,
    };
    let setup = match r.get::<_, Option<String>>(offset + 7)? {
        Some(runner) => Some(ProjectSetup {
            runner_id: runner.parse()?,
            repository_source: r.get(offset + 8)?,
            repository_path: r.get(offset + 9)?,
            service_registration: r.get(offset + 10)?,
            harness: if r.get::<_, Option<i64>>(offset + 11)?.unwrap_or(0) != 0 {
                Some(serde_json::json!({}))
            } else {
                None
            },
        }),
        None => None,
    };
    let target_git = if r.get::<_, i64>(offset + 12)? != 0 {
        let tag = match r.get::<_, Option<String>>(offset + 16)?.as_deref() {
            None => None,
            Some("named") => Some(TargetTag::Named { name: r.get::<_, String>(offset + 17)? }),
            Some("patch") => Some(TargetTag::Patch),
            Some("minor") => Some(TargetTag::Minor),
            Some("major") => Some(TargetTag::Major),
            Some(other) => anyhow::bail!("Unknown git tag kind {other}"),
        };
        Some(TargetGitPlan {
            resume: r.get::<_, i64>(offset + 13)? != 0,
            commit: r.get::<_, i64>(offset + 14)? != 0,
            commit_message: r.get(offset + 15)?,
            tag,
            push: r.get::<_, i64>(offset + 18)? != 0,
            remote: r.get(offset + 19)?,
        })
    } else {
        None
    };
    Ok(WorkspaceSpec { project_id, branch, base_branch, checkpoint, setup, target_git })
}

pub(super) fn schema_version(db: &Connection) -> Result<u32> {
    Ok(db.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

pub(in super::super) fn save_workspace(db: &Transaction<'_>, stream_key: &str, plan: &crate::workspace::Plan) -> Result<()> {
    if schema_version(db)? < 19 {
        save_workspace_legacy(db, stream_key, plan)
    } else {
        save_workspace_v19(db, stream_key, plan)
    }
}

pub(in super::super) fn load_workspace(db: &Connection, stream_key: &str) -> Result<Option<crate::workspace::Plan>> {
    if schema_version(db)? < 19 {
        load_workspace_legacy(db, stream_key)
    } else {
        load_workspace_v19(db, stream_key)
    }
}

pub(super) fn save_workspace_v19(db: &Transaction<'_>, stream_key: &str, plan: &crate::workspace::Plan) -> Result<()> {
    let previous=load_workspace_v19(db,stream_key)?;
    ensure!(previous.as_ref().is_none_or(|old|old.spec==plan.spec),
        "Pinned workspace inputs changed; restore the original plan before retrying");
    let spec_id=super::super::command_inputs::save_workspace_spec(db,Some(stream_key),&plan.spec)?;
    db.execute(
        "INSERT INTO workspaces(stream_id,repository,common_dir,path,commit_oid,ready,spec_id)
         VALUES(?1,?2,?3,?4,?5,?6,?7)
         ON CONFLICT(stream_id) DO UPDATE SET
            repository=excluded.repository,common_dir=excluded.common_dir,path=excluded.path,
            commit_oid=excluded.commit_oid,ready=excluded.ready,spec_id=excluded.spec_id",
        params![
            stream_key,
            plan.repository.to_str().ok_or_else(|| anyhow::anyhow!("Non-UTF8 repository path"))?,
            plan.common_dir.to_str().ok_or_else(|| anyhow::anyhow!("Non-UTF8 common_dir path"))?,
            plan.path.to_str().ok_or_else(|| anyhow::anyhow!("Non-UTF8 workspace path"))?,
            plan.commit,
            i64::from(plan.ready),
            spec_id,
        ],
    )?;
    Ok(())
}

pub(in super::super) fn load_workspace_v19(db: &Connection, stream_key: &str) -> Result<Option<crate::workspace::Plan>> {
    let mut stmt = db.prepare(
        "SELECT repository,common_dir,path,commit_oid,ready,spec_id FROM workspaces WHERE stream_id=?1"
    )?;
    let mut rows = stmt.query([stream_key])?;
    let Some(r) = rows.next()? else { return Ok(None); };
    let spec_id: String = r.get(5)?;
    let spec=super::super::command_inputs::load_workspace_spec(db,&spec_id)?.with_context(||
        format!("Workspace {stream_key}: specification version {spec_id} is missing; restore the journal"))?;
    Ok(Some(crate::workspace::Plan {
        repository: PathBuf::from(r.get::<_, String>(0)?),
        common_dir: PathBuf::from(r.get::<_, String>(1)?),
        path: PathBuf::from(r.get::<_, String>(2)?),
        commit: r.get(3)?,
        ready: r.get::<_, i64>(4)? != 0,
        spec,
    }))
}

pub(in super::super) fn save_workspace_legacy(db: &Transaction<'_>, stream_key: &str, plan: &crate::workspace::Plan) -> Result<()> {
    let previous=load_workspace_legacy(db,stream_key)?;
    ensure!(previous.as_ref().is_none_or(|old|old.spec==plan.spec),
        "Pinned workspace inputs changed; restore the original plan before retrying");
    let s = encode_spec(&plan.spec)?;
    db.execute(
        "INSERT INTO workspaces(
            stream_id,repository,common_dir,path,commit_oid,ready,
            project_id,branch,base_branch,checkpoint_command,checkpoint_commit,checkpoint_sha256,checkpoint_bytes,
            setup_runner,setup_source,setup_path,setup_registration,setup_harness_enabled,
            git_present,git_resume,git_commit,git_commit_message,git_tag_kind,git_tag_name,git_push,git_remote
         ) VALUES (
            ?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26
         ) ON CONFLICT(stream_id) DO UPDATE SET
            repository=excluded.repository,common_dir=excluded.common_dir,path=excluded.path,
            commit_oid=excluded.commit_oid,ready=excluded.ready,project_id=excluded.project_id,
            branch=excluded.branch,base_branch=excluded.base_branch,
            checkpoint_command=excluded.checkpoint_command,checkpoint_commit=excluded.checkpoint_commit,
            checkpoint_sha256=excluded.checkpoint_sha256,checkpoint_bytes=excluded.checkpoint_bytes,
            setup_runner=excluded.setup_runner,setup_source=excluded.setup_source,
            setup_path=excluded.setup_path,setup_registration=excluded.setup_registration,
            setup_harness_enabled=excluded.setup_harness_enabled,git_present=excluded.git_present,
            git_resume=excluded.git_resume,git_commit=excluded.git_commit,
            git_commit_message=excluded.git_commit_message,git_tag_kind=excluded.git_tag_kind,
            git_tag_name=excluded.git_tag_name,git_push=excluded.git_push,git_remote=excluded.git_remote",
        params![
            stream_key,
            plan.repository.to_str().ok_or_else(|| anyhow::anyhow!("Non-UTF8 repository path"))?,
            plan.common_dir.to_str().ok_or_else(|| anyhow::anyhow!("Non-UTF8 common_dir path"))?,
            plan.path.to_str().ok_or_else(|| anyhow::anyhow!("Non-UTF8 workspace path"))?,
            plan.commit,
            i64::from(plan.ready),
            s.project_id, s.branch, s.base_branch, s.checkpoint_command, s.checkpoint_commit,
            s.checkpoint_sha256, s.checkpoint_bytes, s.setup_runner, s.setup_source, s.setup_path,
            s.setup_registration, s.setup_harness_enabled, s.git_present, s.git_resume, s.git_commit,
            s.git_commit_message, s.git_tag_kind, s.git_tag_name, s.git_push, s.git_remote,
        ],
    )?;
    if previous.is_none() {
        super::super::harnesses::save(db,super::super::harnesses::Owner::Workspace,stream_key,&plan.spec)?;
    }
    Ok(())
}

pub(in super::super) fn load_workspace_legacy(db: &Connection, stream_key: &str) -> Result<Option<crate::workspace::Plan>> {
    let mut stmt = db.prepare(
        "SELECT repository,common_dir,path,commit_oid,ready,
            project_id,branch,base_branch,checkpoint_command,checkpoint_commit,checkpoint_sha256,checkpoint_bytes,
            setup_runner,setup_source,setup_path,setup_registration,setup_harness_enabled,
            git_present,git_resume,git_commit,git_commit_message,git_tag_kind,git_tag_name,git_push,git_remote
         FROM workspaces WHERE stream_id=?1"
    )?;
    let mut rows = stmt.query([stream_key])?;
    let Some(r) = rows.next()? else { return Ok(None); };
    let mut spec=decode_spec(r,5)?;
    super::super::harnesses::hydrate(db,super::super::harnesses::Owner::Workspace,stream_key,&mut spec)?;
    Ok(Some(crate::workspace::Plan {
        repository: PathBuf::from(r.get::<_, String>(0)?),
        common_dir: PathBuf::from(r.get::<_, String>(1)?),
        path: PathBuf::from(r.get::<_, String>(2)?),
        commit: r.get(3)?,
        ready: r.get::<_, i64>(4)? != 0,
        spec,
    }))
}
