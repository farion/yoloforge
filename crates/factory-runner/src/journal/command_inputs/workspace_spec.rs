/// Canonical content address for a WorkspaceSpec. The typed value is
/// serialized only in memory to derive the stable SHA-256 version ID; no
/// serialized document is stored. Identical plans therefore share one row
/// across commands, workspaces and Git executions.
pub(super) fn workspace_spec_version_id(spec: &WorkspaceSpec) -> Result<String> {
    let bytes = serde_json::to_vec(spec)
        .context("Workspace specification cannot be canonically encoded")?;
    Ok(format!("workspace-spec/{:x}", Sha256::digest(&bytes)))
}

/// Insert one immutable WorkspaceSpec version and return its canonical ID.
/// `diagnostic_key` (for example a command ID or legacy row key) never takes
/// part in identity; it is reserved for call-site diagnostics only.
pub(super) fn save_workspace_spec(
    tx: &Transaction<'_>,
    _diagnostic_key: Option<&str>,
    spec: &WorkspaceSpec,
) -> Result<String> {
    let spec_id = workspace_spec_version_id(spec)?;
    let harness =
        NativeHarness::parse(spec.setup.as_ref().and_then(|setup| setup.harness.as_ref()))
            .map_err(anyhow::Error::msg)?;
    let harness_present = spec
        .setup
        .as_ref()
        .is_some_and(|setup| setup.harness.is_some());
    if let Some(previous) = load_workspace_spec(tx, &spec_id)? {
        ensure!(
            previous == *spec,
            "Workspace specification version {spec_id} is immutable; restore the original specification before retrying"
        );
        return Ok(spec_id);
    }
    let checkpoint = spec.checkpoint.as_ref();
    let setup = spec.setup.as_ref();
    let git = spec.target_git.as_ref();
    let (tag_kind, tag_name) = match git.and_then(|git| git.tag.as_ref()) {
        None => (None, None),
        Some(TargetTag::Named { name }) => (Some("named"), Some(name.as_str())),
        Some(TargetTag::Patch) => (Some("patch"), None),
        Some(TargetTag::Minor) => (Some("minor"), None),
        Some(TargetTag::Major) => (Some("major"), None),
    };
    tx.execute(
        "INSERT INTO workspace_specs(
            spec_id,project_id,branch,base_branch,
            checkpoint_command,checkpoint_commit,checkpoint_sha256,checkpoint_bytes,
            setup_runner,setup_source,setup_path,setup_registration,
            harness_present,harness_instructions_present,harness_mcp_present,harness_servers_present,
            git_present,git_resume,git_commit,git_commit_message,git_tag_kind,git_tag_name,git_push,git_remote
         ) VALUES (
            :id,:project,:branch,:base,
            :checkpoint,:checkpoint_commit,:checkpoint_sha,:checkpoint_bytes,
            :setup_runner,:setup_source,:setup_path,:setup_registration,
            :harness_present,:harness_instructions,:harness_mcp,:harness_servers,
            :git_present,:git_resume,:git_commit,:git_message,:git_tag_kind,:git_tag_name,:git_push,:git_remote
         )",
        named_params! {
            ":id": spec_id,
            ":project": spec.project_id.to_string(),
            ":branch": spec.branch.as_str(),
            ":base": spec.base_branch.as_str(),
            ":checkpoint": checkpoint.map(|value| value.command_id.to_string()),
            ":checkpoint_commit": checkpoint.map(|value| value.commit.as_str()),
            ":checkpoint_sha": checkpoint.map(|value| value.bundle_sha256.as_str()),
            ":checkpoint_bytes": checkpoint.map(|value| value.bundle_bytes.to_string()),
            ":setup_runner": setup.map(|value| value.runner_id.to_string()),
            ":setup_source": setup.map(|value| value.repository_source.as_str()),
            ":setup_path": setup.map(|value| value.repository_path.as_str()),
            ":setup_registration": setup.map(|value| value.service_registration.as_str()),
            ":harness_present": i64::from(harness_present),
            ":harness_instructions": i64::from(harness.as_ref().is_some_and(|value| value.instructions.is_some())),
            ":harness_mcp": i64::from(harness.as_ref().is_some_and(|value| value.mcp)),
            ":harness_servers": i64::from(harness.as_ref().is_some_and(|value| value.servers)),
            ":git_present": i64::from(git.is_some()),
            ":git_resume": git.map(|value| i64::from(value.resume)),
            ":git_commit": git.map(|value| i64::from(value.commit)),
            ":git_message": git.and_then(|value| value.commit_message.as_deref()),
            ":git_tag_kind": tag_kind,
            ":git_tag_name": tag_name,
            ":git_push": git.map(|value| i64::from(value.push)),
            ":git_remote": git.and_then(|value| value.remote.as_deref()),
        },
    )?;
    if let Some(paths) = harness.and_then(|value| value.instructions) {
        for (position, path) in paths.iter().enumerate() {
            tx.execute(
                "INSERT INTO workspace_spec_harness_instructions(spec_id,position,path) VALUES(?1,?2,?3)",
                params![spec_id, position as i64, path],
            )?;
        }
    }
    Ok(spec_id)
}

