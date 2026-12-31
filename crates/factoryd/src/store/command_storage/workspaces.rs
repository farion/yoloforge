use super::*;

const COLUMNS: &str = "command_id,project_id,branch,base_branch,checkpoint_command,checkpoint_commit,checkpoint_sha256,
    checkpoint_bytes,setup_runner,setup_source,setup_path,setup_registration,setup_harness_enabled,
    git_present,git_resume,git_commit,git_commit_message,git_tag_kind,git_tag_name,git_push,git_remote";

fn harness_mode(value: &Option<serde_json::Value>) -> Result<bool> {
    Ok(super::super::harness_storage::parse(value.as_ref())?.is_some())
}

pub(super) fn write(
    tx: &Transaction<'_>,
    id: CommandId,
    value: Option<&WorkspaceSpec>,
) -> Result<()> {
    let Some(value) = value else {
        tx.execute(
            "DELETE FROM command_workspaces WHERE command_id=$1",
            [id.to_string()],
        )?;
        return Ok(());
    };
    let harness = value
        .setup
        .as_ref()
        .map(|setup| harness_mode(&setup.harness))
        .transpose()?;
    tx.execute(
        "DELETE FROM command_workspaces WHERE command_id=$1",
        [id.to_string()],
    )?;
    let (tag_kind, tag_name) = match value.target_git.as_ref().and_then(|git| git.tag.as_ref()) {
        None => (None, None),
        Some(TargetTag::Named { name }) => (Some("named"), Some(name.clone())),
        Some(TargetTag::Patch) => (Some("patch"), None),
        Some(TargetTag::Minor) => (Some("minor"), None),
        Some(TargetTag::Major) => (Some("major"), None),
    };
    let checkpoint = value.checkpoint.as_ref();
    let setup = value.setup.as_ref();
    let git = value.target_git.as_ref();
    let values = params![
        id.to_string(),
        value.project_id.to_string(),
        value.branch,
        value.base_branch,
        checkpoint.map(|c| c.command_id.to_string()),
        checkpoint.map(|c| c.commit.clone()),
        checkpoint.map(|c| c.bundle_sha256.clone()),
        checkpoint.map(|c| c.bundle_bytes),
        setup.map(|s| s.runner_id.to_string()),
        setup.map(|s| s.repository_source.clone()),
        setup.map(|s| s.repository_path.clone()),
        setup.map(|s| s.service_registration.clone()),
        harness,
        git.is_some(),
        git.map(|g| g.resume),
        git.map(|g| g.commit),
        git.and_then(|g| g.commit_message.clone()),
        tag_kind,
        tag_name,
        git.map(|g| g.push),
        git.and_then(|g| g.remote.clone())
    ];
    let placeholders = (1..=21)
        .map(|i| format!("${i}"))
        .collect::<Vec<_>>()
        .join(",");
    tx.execute(
        &format!("INSERT INTO command_workspaces({COLUMNS}) VALUES({placeholders})"),
        values,
    )?;
    let harness = super::super::harness_storage::parse(setup.and_then(|s| s.harness.as_ref()))?;
    super::super::harness_storage::save(
        tx,
        super::super::harness_storage::Owner::Command,
        &id.to_string(),
        harness.as_ref(),
    )?;
    Ok(())
}

