use super::*;

const FIELDS: &str = "kind,git_summary_utf8,git_succeeded,review_checkpoint,target_commit,candidate_commit,tree,
    image,test_exit_code,removal_container,removal_started_at,removal_daemon,removal_observed_ms,log_path,
    review_command,target_branch,previous_commit,integration_commit,error_utf8,checkpoint_commit,checkpoint_parent,
    checkpoint_tree,checkpoint_bundle_path,checkpoint_sha256,checkpoint_bytes,checkpoint_manifest_path,opencode_version,workspace_path,
    workspace_branch,workspace_base_commit,agent_session_id,agent_message_id,agent_phase,agent_summary_utf8,
    publication_confirmed,publication_blocked,publication_confirmed_prefix,publication_conflict,publication_prepared,
    session_stopped,unsent_continuation,workspace_identity_failed,merger_uncommitted,old_merger_preflight,reviewer_action";

const OLD_MERGER_PREFLIGHT: &str =
    "Merger konnte nicht starten: Projektordner enthaelt eigene Aenderungen; nichts ueberschrieben";
const UNSENT_CONTINUATION_SUFFIX: &str = "OpenCode continuation stopped before sending the prompt;";

fn reviewer_action(summary: &str) -> Option<&'static str> {
    let value: serde_json::Value = serde_json::from_str(summary).ok()?;
    match value.get("action")?.as_str()? {
        "approve" => Some("approve"),
        "approve_decision" => Some("approve_decision"),
        "rework" => Some("rework"),
        _ => None,
    }
}

#[derive(Default)]
struct Fields {
    kind: &'static str,
    git_summary: Option<Vec<u8>>,
    git_succeeded: Option<bool>,
    review_checkpoint: Option<String>,
    target_commit: Option<String>,
    candidate_commit: Option<String>,
    tree: Option<String>,
    image: Option<String>,
    test_exit_code: Option<i32>,
    removal_container: Option<String>,
    removal_started_at: Option<String>,
    removal_daemon: Option<String>,
    removal_observed_ms: Option<u64>,
    log_path: Option<String>,
    review_command: Option<String>,
    target_branch: Option<String>,
    previous_commit: Option<String>,
    integration_commit: Option<String>,
    error: Option<Vec<u8>>,
    checkpoint_commit: Option<String>,
    checkpoint_parent: Option<String>,
    checkpoint_tree: Option<String>,
    checkpoint_bundle_path: Option<String>,
    checkpoint_sha256: Option<String>,
    checkpoint_bytes: Option<u64>,
    checkpoint_manifest_path: Option<String>,
    opencode_version: Option<String>,
    workspace_path: Option<String>,
    workspace_branch: Option<String>,
    workspace_base_commit: Option<String>,
    agent_session_id: Option<String>,
    agent_message_id: Option<String>,
    agent_phase: Option<&'static str>,
    agent_summary: Option<Vec<u8>>,
    publication_confirmed: bool,
    publication_blocked: bool,
    publication_confirmed_prefix: bool,
    publication_conflict: bool,
    publication_prepared: bool,
    session_stopped: bool,
    unsent_continuation: bool,
    workspace_identity_failed: bool,
    merger_uncommitted: bool,
    old_merger_preflight: bool,
    reviewer_action: Option<&'static str>,
}

