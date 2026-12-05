//! Received RunnerCommand input package. `commands` keeps the external
//! identity; this module owns every other received field exactly once and
//! never stores a JSON document or a generic value tree.
//!
//! Workspace specifications are immutable version rows. A command binds to a
//! version, but the version survives an input purge that clears the binding,
//! so Workspace and Git execution rows can reference the same authority.
use super::Record;
use anyhow::{anyhow, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use factory_core::*;
use rusqlite::{named_params, params, Connection, OptionalExtension, Row, Transaction};
use sha2::{Digest, Sha256};

pub(super) const DDL: &str = include_str!("command_inputs.sql");
const RECEIVED: &str = "received";

fn invalid<E>(error: E) -> rusqlite::Error
where
    E: std::error::Error + Send + Sync + 'static,
{
    rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
}

fn parsed<T>(row: &Row<'_>, column: &str) -> rusqlite::Result<T>
where
    T: std::str::FromStr,
    T::Err: std::error::Error + Send + Sync + 'static,
{
    row.get::<_, String>(column)?.parse().map_err(invalid)
}

fn optional_parsed<T>(row: &Row<'_>, column: &str) -> rusqlite::Result<Option<T>>
where
    T: std::str::FromStr,
    T::Err: std::error::Error + Send + Sync + 'static,
{
    row.get::<_, Option<String>>(column)?
        .map(|value| value.parse().map_err(invalid))
        .transpose()
}

fn tokenizer_name(value: ContextTokenizer) -> &'static str {
    match value {
        ContextTokenizer::Cl100kBase => "cl100k_base",
        ContextTokenizer::O200kBase => "o200k_base",
        ContextTokenizer::P50kBase => "p50k_base",
    }
}

fn read_tokenizer(value: &str) -> rusqlite::Result<ContextTokenizer> {
    match value {
        "cl100k_base" => Ok(ContextTokenizer::Cl100kBase),
        "o200k_base" => Ok(ContextTokenizer::O200kBase),
        "p50k_base" => Ok(ContextTokenizer::P50kBase),
        _ => Err(rusqlite::Error::InvalidQuery),
    }
}

fn parse_kind(value: &str) -> Result<CommandKind> {
    Ok(match value {
        "check_open_code" => CommandKind::CheckOpenCode,
        "prepare_workspace" => CommandKind::PrepareWorkspace,
        "run_agent" => CommandKind::RunAgent,
        "checkpoint" => CommandKind::Checkpoint,
        "review_checkpoint" => CommandKind::ReviewCheckpoint,
        "integrate_review" => CommandKind::IntegrateReview,
        "target_git" => CommandKind::TargetGit,
        _ => return Err(anyhow!("Unknown persisted command kind {value}; restore the journal")),
    })
}

fn parse_state(value: &str) -> Result<CommandState> {
    Ok(match value {
        "pending" => CommandState::Pending,
        "accepted" => CommandState::Accepted,
        "succeeded" => CommandState::Succeeded,
        "failed" => CommandState::Failed,
        _ => return Err(anyhow!("Unknown persisted command state {value}; restore the journal")),
    })
}

// ============================================================================
// Immutable WorkspaceSpec versions
// ============================================================================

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
    let harness = NativeHarness::parse(spec.setup.as_ref().and_then(|setup| setup.harness.as_ref()))
        .map_err(anyhow::Error::msg)?;
    let harness_present = spec.setup.as_ref().is_some_and(|setup| setup.harness.is_some());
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
                        Some("named") => Some(TargetTag::Named { name: row.get("git_tag_name")? }),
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
            .harness = Some(NativeHarness { instructions, mcp, servers }.to_wire());
    } else {
        ensure!(
            paths.is_empty(),
            "Workspace specification {spec_id}: harness instructions exist without a harness"
        );
    }
    Ok(Some(spec))
}

// ============================================================================
// RunnerCommand input save/load
// ============================================================================