fn workspace(row: &pg::Row) -> pg::Result<WorkspaceSpec> {
    let setup = if let Some(runner) = row.get::<_, Option<String>>("setup_runner")? {
        Some(ProjectSetup {
            runner_id: runner.parse().map_err(|_| pg::Error::Conversion)?,
            repository_source: row.get("setup_source")?,
            repository_path: row.get("setup_path")?,
            service_registration: row.get("setup_registration")?,
            harness: row
                .get::<_, bool>("setup_harness_enabled")?
                .then(|| serde_json::Value::Object(Default::default())),
        })
    } else {
        None
    };
    let checkpoint = if let Some(command) = row.get::<_, Option<String>>("checkpoint_command")? {
        Some(CheckpointImport {
            command_id: command.parse().map_err(|_| pg::Error::Conversion)?,
            commit: row.get("checkpoint_commit")?,
            bundle_sha256: row.get("checkpoint_sha256")?,
            bundle_bytes: integer(row, "checkpoint_bytes")?,
        })
    } else {
        None
    };
    let target_git = if row.get::<_, bool>("git_present")? {
        let tag = match row.get::<_, Option<String>>("git_tag_kind")?.as_deref() {
            None => None,
            Some("named") => Some(TargetTag::Named {
                name: row.get("git_tag_name")?,
            }),
            Some("patch") => Some(TargetTag::Patch),
            Some("minor") => Some(TargetTag::Minor),
            Some("major") => Some(TargetTag::Major),
            _ => return Err(pg::Error::Conversion),
        };
        Some(TargetGitPlan {
            resume: row.get("git_resume")?,
            commit: row.get("git_commit")?,
            commit_message: row.get("git_commit_message")?,
            tag,
            push: row.get("git_push")?,
            remote: row.get("git_remote")?,
        })
    } else {
        None
    };
    Ok(WorkspaceSpec {
        project_id: row
            .get::<_, String>("project_id")?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        branch: row.get("branch")?,
        base_branch: row.get("base_branch")?,
        setup,
        checkpoint,
        target_git,
    })
}

pub(super) fn read(
    db: &Connection,
    commands: &mut BTreeMap<CommandId, RunnerCommand>,
    ids: Vec<pg::Value>,
) -> Result<()> {
    let columns = COLUMNS.replace(
        "checkpoint_bytes",
        "checkpoint_bytes::text AS checkpoint_bytes",
    );
    read_columns(db, commands, ids, &columns)?;
    let selected_ids = commands
        .values()
        .filter(|c| {
            c.workspace_spec
                .as_ref()
                .and_then(|w| w.setup.as_ref())
                .is_some_and(|s| s.harness.is_some())
        })
        .map(|c| c.id.to_string())
        .collect();
    let mut harnesses = super::super::harness_storage::load(
        db,
        super::super::harness_storage::Owner::Command,
        selected_ids,
    )?;
    for command in commands.values_mut() {
        if let Some(setup) = command
            .workspace_spec
            .as_mut()
            .and_then(|w| w.setup.as_mut())
        {
            if setup.harness.is_some() {
                setup.harness = Some(
                    harnesses
                        .remove(&command.id.to_string())
                        .ok_or(StoreError::Internal)?,
                );
            }
        }
    }
    Ok(())
}

pub(super) fn read_metadata(
    db: &Connection,
    commands: &mut BTreeMap<CommandId, RunnerCommand>,
    ids: Vec<pg::Value>,
) -> Result<()> {
    let columns = COLUMNS
        .replace(
            "checkpoint_bytes",
            "checkpoint_bytes::text AS checkpoint_bytes",
        )
        .replace("git_commit_message", "NULL::text AS git_commit_message")
        .replace("setup_harness_enabled", "false AS setup_harness_enabled");
    read_columns(db, commands, ids, &columns)
}

fn read_columns(
    db: &Connection,
    commands: &mut BTreeMap<CommandId, RunnerCommand>,
    ids: Vec<pg::Value>,
    columns: &str,
) -> Result<()> {
    let mut statement = db.prepare(&format!(
        "SELECT {columns} FROM command_workspaces WHERE command_id=ANY($1::text[])"
    ))?;
    for row in statement.query_map(ids, |row| {
        Ok((row.get::<_, String>("command_id")?, workspace(row)?))
    })? {
        let (id, workspace) = row?;
        selected(commands, &id)?.workspace_spec = Some(workspace);
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/unit/store/command_storage/workspaces/tests.rs"]
mod tests;
