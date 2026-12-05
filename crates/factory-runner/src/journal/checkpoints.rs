//! One typed authority for the Runner checkpoint plan. Context JSON is an old
//! wire encoding only: it is never stored in these tables or in command_nodes.
use super::Record;
use crate::checkpoint::Plan;
use anyhow::{ensure, Context, Result};
use factory_core::*;
use rusqlite::{named_params, params, Connection, OptionalExtension, Row, Transaction};

pub(super) const DDL: &str = include_str!("checkpoints.sql");

fn context(raw: &str) -> Result<CheckpointContext> {
    let value: CheckpointContext = serde_json::from_str(raw)
        .context("Unsupported checkpoint context; add a typed contract adapter before retrying")?;
    // Also rejects unknown nested attributes, omitted/defaulted fields and
    // noncanonical legacy encodings rather than silently changing old input.
    ensure!(
        serde_json::to_value(&value)?.to_string() == raw,
        "Checkpoint context cannot be preserved by this contract; add a lossless typed adapter before retrying"
    );
    Ok(value)
}

pub(super) fn save(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    let id = record.command.id.to_string();
    let Some(plan) = &record.checkpoint else {
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM checkpoint_operations WHERE command_id=?1)",
            [&id],
            |r| r.get(0),
        )?;
        ensure!(
            !exists,
            "A persisted checkpoint plan cannot be removed by a stale command save"
        );
        return Ok(());
    };
    ensure!(
        plan.spec.command_id == record.command.id,
        "Checkpoint command identity mismatch"
    );
    let context = context(&plan.spec.context)?;
    ensure!(
        context.stream_id == record.command.stream_id,
        "Checkpoint stream identity mismatch"
    );
    if let Some(artifact) = &plan.artifact {
        ensure!(
            artifact.commit == plan.commit
                && artifact.parent == plan.parent
                && artifact.tree == plan.tree,
            "Checkpoint artifact differs from its pinned Git plan"
        );
    }
    let previous = load(tx, record.command.id)?;
    let existing = previous.is_some();
    if let Some(previous) = previous {
        let mut candidate = plan.clone();
        candidate.artifact = previous.artifact.clone();
        ensure!(
            serde_json::to_value(&candidate)? == serde_json::to_value(&previous)?,
            "Checkpoint plan is immutable; restore the original plan before retrying"
        );
        if let Some(artifact) = previous.artifact {
            ensure!(
                plan.artifact.as_ref() == Some(&artifact),
                "Checkpoint artifact is immutable"
            );
        }
    }
    let origin = plan.spec.project_result.as_ref();
    let predecessor = context.predecessor_checkpoint.as_ref();
    let planning = context.profile.context_planning.as_ref();
    let tokenizer = planning.map(|p| match p.tokenizer {
        ContextTokenizer::Cl100kBase => "cl100k_base",
        ContextTokenizer::O200kBase => "o200k_base",
        ContextTokenizer::P50kBase => "p50k_base",
    });
    let artifact = plan.artifact.as_ref();
    tx.execute(
        "INSERT INTO checkpoint_operations(
            command_id,committed_only,origin_runner,origin_repository,origin_path,origin_base_branch,
            project_id,goal,branch,predecessor_command,predecessor_commit,predecessor_sha256,predecessor_bytes,
            toolchain,start_command,test_command,provider_id,model_id,tokenizer,knowledge_tokens,knowledge,
            archives_may_be_incomplete,workspace_path,workspace_branch,workspace_base_commit,directory,
            parent,tree,commit_oid,bundle_path,bundle_sha256,bundle_bytes,manifest_path)
         VALUES(:id,:committed,:origin_runner,:origin_repository,:origin_path,:origin_branch,
            :project,:goal,:branch,:predecessor,:predecessor_commit,:predecessor_sha,:predecessor_bytes,
            :toolchain,:start,:test,:provider,:model,:tokenizer,:tokens,:knowledge,:incomplete,
            :workspace,:workspace_branch,:base,:directory,:parent,:tree,:commit,:bundle,:sha,:bytes,:manifest)
         ON CONFLICT(command_id) DO UPDATE SET
            bundle_path=excluded.bundle_path,bundle_sha256=excluded.bundle_sha256,
            bundle_bytes=excluded.bundle_bytes,manifest_path=excluded.manifest_path",
        named_params! {
            ":id": id, ":committed": plan.spec.committed_only,
            ":origin_runner": origin.map(|o| o.runner_id.to_string()),
            ":origin_repository": origin.map(|o| &o.repository),
            ":origin_path": origin.map(|o| &o.repository_path),
            ":origin_branch": origin.map(|o| &o.base_branch),
            ":project": context.project_id.to_string(), ":goal": context.goal, ":branch": context.branch,
            ":predecessor": predecessor.map(|p| p.command_id.to_string()),
            ":predecessor_commit": predecessor.map(|p| &p.commit),
            ":predecessor_sha": predecessor.map(|p| &p.bundle_sha256),
            ":predecessor_bytes": predecessor.map(|p| p.bundle_bytes.to_string()),
            ":toolchain": context.profile.toolchain, ":start": context.profile.start_command,
            ":test": context.profile.test_command, ":provider": context.profile.provider_id,
            ":model": context.profile.model_id, ":tokenizer": tokenizer,
            ":tokens": planning.map(|p| p.knowledge_tokens.to_string()), ":knowledge": context.knowledge,
            ":incomplete": context.archives_may_be_incomplete,
            ":workspace": plan.workspace.path, ":workspace_branch": plan.workspace.branch,
            ":base": plan.workspace.base_commit,
            ":directory": plan.directory.to_str().context("Non-UTF8 checkpoint directory")?,
            ":parent": plan.parent, ":tree": plan.tree, ":commit": plan.commit,
            ":bundle": artifact.map(|a| &a.bundle_path), ":sha": artifact.map(|a| &a.bundle_sha256),
            ":bytes": artifact.map(|a| a.bundle_bytes.to_string()),
            ":manifest": artifact.map(|a| &a.manifest_path),
        },
    )?;
    if existing {
        return Ok(());
    }
    // Inputs are immutable. Replays only update the artifact above, never rewrite
    // the source/proof lists or create a second independently mutable copy.
    for (position, source) in plan.spec.source_commands.iter().enumerate() {
        tx.execute(
            "INSERT INTO checkpoint_sources(command_id,position,source_id) VALUES(?1,?2,?3)",
            params![id, position as i64, source.to_string()],
        )?;
    }
    for (position, ticket) in context.ticket_ids.iter().enumerate() {
        tx.execute(
            "INSERT INTO checkpoint_tickets(command_id,position,ticket_id) VALUES(?1,?2,?3)",
            params![id, position as i64, ticket.to_string()],
        )?;
    }
    for (position, proof) in plan.spec.stopped_runtimes.iter().enumerate() {
        tx.execute(
            "INSERT INTO checkpoint_proofs(command_id,position,container_id,started_at,daemon_id,observed_ms)
             VALUES(?1,?2,?3,?4,?5,?6)",
            params![id, position as i64, proof.runtime.container_id, proof.runtime.started_at,
                proof.daemon_id, proof.observed_unix_ms.to_string()],
        )?;
    }
    Ok(())
}