pub(super) fn save(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    let command = &record.command;
    let id = command.id.to_string();
    let workspace_id = match command.workspace_spec.as_ref() {
        Some(spec) => Some(save_workspace_spec(tx, Some(&id), spec)?),
        None => None,
    };

    let previous = load_inputs(tx, command.id)?;
    let first = previous.is_none();
    let mut clear_workspace = false;
    let mut clear_attachments = false;
    if let Some(mut old) = previous {
        let mut candidate = command.clone();
        let old_attachments = old
            .agent_spec
            .as_ref()
            .is_some_and(|spec| !spec.files.is_empty() || !spec.images.is_empty());
        let new_attachments = candidate
            .agent_spec
            .as_ref()
            .is_some_and(|spec| !spec.files.is_empty() || !spec.images.is_empty());
        clear_workspace = record.inputs_purged
            && candidate.workspace_spec.is_none()
            && old.workspace_spec.is_some();
        if clear_workspace {
            old.workspace_spec = None;
        }
        if record.inputs_purged && !new_attachments && old_attachments {
            if let Some(spec) = old.agent_spec.as_mut() {
                spec.files.clear();
                spec.images.clear();
            }
            clear_attachments = true;
        }
        // Progress is the one received observation that may advance; it has no
        // immutable history and is replaced as a whole.
        old.agent_progress = candidate.agent_progress.clone();
        old.result = None;
        candidate.result = None;
        ensure!(
            old == candidate,
            "Command {id}: received inputs are immutable; restore the original payload before retrying"
        );
    }

    let agent = command.agent_spec.as_ref();
    let profile = agent.map(|value| &value.profile);
    let context = profile.and_then(|value| value.context_planning.as_ref());
    let continuation = agent.and_then(|value| value.continuation.as_ref());
    let progress = command.agent_progress.as_ref();

    tx.execute(
        "INSERT INTO command_inputs(
            command_id,intent_key,created_unix_ms,workspace_spec_id,
            agent_present,agent_prompt,agent_user_prompt,agent_role,agent_read_only,
            agent_factory_handoff,agent_discussion,agent_manual_turn,agent_defer_publication,
            agent_repo_skills_selected,agent_review_of,agent_review_source,
            agent_continuation_root,agent_continuation_previous,
            agent_toolchain,agent_start_command,agent_test_command,agent_provider_id,agent_model_id,
            agent_context_tokenizer,agent_context_knowledge_tokens,
            progress_session_id,progress_message_id,progress_phase,progress_summary
         ) VALUES (
            :command,:intent,:created,:workspace,
            :agent_present,:prompt,:user_prompt,:role,:read_only,
            :factory_handoff,:discussion,:manual_turn,:defer_publication,
            :repo_skills_selected,:review_of,:review_source,
            :continuation_root,:continuation_previous,
            :toolchain,:start_command,:test_command,:provider_id,:model_id,
            :context_tokenizer,:context_knowledge_tokens,
            :progress_session,:progress_message,:progress_phase,:progress_summary
         ) ON CONFLICT(command_id) DO UPDATE SET
            progress_session_id=excluded.progress_session_id,
            progress_message_id=excluded.progress_message_id,
            progress_phase=excluded.progress_phase,
            progress_summary=excluded.progress_summary",
        named_params! {
            ":command": id,
            ":intent": command.intent_key.as_deref(),
            ":created": command.created_unix_ms.to_string(),
            ":workspace": workspace_id,
            ":agent_present": i64::from(agent.is_some()),
            ":prompt": agent.map(|value| value.prompt.as_str()),
            ":user_prompt": agent.and_then(|value| value.user_prompt.as_deref()),
            ":role": agent.map(|value| value.role.as_str()),
            ":read_only": agent.map(|value| i64::from(value.read_only)),
            ":factory_handoff": agent.map(|value| i64::from(value.factory_handoff)),
            ":discussion": agent.map(|value| i64::from(value.discussion)),
            ":manual_turn": agent.map(|value| i64::from(value.manual_turn)),
            ":defer_publication": agent.map(|value| i64::from(value.defer_publication)),
            ":repo_skills_selected": agent.map(|value| i64::from(value.repo_skills.is_some())),
            ":review_of": agent.and_then(|value| value.review_of.map(|id| id.to_string())),
            ":review_source": agent.and_then(|value| value.review_source.map(|id| id.to_string())),
            ":continuation_root": continuation.map(|value| value.root_command_id.to_string()),
            ":continuation_previous": continuation.map(|value| value.previous_command_id.to_string()),
            ":toolchain": profile.map(|value| value.toolchain.as_str()),
            ":start_command": profile.map(|value| value.start_command.as_str()),
            ":test_command": profile.map(|value| value.test_command.as_str()),
            ":provider_id": profile.map(|value| value.provider_id.as_str()),
            ":model_id": profile.map(|value| value.model_id.as_str()),
            ":context_tokenizer": context.map(|value| tokenizer_name(value.tokenizer)),
            ":context_knowledge_tokens": context.map(|value| value.knowledge_tokens.to_string()),
            ":progress_session": progress.map(|value| value.session_id.as_str()),
            ":progress_message": progress.map(|value| value.message_id.as_str()),
            ":progress_phase": progress.map(|value| super::outcomes::phase(value.phase)),
            ":progress_summary": progress.map(|value| value.summary.as_str()),
        },
    )?;

    if clear_workspace {
        tx.execute("UPDATE command_inputs SET workspace_spec_id=NULL WHERE command_id=?1", [&id])?;
    }
    if clear_attachments {
        tx.execute("DELETE FROM command_agent_attachments WHERE command_id=?1", [&id])?;
    }
    if first {
        if let Some(spec) = agent {
            save_agent_children(tx, &id, spec)?;
        }
    }
    super::outcomes::save(tx, command.id, RECEIVED, &command.result)?;
    Ok(())
}