impl Fields {
    fn from_output(value: &CommandOutput) -> Self {
        let mut fields = Self::default();
        match value {
            CommandOutput::TargetGit {
                git_summary,
                git_succeeded,
            } => {
                fields.kind = "target_git";
                fields.git_summary = Some(git_summary.as_bytes().to_vec());
                fields.git_succeeded = Some(*git_succeeded);
            }
            CommandOutput::Review { review } => {
                fields.kind = "review";
                fields.review_checkpoint = Some(review.checkpoint.to_string());
                fields.target_commit = Some(review.target_commit.clone());
                fields.candidate_commit = Some(review.candidate_commit.clone());
                fields.tree = Some(review.tree.clone());
                fields.image = Some(review.image.clone());
                fields.test_exit_code = Some(review.test_exit_code);
                fields.removal_container = Some(review.removal.runtime.container_id.clone());
                fields.removal_started_at = Some(review.removal.runtime.started_at.clone());
                fields.removal_daemon = Some(review.removal.daemon_id.clone());
                fields.removal_observed_ms = Some(review.removal.observed_unix_ms);
                fields.log_path = Some(review.log_path.clone());
            }
            CommandOutput::Integration { integration } => {
                fields.kind = "integration";
                fields.review_command = Some(integration.review_command.to_string());
                fields.target_branch = Some(integration.target_branch.clone());
                fields.previous_commit = Some(integration.previous_commit.clone());
                fields.integration_commit = Some(integration.commit.clone());
            }
            CommandOutput::ReviewError { review_error } => {
                fields.kind = "review_error";
                fields.error = Some(review_error.as_bytes().to_vec());
            }
            CommandOutput::Checkpoint { checkpoint } => {
                fields.kind = "checkpoint";
                fields.checkpoint_commit = Some(checkpoint.commit.clone());
                fields.checkpoint_parent = Some(checkpoint.parent.clone());
                fields.checkpoint_tree = Some(checkpoint.tree.clone());
                fields.checkpoint_bundle_path = Some(checkpoint.bundle_path.clone());
                fields.checkpoint_sha256 = Some(checkpoint.bundle_sha256.clone());
                fields.checkpoint_bytes = Some(checkpoint.bundle_bytes);
                fields.checkpoint_manifest_path = Some(checkpoint.manifest_path.clone());
            }
            CommandOutput::CheckpointError { checkpoint_error } => {
                fields.kind = "checkpoint_error";
                fields.error = Some(checkpoint_error.as_bytes().to_vec());
            }
            CommandOutput::OpenCode(value) => match value {
                OpenCodeStatus::NotConfigured => fields.kind = "not_configured",
                OpenCodeStatus::Unavailable => fields.kind = "unavailable",
                OpenCodeStatus::Ready { version } => {
                    fields.kind = "ready";
                    fields.opencode_version = Some(version.clone());
                }
                OpenCodeStatus::Unsupported { version } => {
                    fields.kind = "unsupported";
                    fields.opencode_version = Some(version.clone());
                }
            },
            CommandOutput::Workspace { workspace } => {
                fields.kind = "workspace";
                fields.workspace_path = Some(workspace.path.clone());
                fields.workspace_branch = Some(workspace.branch.clone());
                fields.workspace_base_commit = Some(workspace.base_commit.clone());
            }
            CommandOutput::WorkspaceError { workspace_error } => {
                fields.kind = "workspace_error";
                fields.error = Some(workspace_error.as_bytes().to_vec());
            }
            CommandOutput::Agent { agent } => {
                fields.kind = "agent";
                fields.agent_session_id = Some(agent.session_id.clone());
                fields.agent_message_id = Some(agent.message_id.clone());
                fields.agent_phase = Some(phase_name(agent.phase));
                fields.agent_summary = Some(agent.summary.as_bytes().to_vec());
                fields.publication_confirmed = publication_was_confirmed(&agent.summary);
                fields.publication_confirmed_prefix =
                    agent.summary.starts_with(PUBLICATION_CONFIRMED_PREFIX);
                fields.publication_blocked = publication_was_blocked(&agent.summary);
                fields.publication_conflict =
                    agent.summary.starts_with(PUBLICATION_CONFLICT_PREFIX);
                fields.publication_prepared =
                    agent.summary.starts_with(PUBLICATION_PREPARED_PREFIX);
                fields.session_stopped = agent.summary.starts_with(SESSION_STOPPED_PREFIX)
                    || interrupted_review_snapshot(&agent.summary);
                fields.unsent_continuation = agent.summary.starts_with(&format!(
                    "{SESSION_STOPPED_PREFIX}\n{UNSENT_CONTINUATION_SUFFIX}"
                ));
                fields.workspace_identity_failed = workspace_identity_failure(&agent.summary);
                fields.merger_uncommitted=agent.summary.starts_with(&format!("{PUBLICATION_BLOCKED_PREFIX}\nErgebnis im Arbeitsbereich erhalten. Automatische Übernahme blockiert: {MERGER_UNCOMMITTED_RESULT}\n"));
                fields.old_merger_preflight = agent.summary == OLD_MERGER_PREFLIGHT;
                fields.reviewer_action = reviewer_action(&agent.summary);
            }
        }
        fields
    }

