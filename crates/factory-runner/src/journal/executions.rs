//! Durable native execution identity, delivery boundaries, and exact staged input.
use super::Record;
use crate::{
    agent::Execution,
    containment::{Config, Identity},
};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use std::collections::BTreeMap;

pub(super) const DDL: &str = "
CREATE TABLE agent_executions(
 command_id TEXT PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
 provider_id TEXT,model_id TEXT,
 workspace_path TEXT NOT NULL,workspace_branch TEXT NOT NULL,workspace_base_commit TEXT NOT NULL,
 endpoint TEXT NOT NULL,session_attempted INTEGER NOT NULL CHECK(session_attempted IN (0,1)),
 prompt_attempted INTEGER NOT NULL CHECK(prompt_attempted IN (0,1)),
 interrupt_attempted INTEGER NOT NULL CHECK(interrupt_attempted IN (0,1)),
 previous_assistant TEXT,mcp_retry_after_ms TEXT NOT NULL,remote_mcp_registration TEXT,
 idle_without_result_since_ms TEXT,queued_sequence TEXT,queued_request TEXT,
 queued_input_request TEXT,queued_input_prompt TEXT,input_prompt TEXT,
  inputs_cleaned INTEGER NOT NULL CHECK(inputs_cleaned IN (0,1)),input_cleanup_after_ms TEXT NOT NULL,
  legacy_idle_result_fingerprint_present INTEGER NOT NULL DEFAULT 0
      CHECK(legacy_idle_result_fingerprint_present IN (0,1)),
  legacy_idle_result_fingerprint_value TEXT CHECK(
      (legacy_idle_result_fingerprint_present=1 OR legacy_idle_result_fingerprint_value IS NULL)
      AND (legacy_idle_result_fingerprint_value IS NULL OR
          (typeof(legacy_idle_result_fingerprint_value)='text'
           AND length(legacy_idle_result_fingerprint_value)=64
           AND length(CAST(legacy_idle_result_fingerprint_value AS BLOB))=64
           AND legacy_idle_result_fingerprint_value NOT GLOB '*[^0-9a-fA-F]*'))),
 CHECK((provider_id IS NULL)=(model_id IS NULL)),
 CHECK((queued_sequence IS NULL)=(queued_request IS NULL)),
 CHECK((queued_input_request IS NULL)=(queued_input_prompt IS NULL)));
CREATE INDEX agent_execution_workspace ON agent_executions(workspace_path,command_id);
CREATE INDEX agent_execution_cleanup ON agent_executions(inputs_cleaned,input_cleanup_after_ms,command_id);
CREATE TABLE agent_runtime_identities(
 command_id TEXT PRIMARY KEY REFERENCES agent_executions(command_id) ON DELETE CASCADE,
 daemon_id TEXT,stream_id TEXT NOT NULL,container_id TEXT NOT NULL,docker_socket TEXT NOT NULL,
 started_at TEXT NOT NULL,endpoint TEXT NOT NULL,workspace TEXT NOT NULL);
CREATE TABLE agent_input_batches(
 command_id TEXT NOT NULL REFERENCES agent_executions(command_id) ON DELETE CASCADE,
 batch_id TEXT NOT NULL,PRIMARY KEY(command_id,batch_id));
CREATE TABLE agent_input_batch_files(
 command_id TEXT NOT NULL,batch_id TEXT NOT NULL,position INTEGER NOT NULL CHECK(position>=0),
 name TEXT NOT NULL,mime TEXT NOT NULL,data TEXT NOT NULL,
 PRIMARY KEY(command_id,batch_id,position),
 FOREIGN KEY(command_id,batch_id) REFERENCES agent_input_batches(command_id,batch_id) ON DELETE CASCADE);
";
// Fixed-width decimal is an exact, ordered SQLite representation of the full
// unsigned domain, including timestamps above i64::MAX. No saturating copies.
pub(super) fn unsigned(value: u64) -> String {
    format!("{value:020}")
}