fn save_agent_children(tx: &Transaction<'_>, id: &str, spec: &AgentSpec) -> Result<()> {
    if let Some(skills) = &spec.repo_skills {
        for (position, skill) in skills.iter().enumerate() {
            tx.execute(
                "INSERT INTO command_agent_repo_skills(command_id,position,skill_id) VALUES(?1,?2,?3)",
                params![id, position as i64, skill],
            )?;
        }
    }
    for (position, skill) in spec.factory_skills.iter().enumerate() {
        tx.execute(
            "INSERT INTO command_agent_factory_skills(command_id,position,skill_id,version)
             VALUES(?1,?2,?3,?4)",
            params![id, position as i64, skill.id, skill.version],
        )?;
    }
    for (mcp_position, mcp) in spec.local_mcps.iter().enumerate() {
        tx.execute(
            "INSERT INTO command_agent_local_mcps(command_id,position,mcp_id,name,all_runners)
             VALUES(?1,?2,?3,?4,?5)",
            params![id, mcp_position as i64, mcp.id, mcp.name, mcp.all_runners],
        )?;
        for (position, argument) in mcp.command.iter().enumerate() {
            tx.execute(
                "INSERT INTO command_agent_local_mcp_arguments(command_id,mcp_position,position,argument)
                 VALUES(?1,?2,?3,?4)",
                params![id, mcp_position as i64, position as i64, argument],
            )?;
        }
        for (excluded, runners) in [(0i64, &mcp.runners), (1i64, &mcp.excluded_runners)] {
            for (position, runner) in runners.iter().enumerate() {
                tx.execute(
                    "INSERT INTO command_agent_local_mcp_runners(command_id,mcp_position,excluded,position,runner_id)
                     VALUES(?1,?2,?3,?4,?5)",
                    params![id, mcp_position as i64, excluded, position as i64, runner.to_string()],
                )?;
            }
        }
    }
    for (position, mcp) in spec.remote_mcps.iter().enumerate() {
        tx.execute(
            "INSERT INTO command_agent_remote_mcps(command_id,position,mcp_id,name,revision)
             VALUES(?1,?2,?3,?4,?5)",
            params![id, position as i64, mcp.id, mcp.name, mcp.revision.0.to_string()],
        )?;
    }
    for (position, image) in spec.images.iter().enumerate() {
        save_attachment(tx, id, "image", position, &image.name, &image.mime, &image.data)?;
    }
    for (position, file) in spec.files.iter().enumerate() {
        save_attachment(tx, id, "file", position, &file.name, &file.mime, &file.data)?;
    }
    Ok(())
}

fn save_attachment(
    tx: &Transaction<'_>,
    id: &str,
    kind: &str,
    position: usize,
    name: &str,
    mime: &str,
    data: &str,
) -> Result<()> {
    let bytes = STANDARD
        .decode(data)
        .context("Command attachment is not valid base64; restore the original input")?;
    ensure!(
        STANDARD.encode(&bytes) == data,
        "Command attachment has a non-canonical base64 encoding; restore the original input"
    );
    let encoded_sha256 = format!("{:x}", Sha256::digest(data.as_bytes()));
    tx.execute(
        "INSERT INTO command_agent_attachments(command_id,kind,position,name,mime,data,encoded_sha256)
         VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![id, kind, position as i64, name, mime, bytes, encoded_sha256],
    )?;
    Ok(())
}