    fn values(&self, id: CommandId) -> Vec<pg::Value> {
        params![
            id.to_string(),
            self.kind,
            self.git_summary,
            self.git_succeeded,
            self.review_checkpoint,
            self.target_commit,
            self.candidate_commit,
            self.tree,
            self.image,
            self.test_exit_code,
            self.removal_container,
            self.removal_started_at,
            self.removal_daemon,
            self.removal_observed_ms,
            self.log_path,
            self.review_command,
            self.target_branch,
            self.previous_commit,
            self.integration_commit,
            self.error,
            self.checkpoint_commit,
            self.checkpoint_parent,
            self.checkpoint_tree,
            self.checkpoint_bundle_path,
            self.checkpoint_sha256,
            self.checkpoint_bytes,
            self.checkpoint_manifest_path,
            self.opencode_version,
            self.workspace_path,
            self.workspace_branch,
            self.workspace_base_commit,
            self.agent_session_id,
            self.agent_message_id,
            self.agent_phase,
            self.agent_summary,
            self.publication_confirmed,
            self.publication_blocked,
            self.publication_confirmed_prefix,
            self.publication_conflict,
            self.publication_prepared,
            self.session_stopped,
            self.unsent_continuation,
            self.workspace_identity_failed,
            self.merger_uncommitted,
            self.old_merger_preflight,
            self.reviewer_action
        ]
    }
}

pub(super) fn write(
    tx: &Transaction<'_>,
    id: CommandId,
    value: Option<&CommandOutput>,
) -> Result<()> {
    write_table(tx, id, value, "command_results")
}

pub(super) fn write_termination(
    tx: &Transaction<'_>,
    id: CommandId,
    value: Option<&CommandOutput>,
) -> Result<()> {
    write_table(tx, id, value, "runtime_termination_results")
}

fn write_table(
    tx: &Transaction<'_>,
    id: CommandId,
    value: Option<&CommandOutput>,
    table: &str,
) -> Result<()> {
    tx.execute(
        &format!("DELETE FROM {table} WHERE command_id=$1"),
        [id.to_string()],
    )?;
    if let Some(value) = value {
        let fields = Fields::from_output(value);
        let placeholders = (1..=46)
            .map(|i| format!("${i}"))
            .collect::<Vec<_>>()
            .join(",");
        tx.execute(
            &format!("INSERT INTO {table}(command_id,{FIELDS}) VALUES({placeholders})"),
            fields.values(id),
        )?;
    }
    Ok(())
}

fn text(row: &pg::Row, column: &str) -> pg::Result<String> {
    String::from_utf8(row.get::<_, Vec<u8>>(column)?).map_err(|_| pg::Error::Conversion)
}