fn parsed<T: std::str::FromStr>(row: &Row<'_>, name: &str) -> rusqlite::Result<T>
where
    T::Err: std::error::Error + Send + Sync + 'static,
{
    row.get::<_, String>(name)?.parse().map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}

pub(super) fn load(db: &Connection, command: CommandId) -> Result<Option<Plan>> {
    let selected = db.query_row(
        "SELECT p.committed_only,p.origin_runner,p.origin_repository,p.origin_path,p.origin_base_branch,
            p.project_id,c.stream_id,p.goal,p.branch,p.predecessor_command,p.predecessor_commit,
            p.predecessor_sha256,p.predecessor_bytes,p.toolchain,p.start_command,p.test_command,
            p.provider_id,p.model_id,p.tokenizer,p.knowledge_tokens,p.knowledge,p.archives_may_be_incomplete,
            p.workspace_path,p.workspace_branch,p.workspace_base_commit,p.directory,p.parent,p.tree,p.commit_oid,
            p.bundle_path,p.bundle_sha256,p.bundle_bytes,p.manifest_path
         FROM checkpoint_operations p JOIN commands c ON c.id=p.command_id WHERE p.command_id=?1",
        [command.to_string()],
        |r| {
            let origin = r.get::<_, Option<String>>("origin_runner")?.map(|_| {
                Ok::<_, rusqlite::Error>(ProjectCheckpointOrigin {
                    runner_id: parsed(r, "origin_runner")?, repository: r.get("origin_repository")?,
                    repository_path: r.get("origin_path")?, base_branch: r.get("origin_base_branch")?,
                })
            }).transpose()?;
            let predecessor = r.get::<_, Option<String>>("predecessor_command")?.map(|_| {
                Ok::<_, rusqlite::Error>(CheckpointImport {
                    command_id: parsed(r, "predecessor_command")?, commit: r.get("predecessor_commit")?,
                    bundle_sha256: r.get("predecessor_sha256")?, bundle_bytes: parsed(r, "predecessor_bytes")?,
                })
            }).transpose()?;
            let planning = r.get::<_, Option<String>>("tokenizer")?.map(|name| {
                Ok::<_, rusqlite::Error>(ContextPlanning {
                    tokenizer: match name.as_str() {
                        "cl100k_base" => ContextTokenizer::Cl100kBase,
                        "o200k_base" => ContextTokenizer::O200kBase,
                        "p50k_base" => ContextTokenizer::P50kBase,
                        _ => return Err(rusqlite::Error::InvalidQuery),
                    },
                    knowledge_tokens: parsed(r, "knowledge_tokens")?,
                })
            }).transpose()?;
            let context = CheckpointContext {
                project_id: parsed(r, "project_id")?, stream_id: parsed(r, "stream_id")?,
                goal: r.get("goal")?, ticket_ids: vec![], branch: r.get("branch")?,
                predecessor_checkpoint: predecessor,
                profile: ExecutionProfile {
                    toolchain: r.get("toolchain")?, start_command: r.get("start_command")?,
                    test_command: r.get("test_command")?, provider_id: r.get("provider_id")?,
                    model_id: r.get("model_id")?, context_planning: planning,
                },
                knowledge: r.get("knowledge")?, archives_may_be_incomplete: r.get("archives_may_be_incomplete")?,
            };
            let artifact = r.get::<_, Option<String>>("bundle_path")?.map(|bundle| {
                Ok::<_, rusqlite::Error>(GitCheckpoint {
                    commit: r.get("commit_oid")?, parent: r.get("parent")?, tree: r.get("tree")?,
                    bundle_path: bundle, bundle_sha256: r.get("bundle_sha256")?,
                    bundle_bytes: parsed(r, "bundle_bytes")?, manifest_path: r.get("manifest_path")?,
                })
            }).transpose()?;
            Ok((context, Plan {
                spec: CheckpointSpec {
                    command_id: command, source_commands: vec![], stopped_runtimes: vec![],
                    context: String::new(), committed_only: r.get("committed_only")?, project_result: origin,
                },
                workspace: Workspace {
                    path: r.get("workspace_path")?, branch: r.get("workspace_branch")?, base_commit: r.get("workspace_base_commit")?,
                },
                directory: r.get::<_, String>("directory")?.into(),
                parent: r.get("parent")?, tree: r.get("tree")?, commit: r.get("commit_oid")?, artifact,
            }))
        },
    ).optional()?;
    let Some((mut context, mut plan)) = selected else {
        return Ok(None);
    };
    let key = command.to_string();
    let mut stmt = db.prepare(
        "SELECT source_id FROM checkpoint_sources WHERE command_id=?1 ORDER BY position",
    )?;
    plan.spec.source_commands = stmt
        .query_map([&key], |r| parsed(r, "source_id"))?
        .collect::<rusqlite::Result<_>>()?;
    let mut stmt = db.prepare(
        "SELECT ticket_id FROM checkpoint_tickets WHERE command_id=?1 ORDER BY position",
    )?;
    context.ticket_ids = stmt
        .query_map([&key], |r| parsed(r, "ticket_id"))?
        .collect::<rusqlite::Result<_>>()?;
    let mut stmt = db.prepare(
        "SELECT container_id,started_at,daemon_id,observed_ms FROM checkpoint_proofs WHERE command_id=?1 ORDER BY position",
    )?;
    plan.spec.stopped_runtimes = stmt
        .query_map([&key], |r| {
            Ok(RemovalProof {
                runtime: RuntimeRef {
                    container_id: r.get("container_id")?,
                    started_at: r.get("started_at")?,
                },
                daemon_id: r.get("daemon_id")?,
                observed_unix_ms: parsed(r, "observed_ms")?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    plan.spec.context = serde_json::to_value(context)?.to_string();
    Ok(Some(plan))
}

pub(super) fn migrate(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(DDL)?;
    let mut after = String::new();
    loop {
        let mut stmt = tx.prepare("SELECT id FROM commands WHERE id>?1 ORDER BY id LIMIT 16")?;
        let ids = stmt
            .query_map([&after], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if ids.is_empty() {
            break;
        }
        for id in ids {
            let mut value =
                super::storage::load_record_value(tx, &id)?.context("Missing legacy record")?;
            // Validate newly strict shared types even on records without a
            // local checkpoint plan (e.g. a historical checkpoint result).
            // Do not commit a schema upgrade that the new reader cannot open.
            let record: Record = serde_json::from_value(value.clone())
                .with_context(|| format!("Unsupported journal contract in command {id}; add a typed adapter before retrying"))?;
            ensure!(
                record.command.id.to_string() == id,
                "Checkpoint record identity mismatch: {id}"
            );
            if let Some(raw) = value
                .as_object_mut()
                .context("Invalid legacy record")?
                .remove("checkpoint")
            {
                if !raw.is_null() {
                    ensure!(serde_json::to_value(&record.checkpoint)? == raw,
                        "Unsupported checkpoint attributes in command {id}; add a typed adapter before retrying");
                    save(tx, &record)
                        .with_context(|| format!("Checkpoint migration for command {id}"))?;
                    ensure!(
                        serde_json::to_value(
                            load(tx, record.command.id)?.context("Missing migrated checkpoint")?
                        )? == raw,
                        "Checkpoint migration round-trip mismatch for command {id}"
                    );
                }
                // Reindex the old tree after removing this subtree. Preserve
                // all other values, including unknown unrelated attributes;
                // serializing Record here would silently drop those.
                super::storage::replace_record_nodes(tx, &id, &value)?;
            }
            after = id;
        }
    }
    tx.execute_batch("PRAGMA user_version=13")?;
    Ok(())
}