fn load_inputs(db: &Connection, command: CommandId) -> Result<Option<RunnerCommand>> {
    let id = command.to_string();
    let header = db
        .query_row(
            "SELECT intent_key,created_unix_ms,progress_session_id,progress_message_id,
                progress_phase,progress_summary,workspace_spec_id
             FROM command_inputs WHERE command_id=?1",
            [&id],
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<String>>(6)?,
                ))
            },
        )
        .optional()?;
    let Some((intent_key, created, session, message, phase, summary, workspace_id)) = header else {
        return Ok(None);
    };
    let (stream_id, runner_id, ownership_epoch, kind, state) = db
        .query_row(
            "SELECT stream_id,runner_id,ownership_epoch,kind,state FROM commands WHERE id=?1",
            [&id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .with_context(|| format!("Command {id}: identity header is missing"))?;
    let agent_progress = match (session, message, phase, summary) {
        (None, None, None, None) => None,
        (Some(session_id), Some(message_id), Some(phase), Some(summary)) => Some(AgentProgress {
            session_id,
            message_id,
            phase: super::outcomes::parse_phase(&phase)?,
            summary,
        }),
        _ => return Err(anyhow!("Command {id}: agent progress is incomplete; restore the journal")),
    };
    let workspace_spec = match workspace_id {
        Some(spec_id) => Some(
            load_workspace_spec(db, &spec_id)?
                .with_context(|| format!("Command {id}: workspace specification version {spec_id} is missing"))?,
        ),
        None => None,
    };
    Ok(Some(RunnerCommand {
        id: command,
        intent_key,
        stream_id: stream_id.parse()?,
        runner_id: runner_id.parse()?,
        // The commands column keeps the historical signed cast; loading it
        // back as u64 preserves the full original domain bit-for-bit.
        ownership_epoch: ownership_epoch as u64,
        kind: parse_kind(&kind)?,
        state: parse_state(&state)?,
        result: None,
        workspace_spec,
        agent_spec: load_agent_spec(db, command)?,
        agent_progress,
        created_unix_ms: created.parse()?,
    }))
}

pub(super) fn load(db: &Connection, id: CommandId) -> Result<RunnerCommand> {
    let mut command = load_inputs(db, id)?.with_context(|| {
        format!("Command {id}: received inputs are missing; restore the original journal and migrate")
    })?;
    command.result = super::outcomes::load(db, id, RECEIVED)?;
    Ok(command)
}

fn load_agent_spec(db: &Connection, command: CommandId) -> Result<Option<AgentSpec>> {
    let id = command.to_string();
    let selected = db
        .query_row(
            "SELECT agent_prompt,agent_user_prompt,agent_role,agent_read_only,
                agent_factory_handoff,agent_discussion,agent_manual_turn,agent_defer_publication,
                agent_repo_skills_selected,agent_review_of,agent_review_source,
                agent_continuation_root,agent_continuation_previous,
                agent_toolchain,agent_start_command,agent_test_command,agent_provider_id,
                agent_model_id,agent_context_tokenizer,agent_context_knowledge_tokens
             FROM command_inputs WHERE command_id=?1 AND agent_present=1",
            [&id],
            |row| {
                let continuation = match (
                    row.get::<_, Option<String>>("agent_continuation_root")?,
                    row.get::<_, Option<String>>("agent_continuation_previous")?,
                ) {
                    (None, None) => None,
                    (Some(root), Some(previous)) => Some(SessionContinuation {
                        root_command_id: root.parse().map_err(invalid)?,
                        previous_command_id: previous.parse().map_err(invalid)?,
                    }),
                    _ => return Err(rusqlite::Error::InvalidQuery),
                };
                let context_planning = match (
                    row.get::<_, Option<String>>("agent_context_tokenizer")?,
                    row.get::<_, Option<String>>("agent_context_knowledge_tokens")?,
                ) {
                    (None, None) => None,
                    (Some(tokenizer), Some(tokens)) => Some(ContextPlanning {
                        tokenizer: read_tokenizer(&tokenizer)?,
                        knowledge_tokens: tokens.parse().map_err(invalid)?,
                    }),
                    _ => return Err(rusqlite::Error::InvalidQuery),
                };
                Ok(AgentSpec {
                    factory_handoff: row.get::<_, i64>("agent_factory_handoff")? != 0,
                    user_prompt: row.get("agent_user_prompt")?,
                    discussion: row.get::<_, i64>("agent_discussion")? != 0,
                    manual_turn: row.get::<_, i64>("agent_manual_turn")? != 0,
                    defer_publication: row.get::<_, i64>("agent_defer_publication")? != 0,
                    repo_skills: (row.get::<_, i64>("agent_repo_skills_selected")? != 0).then(Vec::new),
                    factory_skills: Vec::new(),
                    local_mcps: Vec::new(),
                    remote_mcps: Vec::new(),
                    files: Vec::new(),
                    images: Vec::new(),
                    role: row.get("agent_role")?,
                    review_of: optional_parsed(row, "agent_review_of")?,
                    review_source: optional_parsed(row, "agent_review_source")?,
                    read_only: row.get::<_, i64>("agent_read_only")? != 0,
                    continuation,
                    prompt: row.get("agent_prompt")?,
                    profile: ExecutionProfile {
                        context_planning,
                        toolchain: row.get("agent_toolchain")?,
                        start_command: row.get("agent_start_command")?,
                        test_command: row.get("agent_test_command")?,
                        provider_id: row.get("agent_provider_id")?,
                        model_id: row.get("agent_model_id")?,
                    },
                })
            },
        )
        .optional()?;
    let Some(mut spec) = selected else { return Ok(None) };

    {
        let mut statement = db.prepare(
            "SELECT position,skill_id FROM command_agent_repo_skills WHERE command_id=?1 ORDER BY position",
        )?;
        let mut rows = statement.query([&id])?;
        while let Some(row) = rows.next()? {
            let position: i64 = row.get(0)?;
            let skills = spec.repo_skills.as_mut().context(
                "Command has repository skill rows without a received selection; restore the journal",
            )?;
            ensure!(
                position == skills.len() as i64,
                "Command {id}: repository skill order is inconsistent"
            );
            skills.push(row.get(1)?);
        }
    }
    {
        let mut statement = db.prepare(
            "SELECT position,skill_id,version FROM command_agent_factory_skills WHERE command_id=?1 ORDER BY position",
        )?;
        let mut rows = statement.query([&id])?;
        while let Some(row) = rows.next()? {
            let position: i64 = row.get(0)?;
            ensure!(
                position == spec.factory_skills.len() as i64,
                "Command {id}: factory skill order is inconsistent"
            );
            spec.factory_skills.push(FactorySkillRef { id: row.get(1)?, version: row.get(2)? });
        }
    }
    {
        let mut statement = db.prepare(
            "SELECT position,mcp_id,name,all_runners FROM command_agent_local_mcps WHERE command_id=?1 ORDER BY position",
        )?;
        let mut rows = statement.query([&id])?;
        while let Some(row) = rows.next()? {
            let position: i64 = row.get(0)?;
            ensure!(
                position == spec.local_mcps.len() as i64,
                "Command {id}: local MCP order is inconsistent"
            );
            spec.local_mcps.push(LocalMcp {
                id: row.get(1)?,
                name: row.get(2)?,
                command: Vec::new(),
                runners: Vec::new(),
                all_runners: row.get::<_, i64>(3)? != 0,
                excluded_runners: Vec::new(),
            });
        }
    }
    {
        let mut statement = db.prepare(
            "SELECT mcp_position,position,argument FROM command_agent_local_mcp_arguments
             WHERE command_id=?1 ORDER BY mcp_position,position",
        )?;
        let mut rows = statement.query([&id])?;
        while let Some(row) = rows.next()? {
            let mcp_position: i64 = row.get(0)?;
            let position: i64 = row.get(1)?;
            let mcp = spec
                .local_mcps
                .get_mut(mcp_position as usize)
                .with_context(|| format!("Command {id}: local MCP argument has no MCP"))?;
            ensure!(
                position == mcp.command.len() as i64,
                "Command {id}: local MCP argument order is inconsistent"
            );
            mcp.command.push(row.get(2)?);
        }
    }
    {
        let mut statement = db.prepare(
            "SELECT mcp_position,excluded,position,runner_id FROM command_agent_local_mcp_runners
             WHERE command_id=?1 ORDER BY mcp_position,excluded,position",
        )?;
        let mut rows = statement.query([&id])?;
        while let Some(row) = rows.next()? {
            let mcp_position: i64 = row.get(0)?;
            let excluded: i64 = row.get(1)?;
            let position: i64 = row.get(2)?;
            let mcp = spec
                .local_mcps
                .get_mut(mcp_position as usize)
                .with_context(|| format!("Command {id}: local MCP runner has no MCP"))?;
            let runners = if excluded != 0 { &mut mcp.excluded_runners } else { &mut mcp.runners };
            ensure!(
                position == runners.len() as i64,
                "Command {id}: local MCP runner order is inconsistent"
            );
            runners.push(row.get::<_, String>(3)?.parse()?);
        }
    }
    {
        let mut statement = db.prepare(
            "SELECT position,mcp_id,name,revision FROM command_agent_remote_mcps WHERE command_id=?1 ORDER BY position",
        )?;
        let mut rows = statement.query([&id])?;
        while let Some(row) = rows.next()? {
            let position: i64 = row.get(0)?;
            ensure!(
                position == spec.remote_mcps.len() as i64,
                "Command {id}: remote MCP order is inconsistent"
            );
            spec.remote_mcps.push(RemoteMcpRef {
                id: row.get(1)?,
                name: row.get(2)?,
                revision: Revision(row.get::<_, String>(3)?.parse()?),
            });
        }
    }
    {
        let mut statement = db.prepare(
            "SELECT kind,position,name,mime,data,encoded_sha256 FROM command_agent_attachments
             WHERE command_id=?1 ORDER BY kind,position",
        )?;
        let mut rows = statement.query([&id])?;
        while let Some(row) = rows.next()? {
            let kind: String = row.get(0)?;
            let position: i64 = row.get(1)?;
            let name: String = row.get(2)?;
            let mime: String = row.get(3)?;
            let bytes: Vec<u8> = row.get(4)?;
            let expected: String = row.get(5)?;
            let data = STANDARD.encode(&bytes);
            ensure!(
                format!("{:x}", Sha256::digest(data.as_bytes())) == expected,
                "Command {id}: attachment encoding differs from the received input; restore the journal"
            );
            match kind.as_str() {
                "file" => {
                    ensure!(
                        position == spec.files.len() as i64,
                        "Command {id}: file attachment order is inconsistent"
                    );
                    spec.files.push(PromptFile { name, mime, data });
                }
                "image" => {
                    ensure!(
                        position == spec.images.len() as i64,
                        "Command {id}: image attachment order is inconsistent"
                    );
                    spec.images.push(PromptImage { name, mime, data });
                }
                _ => return Err(anyhow!("Command {id}: unknown attachment kind {kind}")),
            }
        }
    }
    Ok(Some(spec))
}

#[cfg(test)]
mod tests {
    use super::super::{outcomes, storage};
    use super::*;
    use serde_json::json;

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        db.execute_batch(storage::SCHEMA_DDL).unwrap();
        db.execute_batch(DDL).unwrap();
        db.execute_batch(outcomes::DDL).unwrap();
        db
    }

    fn insert_command(db: &Connection, command: &RunnerCommand) {
        let kind = match command.kind {
            CommandKind::CheckOpenCode => "check_open_code",
            CommandKind::PrepareWorkspace => "prepare_workspace",
            CommandKind::RunAgent => "run_agent",
            CommandKind::Checkpoint => "checkpoint",
            CommandKind::ReviewCheckpoint => "review_checkpoint",
            CommandKind::IntegrateReview => "integrate_review",
            CommandKind::TargetGit => "target_git",
        };
        let state = match command.state {
            CommandState::Pending => "pending",
            CommandState::Accepted => "accepted",
            CommandState::Succeeded => "succeeded",
            CommandState::Failed => "failed",
        };
        db.execute(
            "INSERT INTO commands(id,stream_id,runner_id,ownership_epoch,kind,state,reported,
                has_result,inputs_purged,recovery_required,target_git_started,target_git_started_known,
                archive_finished,archive_supplement_complete,archive_has_incomplete_blobs,
                archive_native_archived,archive_retry_after_ms)
             VALUES(?1,?2,?3,?4,?5,?6,0,0,0,0,0,1,0,0,0,0,0)",
            params![
                command.id.to_string(),
                command.stream_id.to_string(),
                command.runner_id.to_string(),
                command.ownership_epoch as i64,
                kind,
                state
            ],
        )
        .unwrap();
    }

    fn full_command() -> RunnerCommand {
        let direct = CommandId::new();
        let parent = CommandId::new();
        serde_json::from_value(json!({
            "id": CommandId::new(),
            "intent_key": "INTENT-1",
            "stream_id": StreamId::new(),
            "runner_id": RunnerId::new(),
            "ownership_epoch": u64::MAX,
            "kind": "run_agent",
            "state": "accepted",
            "result": {"status":"ready","version":"1.2.3"},
            "created_unix_ms": u64::MAX,
            "workspace_spec": {
                "project_id": ProjectId::new(),
                "branch": "feature",
                "base_branch": "main",
                "checkpoint": {
                    "command_id": CommandId::new(),
                    "commit": "a".repeat(40),
                    "bundle_sha256": "b".repeat(64),
                    "bundle_bytes": u64::MAX
                },
                "setup": {
                    "repository_source": "factory:managed",
                    "runner_id": RunnerId::new(),
                    "repository_path": "/repo",
                    "service_registration": "registration",
                    "harness": {
                        "instructions": ["AGENTS.md", "nested.md"],
                        "mcp": {"servers": {}}
                    }
                },
                "target_git": {
                    "resume": true,
                    "commit": true,
                    "commit_message": "message",
                    "tag": {"kind": "named", "name": "v1"},
                    "push": true,
                    "remote": "origin"
                }
            },
            "agent_spec": {
                "factory_handoff": true,
                "user_prompt": "user\u{0000}prompt",
                "discussion": true,
                "manual_turn": true,
                "defer_publication": true,
                "repo_skills": ["repo-skill", "second-skill"],
                "factory_skills": [{"id":"factory-skill","version":7}],
                "local_mcps": [{
                    "id": "local", "name": "Local", "command": ["run", "--flag"],
                    "runners": [RunnerId::new()],
                    "all_runners": true,
                    "excluded_runners": [RunnerId::new()]
                }],
                "remote_mcps": [{"id":"remote","name":"Remote","revision":42}],
                "files": [{"name":"notes.txt","mime":"text/plain","data":"aGVsbG8="}],
                "images": [{"name":"shot.png","mime":"image/png","data":"iVBORw0KGgo="}],
                "role": "merger",
                "review_of": TicketId::new(),
                "review_source": CommandId::new(),
                "read_only": true,
                "continuation": {
                    "root_command_id": CommandId::new(),
                    "previous_command_id": CommandId::new()
                },
                "prompt": format!(
                    "factory_direct_merge={direct}\nfactory_merge_parent={parent}\nfactory_merge_recovery=workspace-preflight\n"
                ),
                "profile": {
                    "context_planning": {"tokenizer":"o200k_base","knowledge_tokens":123},
                    "toolchain": "cargo",
                    "start_command": "start",
                    "test_command": "test",
                    "provider_id": "provider",
                    "model_id": "model"
                }
            },
            "agent_progress": {
                "session_id": "session",
                "message_id": "message",
                "phase": "running",
                "summary": "working"
            }
        }))
        .unwrap()
    }

    fn record(command: RunnerCommand, result: Option<CommandOutput>) -> Record {
        Record {
            inputs_purged: false,
            recovery_required: false,
            target_git_started: false,
            repository: None,
            review: None,
            checkpoint: None,
            runtime_published: false,
            removals: Default::default(),
            container_actions: Default::default(),
            command,
            ack_request: RequestId::new(),
            result_request: RequestId::new(),
            result,
            publication_notice: None,
            reported: false,
            draft_reset_verified: None,
            agent: None,
            excerpt: None,
            archive: Default::default(),
            compactions: Default::default(),
            question_snapshot: None,
            replies: Default::default(),
        }
    }

    #[test]
    fn schema_has_typed_columns_and_no_json_or_generic_tree() {
        let lower = DDL.lines().filter(|line|!line.trim_start().starts_with("--"))
            .collect::<Vec<_>>().join("\n").to_ascii_lowercase();
        assert!(!lower.contains("json"));
        assert!(!lower.contains("payload"));
        for column in [
            "agent_role",
            "agent_read_only",
            "agent_discussion",
            "agent_defer_publication",
            "agent_prompt",
            "agent_review_of",
            "agent_review_source",
            "workspace_spec_id",
            "command_agent_attachments",
            "workspace_specs",
        ] {
            assert!(DDL.contains(column), "missing authoritative column {column}");
        }
    }

    #[test]
    fn round_trips_every_received_field_and_keeps_result_sources_distinct() {
        let db = database();
        let command = full_command();
        let id = command.id;
        insert_command(&db, &command);
        let local = Some(OpenCodeStatus::Unavailable.into());
        let record = record(command.clone(), local.clone());
        let tx = db.unchecked_transaction().unwrap();
        save(&tx, &record).unwrap();
        outcomes::save(&tx, id, "local", &record.result).unwrap();
        tx.commit().unwrap();

        assert_eq!(load(&db, id).unwrap(), command);
        assert_eq!(outcomes::load(&db, id, "local").unwrap(), local);

        let epoch: i64 = db
            .query_row("SELECT ownership_epoch FROM commands WHERE id=?1", [id.to_string()], |row| row.get(0))
            .unwrap();
        assert_eq!(epoch, -1, "the commands column keeps the historical signed cast");
        let created: String = db
            .query_row("SELECT created_unix_ms FROM command_inputs WHERE command_id=?1", [id.to_string()], |row| row.get(0))
            .unwrap();
        assert_eq!(created, u64::MAX.to_string());

        let spec_id: String = db
            .query_row("SELECT workspace_spec_id FROM command_inputs WHERE command_id=?1", [id.to_string()], |row| row.get(0))
            .unwrap();
        assert!(spec_id.starts_with("workspace-spec/"));
        assert_eq!(
            load_workspace_spec(&db, &spec_id).unwrap(),
            command.workspace_spec.clone()
        );
        let paths: Vec<String> = {
            let mut statement = db
                .prepare("SELECT path FROM workspace_spec_harness_instructions WHERE spec_id=?1 ORDER BY position")
                .unwrap();
            statement
                .query_map([&spec_id], |row| row.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        assert_eq!(paths, ["AGENTS.md", "nested.md"]);

        let attachments: Vec<(String, i64)> = {
            let mut statement = db
                .prepare("SELECT kind,position FROM command_agent_attachments WHERE command_id=?1 ORDER BY kind,position")
                .unwrap();
            statement
                .query_map([id.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        assert_eq!(attachments, [("file".to_string(), 0), ("image".to_string(), 0)]);
    }

    #[test]
    fn distinguishes_absent_and_explicitly_empty_skill_selection() {
        let db = database();
        let mut absent = full_command();
        absent.id = CommandId::new();
        absent.agent_spec.as_mut().unwrap().repo_skills = None;
        insert_command(&db, &absent);
        let tx = db.unchecked_transaction().unwrap();
        save(&tx, &record(absent.clone(), None)).unwrap();
        tx.commit().unwrap();
        assert!(load(&db, absent.id).unwrap().agent_spec.unwrap().repo_skills.is_none());

        let mut empty = full_command();
        empty.id = CommandId::new();
        empty.agent_spec.as_mut().unwrap().repo_skills = Some(Vec::new());
        insert_command(&db, &empty);
        let tx = db.unchecked_transaction().unwrap();
        save(&tx, &record(empty.clone(), None)).unwrap();
        tx.commit().unwrap();
        assert_eq!(
            load(&db, empty.id).unwrap().agent_spec.unwrap().repo_skills,
            Some(Vec::new())
        );
    }

    #[test]
    fn stale_save_cannot_change_immutable_inputs() {
        let db = database();
        let command = full_command();
        let id = command.id;
        insert_command(&db, &command);
        let tx = db.unchecked_transaction().unwrap();
        save(&tx, &record(command.clone(), None)).unwrap();
        tx.commit().unwrap();

        for change in 0..3 {
            let mut changed = record(command.clone(), None);
            match change {
                0 => changed.command.intent_key = Some("other".into()),
                1 => changed.command.agent_spec.as_mut().unwrap().prompt.push('x'),
                _ => changed.command.workspace_spec.as_mut().unwrap().branch = "other".into(),
            }
            let tx = db.unchecked_transaction().unwrap();
            let error = save(&tx, &changed).unwrap_err().to_string();
            assert!(error.contains("immutable"), "{error}");
            tx.rollback().unwrap();
            assert_eq!(load(&db, id).unwrap(), command);
        }
    }

    #[test]
    fn purge_clears_attachments_and_command_binding_but_keeps_spec_version() {
        let db = database();
        let command = full_command();
        let id = command.id;
        let spec_id = workspace_spec_version_id(command.workspace_spec.as_ref().unwrap()).unwrap();
        insert_command(&db, &command);
        let tx = db.unchecked_transaction().unwrap();
        save(&tx, &record(command.clone(), None)).unwrap();
        tx.commit().unwrap();

        let mut purged = record(command, None);
        purged.inputs_purged = true;
        purged.command.workspace_spec = None;
        let spec = purged.command.agent_spec.as_mut().unwrap();
        spec.files.clear();
        spec.images.clear();
        let tx = db.unchecked_transaction().unwrap();
        save(&tx, &purged).unwrap();
        tx.commit().unwrap();

        let loaded = load(&db, id).unwrap();
        assert!(loaded.workspace_spec.is_none());
        let agent = loaded.agent_spec.as_ref().unwrap();
        assert!(agent.files.is_empty() && agent.images.is_empty());
        let attachments: i64 = db
            .query_row("SELECT COUNT(*) FROM command_agent_attachments WHERE command_id=?1", [id.to_string()], |row| row.get(0))
            .unwrap();
        assert_eq!(attachments, 0);
        let binding: Option<String> = db
            .query_row("SELECT workspace_spec_id FROM command_inputs WHERE command_id=?1", [id.to_string()], |row| row.get(0))
            .unwrap();
        assert!(binding.is_none());
        assert!(load_workspace_spec(&db, &spec_id).unwrap().is_some());

        let mut changed = record(loaded.clone(), None);
        changed.command.agent_spec.as_mut().unwrap().prompt.push('x');
        let tx = db.unchecked_transaction().unwrap();
        assert!(save(&tx, &changed).is_err());
        tx.rollback().unwrap();
    }

    #[test]
    fn workspace_spec_versions_are_content_addressed_shared_and_immutable() {
        let db = database();
        let spec = full_command().workspace_spec.unwrap();
        let tx = db.unchecked_transaction().unwrap();
        let id = save_workspace_spec(&tx, Some("legacy:target-git:1"), &spec).unwrap();
        // The diagnostic key never takes part in identity.
        assert_eq!(save_workspace_spec(&tx, Some("legacy:workspace:1"), &spec).unwrap(), id);
        tx.commit().unwrap();
        assert_eq!(load_workspace_spec(&db, &id).unwrap(), Some(spec.clone()));

        let original = spec.clone();
        let mut changed = spec;
        changed.branch.push_str("-changed");
        let tx = db.unchecked_transaction().unwrap();
        let other = save_workspace_spec(&tx, Some("legacy:target-git:1"), &changed).unwrap();
        tx.commit().unwrap();
        assert_ne!(other, id, "changed content is a new immutable version");
        assert_eq!(load_workspace_spec(&db, &id).unwrap(), Some(original));
        assert_eq!(load_workspace_spec(&db, &other).unwrap(), Some(changed));
    }

    #[test]
    fn identical_command_plans_share_one_workspace_spec_version() {
        let db = database();
        let first = full_command();
        let mut second = full_command();
        second.id = CommandId::new();
        second.workspace_spec = first.workspace_spec.clone();
        insert_command(&db, &first);
        insert_command(&db, &second);
        let tx = db.unchecked_transaction().unwrap();
        save(&tx, &record(first.clone(), None)).unwrap();
        save(&tx, &record(second.clone(), None)).unwrap();
        tx.commit().unwrap();
        let bound = |command: CommandId| -> String {
            db.query_row(
                "SELECT workspace_spec_id FROM command_inputs WHERE command_id=?1",
                [command.to_string()],
                |row| row.get(0),
            )
            .unwrap()
        };
        assert_eq!(bound(first.id), bound(second.id));
        let versions: i64 = db
            .query_row("SELECT COUNT(*) FROM workspace_specs", [], |row| row.get(0))
            .unwrap();
        assert_eq!(versions, 1);
    }

    #[test]
    fn unsupported_harness_rolls_back_without_a_spec_or_input_row() {
        let db = database();
        let mut command = full_command();
        command.id = CommandId::new();
        command.workspace_spec.as_mut().unwrap().setup.as_mut().unwrap().harness =
            Some(json!({"unknown": true}));
        insert_command(&db, &command);
        let id = command.id;
        let tx = db.unchecked_transaction().unwrap();
        assert!(save(&tx, &record(command, None)).is_err());
        tx.rollback().unwrap();
        let specs: i64 = db
            .query_row("SELECT COUNT(*) FROM workspace_specs", [], |row| row.get(0))
            .unwrap();
        let inputs: i64 = db
            .query_row("SELECT COUNT(*) FROM command_inputs WHERE command_id=?1", [id.to_string()], |row| row.get(0))
            .unwrap();
        assert_eq!((specs, inputs), (0, 0));
    }

    #[test]
    fn agent_progress_advances_without_rewriting_the_received_specification() {
        let db = database();
        let command = full_command();
        let id = command.id;
        insert_command(&db, &command);
        let tx = db.unchecked_transaction().unwrap();
        save(&tx, &record(command.clone(), None)).unwrap();
        tx.commit().unwrap();

        let progress = AgentProgress {
            session_id: "session".into(),
            message_id: "later".into(),
            phase: AgentPhase::Succeeded,
            summary: "done".into(),
        };
        let mut changed = record(command, None);
        changed.command.agent_progress = Some(progress.clone());
        let tx = db.unchecked_transaction().unwrap();
        save(&tx, &changed).unwrap();
        tx.commit().unwrap();
        assert_eq!(load(&db, id).unwrap().agent_progress, Some(progress));
    }
}