pub(super) fn output(row: &pg::Row) -> pg::Result<CommandOutput> {
    let id = |column| {
        row.get::<_, String>(column)?
            .parse()
            .map_err(|_| pg::Error::Conversion)
    };
    Ok(match row.get::<_, String>("kind")?.as_str() {
        "target_git" => CommandOutput::TargetGit {
            git_summary: text(row, "git_summary_utf8")?,
            git_succeeded: row.get("git_succeeded")?,
        },
        "review" => CommandOutput::Review {
            review: ReviewResult {
                checkpoint: id("review_checkpoint")?,
                target_commit: row.get("target_commit")?,
                candidate_commit: row.get("candidate_commit")?,
                tree: row.get("tree")?,
                image: row.get("image")?,
                test_exit_code: row.get("test_exit_code")?,
                log_path: row.get("log_path")?,
                removal: RemovalProof {
                    runtime: RuntimeRef {
                        container_id: row.get("removal_container")?,
                        started_at: row.get("removal_started_at")?,
                    },
                    daemon_id: row.get("removal_daemon")?,
                    observed_unix_ms: integer(row, "removal_observed_ms")?,
                },
            },
        },
        "integration" => CommandOutput::Integration {
            integration: IntegrationResult {
                review_command: id("review_command")?,
                target_branch: row.get("target_branch")?,
                previous_commit: row.get("previous_commit")?,
                commit: row.get("integration_commit")?,
            },
        },
        "review_error" => CommandOutput::ReviewError {
            review_error: text(row, "error_utf8")?,
        },
        "checkpoint" => CommandOutput::Checkpoint {
            checkpoint: GitCheckpoint {
                commit: row.get("checkpoint_commit")?,
                parent: row.get("checkpoint_parent")?,
                tree: row.get("checkpoint_tree")?,
                bundle_path: row.get("checkpoint_bundle_path")?,
                bundle_sha256: row.get("checkpoint_sha256")?,
                bundle_bytes: integer(row, "checkpoint_bytes")?,
                manifest_path: row.get("checkpoint_manifest_path")?,
            },
        },
        "checkpoint_error" => CommandOutput::CheckpointError {
            checkpoint_error: text(row, "error_utf8")?,
        },
        "not_configured" => CommandOutput::OpenCode(OpenCodeStatus::NotConfigured),
        "ready" => CommandOutput::OpenCode(OpenCodeStatus::Ready {
            version: row.get("opencode_version")?,
        }),
        "unsupported" => CommandOutput::OpenCode(OpenCodeStatus::Unsupported {
            version: row.get("opencode_version")?,
        }),
        "unavailable" => CommandOutput::OpenCode(OpenCodeStatus::Unavailable),
        "workspace" => CommandOutput::Workspace {
            workspace: Workspace {
                path: row.get("workspace_path")?,
                branch: row.get("workspace_branch")?,
                base_commit: row.get("workspace_base_commit")?,
            },
        },
        "workspace_error" => CommandOutput::WorkspaceError {
            workspace_error: text(row, "error_utf8")?,
        },
        "agent" => CommandOutput::Agent {
            agent: AgentProgress {
                session_id: row.get("agent_session_id")?,
                message_id: row.get("agent_message_id")?,
                phase: read_phase(&row.get::<_, String>("agent_phase")?)?,
                summary: text(row, "agent_summary_utf8")?,
            },
        },
        _ => return Err(pg::Error::Conversion),
    })
}

pub(super) fn read_values(
    db: &Connection,
    ids: Vec<pg::Value>,
) -> Result<Vec<(String, CommandOutput)>> {
    read_table(db, ids, "command_results")
}

pub(super) fn read_termination(
    db: &Connection,
    ids: Vec<pg::Value>,
) -> Result<Vec<(String, CommandOutput)>> {
    read_table(db, ids, "runtime_termination_results")
}

pub(super) fn read_fields() -> String {
    FIELDS
        .split(',')
        .map(str::trim)
        .map(|column| {
            if matches!(column, "removal_observed_ms" | "checkpoint_bytes") {
                format!("{column}::text AS {column}")
            } else {
                column.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn read_table(
    db: &Connection,
    ids: Vec<pg::Value>,
    table: &str,
) -> Result<Vec<(String, CommandOutput)>> {
    let fields = read_fields();
    let mut statement = db.prepare(&format!(
        "SELECT command_id,{fields} FROM {table} WHERE command_id=ANY($1::text[])"
    ))?;
    Ok(statement
        .query_map(ids, |row| {
            Ok((row.get::<_, String>("command_id")?, output(row)?))
        })?
        .collect::<pg::Result<Vec<_>>>()?)
}

#[cfg(test)]
#[path = "../../../tests/unit/store/command_storage/outputs/tests.rs"]
mod tests;