pub(super) fn save(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    let id = record.command.id.to_string();
    let previous = load(tx, record.command.id)?;
    let existing_batches = previous
        .as_ref()
        .map(|a| {
            a.input_batches
                .keys()
                .cloned()
                .collect::<std::collections::BTreeSet<_>>()
        })
        .unwrap_or_default();
    let Some(a) = &record.agent else {
        ensure!(
            previous.is_none(),
            "Command {id}: stale save would remove execution identity"
        );
        return Ok(());
    };
    if let Some(old) = previous {
        ensure!(
            old.legacy_idle_result_fingerprint == a.legacy_idle_result_fingerprint,
            "Command {id}: historical idle-result fingerprint presence is immutable"
        );
        ensure!(
            a.workspace == old.workspace
                && a.endpoint == old.endpoint
                && old
                    .model
                    .as_ref()
                    .is_none_or(|v| Some(v) == a.model.as_ref())
                && old
                    .runtime
                    .as_ref()
                    .is_none_or(|v| Some(v) == a.runtime.as_ref()),
            "Command {id}: immutable execution/runtime binding changed"
        );
        ensure!(
            !old.session_attempted || a.session_attempted,
            "Command {id}: stale session delivery boundary"
        );
        ensure!(
            !old.prompt_attempted || a.prompt_attempted,
            "Command {id}: stale prompt delivery boundary"
        );
        ensure!(
            !old.prompt_attempted || old.input_prompt == a.input_prompt,
            "Command {id}: attempted prompt input is immutable"
        );
        if !(record.inputs_purged && a.input_batches.is_empty()) {
            ensure!(
                old.input_batches
                    .iter()
                    .all(|(key, files)| a.input_batches.get(key) == Some(files)),
                "Command {id}: stale save would remove or rebind an immutable input batch"
            );
        }
        if let Some((sequence, request)) = old.queued_prompt {
            ensure!(
                a.queued_prompt.is_some_and(
                    |(next, id)| next > sequence || (next == sequence && id == request)
                ),
                "Command {id}: queued prompt delivery receipt moved backwards or changed identity"
            );
        }
        if let Some((request, text)) = &old.queued_input_prompt {
            ensure!(
                a.queued_input_prompt
                    .as_ref()
                    .is_some_and(|(next, next_text)| next != request || next_text == text),
                "Command {id}: queued request input is immutable"
            );
        }
    }
    tx.execute("INSERT INTO agent_executions(command_id,provider_id,model_id,workspace_path,workspace_branch,workspace_base_commit,
        endpoint,session_attempted,prompt_attempted,interrupt_attempted,previous_assistant,mcp_retry_after_ms,
        remote_mcp_registration,idle_without_result_since_ms,queued_sequence,queued_request,queued_input_request,queued_input_prompt,
        input_prompt,inputs_cleaned,input_cleanup_after_ms,legacy_idle_result_fingerprint_present,legacy_idle_result_fingerprint_value)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23)
        ON CONFLICT(command_id) DO UPDATE SET provider_id=excluded.provider_id,model_id=excluded.model_id,
        session_attempted=excluded.session_attempted,prompt_attempted=excluded.prompt_attempted,
        interrupt_attempted=excluded.interrupt_attempted,previous_assistant=excluded.previous_assistant,
        mcp_retry_after_ms=excluded.mcp_retry_after_ms,remote_mcp_registration=excluded.remote_mcp_registration,
        idle_without_result_since_ms=excluded.idle_without_result_since_ms,queued_sequence=excluded.queued_sequence,
        queued_request=excluded.queued_request,queued_input_request=excluded.queued_input_request,
        queued_input_prompt=excluded.queued_input_prompt,input_prompt=excluded.input_prompt,
        inputs_cleaned=excluded.inputs_cleaned,input_cleanup_after_ms=excluded.input_cleanup_after_ms",params![
        id,a.model.as_ref().map(|m|&m.0),a.model.as_ref().map(|m|&m.1),a.workspace.path,a.workspace.branch,a.workspace.base_commit,
        a.endpoint,a.session_attempted,a.prompt_attempted,a.interrupt_attempted,a.previous_assistant,unsigned(a.mcp_retry_after_ms),
        a.remote_mcp_registration.map(|v|v.to_string()),a.idle_without_result_since_ms.map(unsigned),
        a.queued_prompt.map(|v|unsigned(v.0)),a.queued_prompt.map(|v|v.1.to_string()),
        a.queued_input_prompt.as_ref().map(|v|v.0.to_string()),a.queued_input_prompt.as_ref().map(|v|&v.1),
        a.input_prompt,a.inputs_cleaned,unsigned(a.input_cleanup_after_ms),!a.legacy_idle_result_fingerprint.is_absent(),
        a.legacy_idle_result_fingerprint.digest()])?;
    if let Some(r) = &a.runtime {
        let socket = r
            .config
            .docker_socket
            .to_str()
            .context("Runtime socket path is not UTF-8")?;
        tx.execute("INSERT INTO agent_runtime_identities VALUES(?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT(command_id) DO NOTHING",
            params![id,r.daemon_id,r.config.stream_id.to_string(),r.config.container_id,socket,r.started_at,r.endpoint,r.workspace])?;
    }
    if record.inputs_purged && a.input_batches.is_empty() {
        tx.execute("DELETE FROM agent_input_batches WHERE command_id=?1", [&id])?;
    }
    let mut batch =
        tx.prepare_cached("INSERT INTO agent_input_batches(command_id,batch_id) VALUES(?1,?2)")?;
    let mut files =
        tx.prepare_cached("INSERT INTO agent_input_batch_files VALUES(?1,?2,?3,?4,?5,?6)")?;
    for (name, items) in &a.input_batches {
        if existing_batches.contains(name) {
            continue;
        }
        batch.execute(params![id, name])?;
        for (position, file) in items.iter().enumerate() {
            files.execute(params![
                id,
                name,
                position as i64,
                file.name,
                file.mime,
                file.data
            ])?;
        }
    }
    Ok(())
}
pub(super) fn load(db: &Connection, command: CommandId) -> Result<Option<Execution>> {
    let id = command.to_string();
    let mut stmt=db.prepare("SELECT provider_id,model_id,workspace_path,workspace_branch,workspace_base_commit,
        endpoint,session_attempted,prompt_attempted,interrupt_attempted,previous_assistant,mcp_retry_after_ms,
        remote_mcp_registration,idle_without_result_since_ms,queued_sequence,queued_request,queued_input_request,
        queued_input_prompt,input_prompt,inputs_cleaned,input_cleanup_after_ms,legacy_idle_result_fingerprint_present,
        legacy_idle_result_fingerprint_value FROM agent_executions WHERE command_id=?1")?;
    let mut rows = stmt.query([&id])?;
    let Some(r) = rows.next()? else {
        return Ok(None);
    };
    let provider: Option<String> = r.get(0)?;
    let model: Option<String> = r.get(1)?;
    let sequence: Option<String> = r.get(13)?;
    let request: Option<String> = r.get(14)?;
    let input_request: Option<String> = r.get(15)?;
    let input_text: Option<String> = r.get(16)?;
    let mut a = Execution {
        recovery: None,
        model: provider.zip(model),
        workspace: Workspace {
            path: r.get(2)?,
            branch: r.get(3)?,
            base_commit: r.get(4)?,
        },
        endpoint: r.get(5)?,
        session_attempted: r.get(6)?,
        prompt_attempted: r.get(7)?,
        interrupt_attempted: r.get(8)?,
        previous_assistant: r.get(9)?,
        mcp_retry_after_ms: r.get::<_, String>(10)?.parse()?,
        remote_mcp_registration: r
            .get::<_, Option<String>>(11)?
            .map(|v| v.parse())
            .transpose()?,
        idle_without_result_since_ms: r
            .get::<_, Option<String>>(12)?
            .map(|v| v.parse())
            .transpose()?,
        legacy_idle_result_fingerprint: match (
            r.get::<_, bool>(20)?,
            r.get::<_, Option<String>>(21)?,
        ) {
            (false, None) => crate::agent::LegacyIdleResultFingerprint::Absent,
            (true, None) => crate::agent::LegacyIdleResultFingerprint::Null,
            (true, Some(value)) => crate::agent::LegacyIdleResultFingerprint::Digest(value),
            (false, Some(_)) => {
                anyhow::bail!("Command {id}: absent legacy fingerprint has a stored digest")
            }
        },
        queued_prompt: sequence
            .zip(request)
            .map(|(s, r)| Ok::<_, anyhow::Error>((s.parse()?, r.parse()?)))
            .transpose()?,
        queued_input_prompt: input_request
            .zip(input_text)
            .map(|(r, t)| Ok::<_, anyhow::Error>((r.parse()?, t)))
            .transpose()?,
        input_prompt: r.get(17)?,
        inputs_cleaned: r.get(18)?,
        input_cleanup_after_ms: r.get::<_, String>(19)?.parse()?,
        runtime: None,
        input_batches: BTreeMap::new(),
    };
    let runtime = db
        .query_row(
            "SELECT daemon_id,stream_id,container_id,docker_socket,started_at,endpoint,workspace
        FROM agent_runtime_identities WHERE command_id=?1",
            [&id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get::<_, String>(1)?,
                    r.get(2)?,
                    r.get::<_, String>(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )
        .optional()?;
    if let Some((daemon_id, stream, container_id, socket, started_at, endpoint, workspace)) =
        runtime
    {
        a.runtime = Some(Identity {
            daemon_id,
            config: Config {
                stream_id: stream.parse()?,
                container_id,
                docker_socket: socket.into(),
            },
            started_at,
            endpoint,
            workspace,
        });
    }
    // One joined read, including deliberately empty batches; no per-batch query.
    let mut stmt = db.prepare(
        "SELECT b.batch_id,f.position,f.name,f.mime,f.data FROM agent_input_batches b
        LEFT JOIN agent_input_batch_files f ON f.command_id=b.command_id AND f.batch_id=b.batch_id
        WHERE b.command_id=?1 ORDER BY b.batch_id,f.position",
    )?;
    let mut rows = stmt.query([&id])?;
    while let Some(r) = rows.next()? {
        let name: String = r.get(0)?;
        let files = a.input_batches.entry(name).or_default();
        if let Some(position) = r.get::<_, Option<i64>>(1)? {
            ensure!(
                position == files.len() as i64,
                "Command {id}: input batch positions are inconsistent"
            );
            files.push(PromptFile {
                name: r.get(2)?,
                mime: r.get(3)?,
                data: r.get(4)?,
            });
        }
    }
    Ok(Some(a))
}