pub(super) fn load_workspace_spec(db: &Connection, spec_id: &str) -> Result<Option<WorkspaceSpec>> {
    let selected = db
        .query_row(
            "SELECT project_id,branch,base_branch,checkpoint_command,checkpoint_commit,
                checkpoint_sha256,checkpoint_bytes,setup_runner,setup_source,setup_path,
                setup_registration,harness_present,harness_instructions_present,
                harness_mcp_present,harness_servers_present,git_present,git_resume,git_commit,
                git_commit_message,git_tag_kind,git_tag_name,git_push,git_remote
             FROM workspace_specs WHERE spec_id=?1",
            [spec_id],
            |row| {
                let checkpoint = match row.get::<_, Option<String>>("checkpoint_command")? {
                    Some(command) => Some(CheckpointImport {
                        command_id: command.parse().map_err(invalid)?,
                        commit: row.get("checkpoint_commit")?,
                        bundle_sha256: row.get("checkpoint_sha256")?,
                        bundle_bytes: parsed(row, "checkpoint_bytes")?,
                    }),
                    None => None,
                };
                let setup = match row.get::<_, Option<String>>("setup_runner")? {
                    Some(runner) => Some(ProjectSetup {
                        runner_id: runner.parse().map_err(invalid)?,
                        repository_source: row.get("setup_source")?,
                        repository_path: row.get("setup_path")?,
                        service_registration: row.get("setup_registration")?,
                        harness: None,
                    }),
                    None => None,
                };
                let git = if row.get::<_, i64>("git_present")? != 0 {
                    let tag = match row.get::<_, Option<String>>("git_tag_kind")?.as_deref() {
                        None => None,
                        Some("named") => Some(TargetTag::Named {
                            name: row.get("git_tag_name")?,
                        }),
                        Some("patch") => Some(TargetTag::Patch),
                        Some("minor") => Some(TargetTag::Minor),
                        Some("major") => Some(TargetTag::Major),
                        Some(_) => return Err(rusqlite::Error::InvalidQuery),
                    };
                    Some(TargetGitPlan {
                        resume: row.get::<_, i64>("git_resume")? != 0,
                        commit: row.get::<_, i64>("git_commit")? != 0,
                        commit_message: row.get("git_commit_message")?,
                        tag,
                        push: row.get::<_, i64>("git_push")? != 0,
                        remote: row.get("git_remote")?,
                    })
                } else {
                    None
                };
                Ok((
                    WorkspaceSpec {
                        target_git: git,
                        setup,
                        checkpoint,
                        project_id: parsed(row, "project_id")?,
                        branch: row.get("branch")?,
                        base_branch: row.get("base_branch")?,
                    },
                    row.get::<_, i64>("harness_present")? != 0,
                    row.get::<_, i64>("harness_instructions_present")? != 0,
                    row.get::<_, i64>("harness_mcp_present")? != 0,
                    row.get::<_, i64>("harness_servers_present")? != 0,
                ))
            },
        )
        .optional()?;
    let Some((mut spec, harness_present, instructions_present, mcp, servers)) = selected else {
        return Ok(None);
    };
    let mut statement = db.prepare(
        "SELECT position,path FROM workspace_spec_harness_instructions WHERE spec_id=?1 ORDER BY position",
    )?;
    let mut rows = statement.query([spec_id])?;
    let mut paths = Vec::new();
    while let Some(row) = rows.next()? {
        let position: i64 = row.get(0)?;
        ensure!(
            position == paths.len() as i64,
            "Workspace specification {spec_id}: harness instruction order is inconsistent"
        );
        paths.push(row.get::<_, String>(1)?);
    }
    if harness_present {
        let instructions = if instructions_present {
            Some(paths)
        } else {
            ensure!(
                paths.is_empty(),
                "Workspace specification {spec_id}: harness instructions exist without their presence marker"
            );
            None
        };
        spec.setup
            .as_mut()
            .context("Workspace specification harness has no setup")?
            .harness = Some(
            NativeHarness {
                instructions,
                mcp,
                servers,
            }
            .to_wire(),
        );
    } else {
        ensure!(
            paths.is_empty(),
            "Workspace specification {spec_id}: harness instructions exist without a harness"
        );
    }
    Ok(Some(spec))
}
