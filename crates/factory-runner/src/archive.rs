use crate::{
    journal::{Journal, Record},
    Args,
};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_opencode::OpenCodeClient;
use factory_protocol::{client::FactoryClient, ReportArchive};
use serde::{Deserialize, Serialize};

pub(crate) fn adapter_failure(error: &anyhow::Error) -> bool {
    error.is::<factory_core::native_archive::AdapterError>()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Cursor {
    #[serde(default)]
    pub(crate) native_archived: bool,
    #[serde(default)]
    pub(crate) blobs: Vec<crate::archive_blobs::Pending>,
    #[serde(default)]
    pub(crate) supplement_scan_complete: bool,
    #[serde(default)]
    pub(crate) supplement_after: u64,
    #[serde(default)]
    pub(crate) retry_after_ms: u64,
    #[serde(default)]
    pub(crate) backfill_failures: u8,
    #[serde(default)]
    pub(crate) backfill_error: String,
    pub(crate) revision: u64,
    pub(crate) next: Option<String>,
    pub(crate) final_scan: bool,
    #[serde(default)]
    pub(crate) native_final_page_queued: bool,
    pub(crate) finished: bool,
    pub(crate) pending: Option<ArchiveBatch>,
}
/// Repair historical, already reported executions.
/// Existing final archives remain immutable; the normal outbox handles uncertain uploads.
pub(crate) fn backfill_candidate(journal: &Journal) -> Result<Option<Record>> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as u64;
    tokio::task::block_in_place(|| journal.archive_backfill(now))
}

pub(crate) async fn backfill(factory: &FactoryClient, journal: &Journal, args: &Args,
    registration: RegistrationId) -> Result<()> {
    if let Some(record) = backfill_candidate(journal)? {
        let claim = if factory_protocol::directs::is_chat(&record.command)
            || journal.has_conversation_archive(record.command.id)
            || factory_protocol::interactive::background_archive(&record.command) && record.archive.finished {
            journal.claim_archive(record.command.id)
        } else { journal.claim_command(&record.command) };
        let Some(_claim) = claim else { return Ok(()); };
        backfill_record(factory, journal, args, registration, record).await?;
    }
    Ok(())
}

pub(crate) async fn backfill_record(
    factory: &FactoryClient, journal: &Journal, args: &Args,
    registration: RegistrationId, mut record: Record,
) -> Result<()> {
    if record.inputs_purged { return Ok(()); }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as u64;
    if !record.reported || record.archive.retry_after_ms > now {
        return Ok(());
    }
    let outcome = match crate::setup::effective(args, &record.command) {
        Ok(effective) => match backfill_step(factory, journal, &mut record, &effective, registration).await {
            Ok(done) => archive_decision(journal, &mut record, &effective).await.map(|_| done),
            Err(error) => Err(error),
        },
        Err(error) => Err(error),
    };
    match outcome {
        Ok(_) => {
            record.archive.retry_after_ms = 0;
            record.archive.backfill_failures = 0;
            record.archive.backfill_error.clear();
        }
        Err(error) => {
            // A rejected page can still be in the in-memory outbox even though
            // its journal transaction rolled back. Retry from the last durable
            // cursor, not by saving that same rejected page a second time.
            record = tokio::task::block_in_place(||
                deferred_backfill(journal, record.command.id, now, &error))?;
            if record.archive.retry_after_ms==u64::MAX {
                println!("Archive imports stopped for {}: session deletion is prepared",record.command.id);
            } else {
                eprintln!("Archive backfill deferred for {}: {}",record.command.id,record.archive.backfill_error);
            }
        }
    }
    tokio::task::block_in_place(|| journal.save(&record))?;
    if record.archive.finished && record.archive.supplement_scan_complete
        && record.archive.blobs.iter().all(|blob| blob.offset == blob.file.bytes) {
        tokio::task::block_in_place(|| journal.remove_conversation_archive(record.command.id))?;
    }
    Ok(())
}

async fn backfill_step(factory: &FactoryClient, journal: &Journal, record: &mut Record,
    args: &Args, registration: RegistrationId) -> Result<bool> {
    if worker_session_lost(&record.result) {
        return step(factory, journal, record, args, registration).await;
    }
    if journal.has_conversation_archive(record.command.id) {
        return crate::conversation_archive::deliver(factory, journal, record, args, registration).await;
    }
    // Older Runners could close a turn with only a streaming prefix uploaded.
    // Repair the native tail before walking any history. The final-scan cursor
    // records that history has started, so this is not another polling loop.
    if !record.archive.finished && !record.archive.final_scan {
        publish_live_tail(factory, journal, record, args, registration).await?;
    }
    step(factory, journal, record, args, registration).await
}

fn deferred_backfill(journal: &Journal, id: CommandId, now: u64, error: &anyhow::Error) -> Result<Record> {
    let mut record = journal.record(id)?.context("Archive backfill command missing")?;
    if error.downcast_ref::<factory_protocol::client::ClientError>()
        .is_some_and(factory_protocol::client::ClientError::session_purging) {
        record.archive.retry_after_ms=u64::MAX;
        record.archive.backfill_error="Historical imports stopped: session deletion is prepared".into();
        journal.statistics_retire_command(id)?;
        return Ok(record);
    }
    record.archive.backfill_failures = record.archive.backfill_failures.saturating_add(1);
    record.archive.retry_after_ms =
        now.saturating_add(60_000u64 << record.archive.backfill_failures.min(5));
    record.archive.backfill_error = error.to_string().chars().take(240).collect();
    Ok(record)
}
/// Only one-shot, read-only controller runs are disposable. Worker and Reviewer
/// sessions remain available for follow-ups. Require both durable receipts before cleanup.
pub async fn archive_decision(journal: &Journal, record: &mut Record, args: &Args) -> Result<()> {
    if record.archive.native_archived
        || !record.reported
        || record.result.is_none()
        || !record.archive.finished
        || record.archive.blobs.iter().any(|b| b.offset < b.file.bytes)
        || !record.command.agent_spec.as_ref().is_some_and(|spec| {
            spec.read_only
                && matches!(
                    spec.role.as_str(),
                    "orchestrator" | "orchestrator-question" | "orchestrator-memory" | "supervisor" | "memorizer"
                )
        })
    {
        return Ok(());
    }
    let execution = record.agent.as_ref().context("Decision execution missing")?;
    let client = OpenCodeClient::from_registration(
        args.opencode_registration.as_ref().context("Decision registration missing")?,
    )?;
    ensure!(execution.endpoint == client.endpoint(), "Decision endpoint changed");
    let id = record.command.session_id();
    if let Some(session) = client.session(&id).await? {
        ensure!(
            session["id"] == id
                && session["metadata"]["factory_command"] == record.command.session_root().to_string()
                && execution.matches_session_directory(&record.command, &session),
            "Decision session identity changed"
        );
        ensure!(!client.active(&id).await?, "Decision session still active");
        for kind in ["inbox", "form", "permission"] {
            ensure!(
                client.session_items(&id, kind).await?.as_array().is_some_and(|v| v.is_empty()),
                "Decision session has pending input"
            );
        }
        if session["time"]["archived"].as_u64().is_none_or(|v| v == 0) {
            client.archive_session(&id).await?;
        }
        ensure!(
            client.session(&id).await?
                .is_some_and(|s| s["time"]["archived"].as_u64().is_some_and(|v| v > 0)),
            "Decision session archive state not confirmed"
        );
    }
    record.archive.native_archived = true;
    tokio::task::block_in_place(|| journal.save(record))?;
    Ok(())
}
/// Interactive sessions need the latest prompt and response even when the
/// session already has a long history (including follow-ups during an Intent).
pub(crate) fn streams_live_output(command: &RunnerCommand) -> bool {
    is_implementer(command) || command.agent_spec.as_ref()
        .is_some_and(|spec| factory_protocol::directs::is_manual_role(&spec.role))
}

/// Every execution must flush its authoritative final native message through
/// the same stream before closing, independently of background history.
pub(crate) fn terminal_live_output(command: &RunnerCommand, phase: AgentPhase) -> bool {
    matches!(phase,AgentPhase::Succeeded|AgentPhase::Failed)
        && command.kind == CommandKind::RunAgent
}

/// One bounded page per step. A terminal result is held until the final traversal has been uploaded.
pub async fn step(
    factory: &FactoryClient,
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    registration: RegistrationId,
) -> Result<bool> {
    step_with_live_output(factory, journal, record, args, registration, None).await
}

pub(crate) async fn step_with_live_output(
    factory: &FactoryClient,
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    registration: RegistrationId,
    live: Option<&factory_opencode::LiveOutput>,
) -> Result<bool> {
    step_native(factory, journal, record, args, registration, live, false).await
}

async fn step_native(
    factory: &FactoryClient,
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    registration: RegistrationId,
    live: Option<&factory_opencode::LiveOutput>,
    terminal_tail: bool,
) -> Result<bool> {
    if record.inputs_purged { return Ok(true); }
    if record.command.kind != CommandKind::RunAgent || record.agent.is_none() {
        return Ok(true);
    }
    if worker_session_lost(&record.result) {
        // Deliver only what was already captured before the loss. Do not fetch
        // the absent native source or invent a final-scan receipt.
        if record.archive.pending.is_some() {
            upload(factory, journal, record, registration).await?;
        }
        return crate::archive_blobs::step(factory, journal, record, registration).await;
    }
    if !record.agent.as_ref().unwrap().prompt_attempted {
        // A terminal pre-send failure has no native messages for this command.
        // Still persist and acknowledge an empty final archive: both Factory's
        // deferred turn queue and the next Runner turn require that receipt.
        // Never scan/replay the shared session's older messages as this turn.
        if record.result.is_none() { return Ok(true); }
        ensure!(record.archive.blobs.is_empty(), "Unsent execution has unexpected archive blobs");
        if !record.archive.finished {
            if record.archive.pending.is_none() {
                record.archive.pending = Some(ArchiveBatch {
                    session_id: record.command.session_id(),
                    revision: record.archive.revision.checked_add(1).context("Archive revision exhausted")?,
                    captured_unix_ms: std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)?.as_millis() as u64,
                    final_scan_complete: true,
                    messages: vec![],
                });
                tokio::task::block_in_place(|| journal.save(record))?;
            }
            ensure!(record.archive.pending.as_ref().is_some_and(|batch|
                batch.final_scan_complete && batch.messages.is_empty()),
                "Unsent execution has an unexpected archive outbox");
            upload(factory, journal, record, registration).await?;
        }
        record.archive.supplement_scan_complete = true;
        tokio::task::block_in_place(|| journal.save(record))?;
        return Ok(true);
    }
    if record.archive.finished {
        // Supplemental reconstruction is idle work after the result is reported.
        // It reads Factory's immutable archive, so OpenCode may already be gone.
        if record.reported && !record.archive.supplement_scan_complete {
            let page = factory
                .runner_archive(
                    record.command.runner_id,
                    registration,
                    record.command.id,
                    record.command.ownership_epoch,
                    record.archive.supplement_after,
                    record.archive.revision,
                )
                .await?;
            if page.entries.is_empty() {
                record.archive.supplement_scan_complete = true;
            } else {
                ensure!(
                    page.next_after > record.archive.supplement_after,
                    "Archive source cursor did not advance"
                );
                let messages = page
                    .entries
                    .into_iter()
                    .map(|e| e.message)
                    .collect::<Vec<_>>();
                let revision = record.archive.revision;
                tokio::task::block_in_place(|| {
                    crate::archive_blobs::capture(record, args, &messages, revision)
                })?;
                record.archive.supplement_after = page.next_after;
            }
            tokio::task::block_in_place(|| journal.save(record))?;
        }
        return crate::archive_blobs::step(factory, journal, record, registration).await;
    }
    if record.archive.pending.is_some() {
        upload(factory, journal, record, registration).await?;
        return Ok(record.archive.finished
            && record
                .archive
                .blobs
                .iter()
                .all(|b| b.offset == b.file.bytes));
    }
    let final_result = record.result.is_some();
    let live_sample = terminal_tail || !final_result && streams_live_output(&record.command);
    if !live_sample && !crate::archive_blobs::step(factory, journal, record, registration).await? {
        return Ok(false);
    }
    if final_result && !terminal_tail && !record.archive.final_scan {
        record.archive.final_scan = true;
        record.archive.next = None;
        tokio::task::block_in_place(|| journal.save(record))?;
    }
    if record.archive.native_final_page_queued {
        let notice = record.publication_notice.as_ref().context("Publication archive notice missing")?;
        let batch = ArchiveBatch {
            session_id: record.command.session_id(),
            revision: record.archive.revision.checked_add(1).context("Archive revision exhausted")?,
            captured_unix_ms: notice.unix_ms,
            final_scan_complete: true,
            messages: vec![publication_message(record.command.id, notice)],
        };
        record.archive.pending = Some(batch);
        tokio::task::block_in_place(|| journal.save(record))?;
        upload(factory, journal, record, registration).await?;
        return Ok(true);
    }
    let execution = record.agent.as_ref().context("Archive execution missing")?;
    let client = OpenCodeClient::from_registration(
        args.opencode_registration
            .as_ref()
            .context("Archive registration missing")?,
    )?;
    ensure!(
        execution.endpoint == client.endpoint(),
        "Archive endpoint changed"
    );
    let session_id = record.command.session_id();
    let session = client
        .session(&session_id)
        .await?
        .context("Archive session missing")?;
    ensure!(
        session["id"] == session_id
            && session["metadata"]["factory_command"] == record.command.session_root().to_string()
            && execution.matches_session_directory(&record.command, &session),
        "Archive session identity changed"
    );
    let (mut messages, next) = if live_sample {
        // Sample the newest messages and tool states now. The final scan
        // walks from the beginning without ephemeral event overlays.
        let messages = if let Some(live) = live { live.page(&client, &session_id).await? }
            else { client.live_archive_page(&session_id).await? };
        (messages, None)
    } else {
        client.archive_page(&session_id, record.archive.next.as_deref()).await?
    };
    // This archive type is reserved for facts reported by the runner, not text
    // or metadata supplied by a model, tool, or native Session client.
    messages.retain(|message| message["type"] != PUBLICATION_ARCHIVE_TYPE);
    tokio::task::block_in_place(|| {
        crate::archive_files::capture(&mut messages, &execution.workspace.path)
    })?;
    let revision = record
        .archive
        .revision
        .checked_add(1)
        .context("Archive revision exhausted")?;
    let captured_unix_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as u64;
    // Supplemental attachment transfers must not hold up text and tools.
    // Every attachment is still captured by the full final scan.
    if !live_sample {
        tokio::task::block_in_place(|| {
            crate::archive_blobs::capture(record, args, &messages, revision)
        })?;
    }
    let native_final_page = record.archive.final_scan && next.is_none();
    if native_final_page {
        archive_children(factory, &client, record, args, registration, false,Some(journal)).await?;
    }
    record.archive.native_final_page_queued = native_final_page && record.publication_notice.is_some();
    let batch = ArchiveBatch {
        session_id,
        revision,
        captured_unix_ms,
        final_scan_complete: native_final_page && !record.archive.native_final_page_queued,
        messages,
    };
    record.archive.next = next;
    record.archive.pending = Some(batch);
    tokio::task::block_in_place(|| journal.save(record))?;
    upload(factory, journal, record, registration).await?;
    Ok((record.archive.finished
        && record
            .archive
            .blobs
            .iter()
            .all(|b| b.offset == b.file.bytes))
        || !final_result)
}

/// Publish the native tail before Git snapshots and result packaging. Replay an
/// older pending batch first, but still sample the completed answer in this pass.
pub(crate) async fn publish_live_tail(
    factory: &FactoryClient, journal: &Journal, record: &mut Record,
    args: &Args, registration: RegistrationId,
) -> Result<()> {
    ensure!(record.command.kind == CommandKind::RunAgent,
        "Native tail requires an agent execution");
    if record.archive.pending.is_some() {
        step(factory, journal, record, args, registration).await?;
    }
    step_native(factory, journal, record, args, registration, None, true).await?;
    Ok(())
}

async fn require_idle(client: &OpenCodeClient, id: &str) -> Result<()> {
    ensure!(!client.active(id).await?, "Native session still active");
    for kind in ["inbox", "form", "permission"] {
        ensure!(client.session_items(id, kind).await?.as_array().is_some_and(Vec::is_empty),
            "Native session has pending input");
    }
    Ok(())
}

pub(crate) async fn verify_native_idle(client: &OpenCodeClient, record: &Record) -> Result<bool> {
    let id = record.command.session_id();
    let Some(session) = client.session(&id).await? else { return Ok(false); };
    let execution = record.agent.as_ref().context("Archive execution missing")?;
    ensure!(session["id"] == id && session["metadata"]["factory_command"] == record.command.session_root().to_string()
        && execution.matches_session_directory(&record.command, &session), "Native session identity changed");
    require_idle(client,&id).await?;
    Ok(true)
}

pub(crate) async fn delete_final_children(factory: &FactoryClient, client: &OpenCodeClient, journal:&Journal,record: &Record,
    args: &Args, registration: RegistrationId) -> Result<()> {
    ensure!(record.reported && record.result.is_some() && record.archive.finished
        && record.archive.blobs.iter().all(|b|b.offset==b.file.bytes),"No final archive and result receipt");
    if !verify_native_idle(client,record).await? { return Ok(()); }
    // Archive and then independently verify the complete current tree before
    // any cascading delete. A retry sees only the children still present.
    archive_children(factory,client,record,args,registration,false,None).await?;
    let children=archive_children(factory,client,record,args,registration,true,Some(journal)).await?;
    for child in children.into_iter().rev() {
        require_idle(client,&record.command.session_id()).await?;
        require_idle(client,&child).await?;
        client.ensure_no_session_children(&child).await?;
        client.delete_session(&child).await?;
    }
    client.ensure_no_session_children(&record.command.session_id()).await
}

async fn archive_children(factory: &FactoryClient, client: &OpenCodeClient, record: &Record, args: &Args,
    registration: RegistrationId, verify_only: bool,journal:Option<&Journal>) -> Result<Vec<String>> {
    use factory_protocol::subagents::{SubagentScanPage, Subagent};
    let command=&record.command;
    let root=command.session_id();
    if let Some(journal)=journal {
        journal.statistics_enqueue_source(command,&root,None)?;
    }
    // Depth-first pagination holds only the current page per parent. A retry
    // can restart the scan: complete children and identical messages are idempotent.
    let mut stack = vec![(root.to_owned(), None, Vec::new(), false)];
    let mut visited = std::collections::HashSet::from([root.clone()]);
    let mut ordered=Vec::new();
    while let Some((parent, cursor, mut children, fetched)) = stack.pop() {
        if let Some(child) = children.pop() {
            let child: serde_json::Value = child;
            let id = child["id"].as_str().context("Child session identity missing")?.to_owned();
            ensure!(visited.insert(id.clone()), "Repeated child session identity");
            stack.push((parent.clone(),cursor,children,true));
            if verify_only { require_idle(client,&id).await?; }
            else { ensure!(!client.active(&id).await?, "Subagent still active; final archive deferred"); }
            ordered.push(id.clone());
            if let Some(journal)=journal {
                journal.statistics_enqueue_source(command,&id,Some(&parent))?;
            }
            let title = child["title"].as_str().unwrap_or(&id).chars().take(400).collect::<String>();
            let child=Subagent {session_id:id.clone(), parent_session_id:parent, title, complete:false};
            let mut messages_cursor = None;
            let mut count=0;
            loop {
                let (messages,next) = client.archive_page(&id,messages_cursor.as_deref()).await?;
                count+=messages.len() as u64;
                let missing = factory.scan_subagent(command,registration,&SubagentScanPage {
                    ownership_epoch: command.ownership_epoch, child:child.clone(), messages, message_count:None, verify_only,
                }).await?;
                for file in missing {
                    if let Err(error)=crate::subagent_files::capture(factory,record,args,registration,&id,file).await {
                        eprintln!("Subagent attachment not archived for {}: {error:#}",command.id);
                    }
                }
                if next.is_none() { break; }
                messages_cursor = next;
            }
            factory.scan_subagent(command,registration,&SubagentScanPage {
                ownership_epoch:command.ownership_epoch,child,messages:vec![],message_count:Some(count),verify_only,
            }).await?;
            stack.push((id,None,Vec::new(),false));
        } else if !fetched || cursor.is_some() {
            let (mut children,next) = client.session_children(&parent,cursor.as_deref()).await?;
            children.reverse();
            stack.push((parent,next,children,true));
        }
    }
    Ok(ordered)
}

pub(crate) fn publication_message(command: CommandId, notice: &PublicationNotice) -> serde_json::Value {
    serde_json::json!({
        "id": format!("factory_publication_{command}"),
        "type": PUBLICATION_ARCHIVE_TYPE,
        "time": { "created": notice.unix_ms },
        "publication": notice,
    })
}
pub(crate) async fn upload(
    factory: &FactoryClient,
    journal: &Journal,
    record: &mut Record,
    registration: RegistrationId,
) -> Result<()> {
    let batch = record
        .archive
        .pending
        .as_ref()
        .context("Missing archive outbox")?
        .clone();
    let status = factory
        .report_archive(
            record.command.runner_id,
            registration,
            record.command.id,
            &ReportArchive {
                ownership_epoch: record.command.ownership_epoch,
                batch: batch.clone(),
            },
        )
        .await?;
    ensure!(
        status.revision == batch.revision
            && status.session_id == batch.session_id
            && status.final_scan_complete == batch.final_scan_complete,
        "Archive confirmation differs"
    );
    record.archive.revision = batch.revision;
    record.archive.finished = batch.final_scan_complete;
    record.archive.pending = None;
    tokio::task::block_in_place(|| journal.save(record))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        extract::State,
        http::StatusCode,
        response::{IntoResponse, Response},
        routing::put,
        Json, Router,
    };
    use std::sync::{Arc, Mutex};
    #[test]
    fn prepared_session_deletion_retires_imports_durably_without_acknowledging_deletion() {
        let dir=tempfile::tempdir().unwrap();
        let path=dir.path().join("journal");
        let runner=RunnerId::new();
        let journal=Journal::open(&path,"http://test",runner).unwrap();
        let command:RunnerCommand=serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
        })).unwrap();
        journal.receive(command.clone()).unwrap();
        let root=command.session_id();
        journal.statistics_flushed(&command,&root,None,17).unwrap();
        journal.statistics_flushed(&command,"child-session",Some(&root),9).unwrap();
        journal.statistics_import_blocked("child-session",RegistrationId::new(),"older rejection").unwrap();
        let error:anyhow::Error=factory_protocol::client::ClientError::Http {
            status:StatusCode::CONFLICT,code:Some(factory_protocol::ErrorCode::SessionPurging),
            current_revision:None,detail:None,
        }.into();
        let retired=deferred_backfill(&journal,command.id,100,&error).unwrap();
        assert_eq!(retired.archive.retry_after_ms,u64::MAX);
        assert!(!retired.archive.finished);
        assert!(!retired.inputs_purged,"An import fence is not a local deletion receipt");
        journal.save(&retired).unwrap();
        assert!(journal.statistics_session(u64::MAX-1).unwrap().is_none());
        drop(journal);
        let journal=Journal::open(&path,"http://test",runner).unwrap();
        let saved=journal.record(command.id).unwrap().unwrap();
        assert_eq!(saved.archive.retry_after_ms,u64::MAX);
        assert!(!saved.inputs_purged);
        assert!(journal.statistics_session(u64::MAX-1).unwrap().is_none());
        assert_eq!(journal.statistics_cursor(&root).unwrap(),17);
        assert_eq!(journal.statistics_cursor("child-session").unwrap(),9);
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn decision_cleanup_requires_receipts_idle_identity_and_survives_restart() {
        use axum::{extract::Path, routing::get};
        use clap::Parser;
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let runner = RunnerId::new();
        let id = CommandId::new();
        let session_id = agent_session_id(id);
        let active = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let updates = Arc::new(Mutex::new(Vec::new()));
        let active_state = active.clone();
        let active_id = session_id.clone();
        let seen = updates.clone();
        let observed_updates = updates.clone();
        let router = Router::new()
            .route("/api/session/active", get(move || {
                let active = active_state.clone();
                let id = active_id.clone();
                async move {
                    Json(json!({"data":if active.load(std::sync::atomic::Ordering::SeqCst) {json!({id:{}})} else {json!({})}}))
                }
            }))
            .route("/api/session/{id}", get(move |Path(sid): Path<String>| {
                let updates = observed_updates.clone();
                async move {
                Json(json!({"data":{"id":sid,"metadata":{"factory_command":id.to_string()},"location":{"directory":"/work"},"time":{"archived":if updates.lock().unwrap().is_empty(){0}else{42}}}}))
                }
            }).patch(move |Json(body): Json<serde_json::Value>| {
                let seen = seen.clone();
                async move {
                    seen.lock().unwrap().push(body);
                    StatusCode::NO_CONTENT
                }
            }))
            .route("/api/session/{id}/{kind}", get(|| async { Json(json!({"data":[]})) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let registration = dir.path().join("service.json");
        std::fs::write(&registration, json!({"url":endpoint,"password":"test"}).to_string()).unwrap();
        let args = Args::try_parse_from([
            "factory-runner", "--server", "http://127.0.0.1:1",
            "--id", &runner.to_string(), "--name", "test",
            "--opencode-registration", registration.to_str().unwrap(),
        ]).unwrap();
        let path = dir.path().join("journal");
        let journal = Journal::open(&path, "http://127.0.0.1:1", runner).unwrap();
        let command: RunnerCommand = serde_json::from_value(json!({
            "id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
            "kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"prompt":"Extract observations","profile":ExecutionProfile::default(),"read_only":true,"role":"memorizer"}
        })).unwrap();
        let mut record = journal.receive(command).unwrap();
        record.agent = Some(serde_json::from_value(json!({
            "workspace":{"path":"/work","branch":"main","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"session_attempted":true,"prompt_attempted":true
        })).unwrap());
        record.result = Some(CommandOutput::Agent {agent: AgentProgress {
            session_id, message_id:agent_message_id(id), phase:AgentPhase::Succeeded, summary:"new".into(),
        }});
        // No archive or result receipt: do not contact or mutate OpenCode.
        archive_decision(&journal, &mut record, &args).await.unwrap();
        record.archive.finished = true;
        archive_decision(&journal, &mut record, &args).await.unwrap();
        record.reported = true;
        record.agent.as_mut().unwrap().workspace.path = "/other".into();
        assert!(archive_decision(&journal, &mut record, &args).await.is_err());
        record.agent.as_mut().unwrap().workspace.path = "/work".into();
        assert!(archive_decision(&journal, &mut record, &args).await.is_err());
        assert!(updates.lock().unwrap().is_empty());
        active.store(false, std::sync::atomic::Ordering::SeqCst);
        // Workers and Reviewers are reusable and must not be archived.
        record.command.agent_spec.as_mut().unwrap().read_only = false;
        archive_decision(&journal, &mut record, &args).await.unwrap();
        assert!(updates.lock().unwrap().is_empty());
        record.command.agent_spec.as_mut().unwrap().read_only = true;
        record.command.agent_spec.as_mut().unwrap().role = "reviewer".into();
        archive_decision(&journal, &mut record, &args).await.unwrap();
        assert!(updates.lock().unwrap().is_empty());
        record.command.agent_spec.as_mut().unwrap().role = "memorizer".into();
        record.archive.supplement_scan_complete = true;
        journal.save(&record).unwrap();
        assert!(journal.archive_backfill(0).unwrap().is_some(), "Historical decisions must be selected");
        archive_decision(&journal, &mut record, &args).await.unwrap();
        drop(journal);
        let journal = Journal::open(&path, "http://127.0.0.1:1", runner).unwrap();
        let mut record = journal.record(id).unwrap().unwrap();
        // Simulate losing the local receipt after the native PATCH succeeded.
        record.archive.native_archived = false;
        archive_decision(&journal, &mut record, &args).await.unwrap();
        archive_decision(&journal, &mut record, &args).await.unwrap();
        assert!(record.archive.native_archived);
        assert!(journal.archive_backfill(u64::MAX).unwrap().is_none());
        assert_eq!(*updates.lock().unwrap(), vec![json!({"archived":true})]);
        server.abort();
    }
    async fn receive(
        State(seen): State<Arc<Mutex<Vec<ReportArchive>>>>,
        Json(body): Json<ReportArchive>,
    ) -> Response {
        let mut seen = seen.lock().unwrap();
        seen.push(body.clone());
        if seen.len() == 1 {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        Json(ArchiveStatus {
            session_id: body.batch.session_id,
            revision: body.batch.revision,
            captured_unix_ms: body.batch.captured_unix_ms,
            final_scan_complete: body.batch.final_scan_complete,
        })
        .into_response()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn completed_interactive_tail_replays_pending_batch_before_snapshot_and_result() {
        completed_tail(false).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn reported_partial_answers_are_repaired_before_background_history_and_after_restart() {
        completed_tail(true).await;
    }

    async fn completed_tail(reported: bool) {
        use axum::routing::get;
        use clap::Parser;
        use serde_json::json;
        for (role,manual_turn) in [
            (factory_protocol::directs::ROLE,false),
            ("",true),
            ("implementer",true),
            (factory_protocol::releases::AGENT_ROLE,false),
            ("reviewer",false),
            ("orchestrator",false),
            ("supervisor",false),
            ("memorizer",false),
        ] {
        let runner = RunnerId::new();
        let id = CommandId::new();
        let answer = json!({"id":"reply","type":"assistant","finish":"stop",
            "time":{"created":1,"completed":2},
            "content":[{"type":"text","text":"Die Gesamtmigration bleibt unvollständig: Sieben Java-Produktionsdateien fehlen noch."}]});
        let native_answer = answer.clone();
        let seen = Arc::new(Mutex::new(Vec::<ReportArchive>::new()));
        let router = Router::new()
            .route("/api/session/{sid}", get(move |axum::extract::Path(sid): axum::extract::Path<String>| async move {
                Json(json!({"data":{"id":sid,"metadata":{"factory_command":id},"location":{"directory":"/work"}}}))
            }))
            .route("/api/session/{sid}/message", get(move |axum::extract::Query(query): axum::extract::Query<std::collections::BTreeMap<String,String>>| {
                let answer = native_answer.clone();
                async move {
                    if reported && query.get("order").map(String::as_str) == Some("asc") {
                        // History may be unavailable; the completed answer must
                        // already be delivered independently of that failure.
                        return StatusCode::SERVICE_UNAVAILABLE.into_response();
                    }
                     Json(json!({"data":[answer],"positions":{"reply":49},"cursor":{"next":null}})).into_response()
                }
            }))
            .route("/v1/runners/{runner}/commands/{id}/archive", put(receive))
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = FactoryClient::new(&endpoint, "test-archive-token-0123456789abcdef").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let service = dir.path().join("service.json");
        std::fs::write(&service, json!({"url":endpoint,"password":"test"}).to_string()).unwrap();
        let args = Args::try_parse_from(["factory-runner", "--id", &runner.to_string(), "--name", "test",
            "--opencode-registration", service.to_str().unwrap()]).unwrap();
        let journal = Journal::open(&dir.path().join("journal"), &endpoint, runner).unwrap();
        let mut record = journal.receive(serde_json::from_value(json!({
            "id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
            "kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"prompt":"Continue the migration","profile":ExecutionProfile::default(),"role":role,"manual_turn":manual_turn}
        })).unwrap()).unwrap();
        record.agent = Some(serde_json::from_value(json!({
            "workspace":{"path":"/work","branch":"main","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"session_attempted":true,"prompt_attempted":true
        })).unwrap());
        let pending = ArchiveBatch {
            session_id: record.command.session_id(), revision: 1, captured_unix_ms: 1,
            final_scan_complete: false,
            messages: vec![json!({"id":"reply","type":"assistant",
                "content":[{"type":"text","text":"Die Gesamtmigration bleibt unvollständig: Sieben Java-"}]})],
        };
        record.archive.pending = Some(pending.clone());
        if reported {
            record.result = Some(CommandOutput::Agent { agent: AgentProgress {
                session_id:record.command.session_id(), message_id:agent_message_id(id),
                phase:AgentPhase::Succeeded, summary:"Old completed turn".into(),
            }});
            record.reported = true;
        }
        journal.save(&record).unwrap();
        let registration = RegistrationId::new();
        assert!(terminal_live_output(&record.command,AgentPhase::Succeeded),
            "Every role closes its stream with the completed answer: {role}");
        assert!(terminal_live_output(&record.command,AgentPhase::Failed));
        assert!(!terminal_live_output(&record.command,AgentPhase::Running));
        // Failed transport preserves the durable outbox. The next attempt
        // replays it and publishes the completed native answer in one pass.
        if reported {
            assert!(backfill_step(&client, &journal, &mut record, &args, registration).await.is_err());
        } else {
            assert!(publish_live_tail(&client, &journal, &mut record, &args, registration).await.is_err());
        }
        assert_eq!(record.archive.pending.as_ref(), Some(&pending));
        record = journal.record(id).unwrap().unwrap();
        if reported {
            assert!(backfill_step(&client, &journal, &mut record, &args, registration).await.is_err());
            record = journal.record(id).unwrap().unwrap();
            assert!(backfill_step(&client, &journal, &mut record, &args, registration).await.is_err());
            assert!(record.reported);
        } else {
            publish_live_tail(&client, &journal, &mut record, &args, registration).await.unwrap();
        }
        assert_eq!(record.result.is_some(), reported);
        assert!(!record.archive.finished);
        assert_eq!(record.archive.final_scan, reported);
        assert!(record.archive.pending.is_none());
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 3);
        assert_eq!(seen[0].batch, pending);
        assert_eq!(seen[1].batch, pending);
        let mut answer=answer;
        factory_core::conversation_order::wrap(&mut answer,49);
        assert_eq!(seen[2].batch.messages, vec![answer]);
        assert_eq!(seen[2].batch.revision, 2);
        assert!(!seen[2].batch.final_scan_complete);
        server.abort();
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn implementer_archives_latest_prompt_and_partial_reply_before_turn_finishes() {
        use axum::{extract::Query, routing::get};
        use clap::Parser;
        use serde_json::json;
        use std::collections::BTreeMap;

        let runner = RunnerId::new();
        let id = CommandId::new();
        let prompt_id = factory_protocol::queued_prompt_message_id(RequestId::new());
        let old = json!({"id":"msg_old","type":"user","text":"Old prompt"});
        let prompt = json!({"id":prompt_id,"type":"user","text":"Follow-up"});
        let partial = json!({"id":"msg_reply","type":"assistant","content":[{"type":"text","text":"Partial"}]});
        let complete = json!({"id":"msg_reply","type":"assistant","content":[{"type":"text","text":"Partial and final"}]});
        let native_messages = (old.clone(), prompt.clone(), partial.clone(), complete.clone());
        let seen = Arc::new(Mutex::new(Vec::<ReportArchive>::new()));
        let router = Router::new()
            .route("/api/session", get(|| async { Json(json!({"data":[],"cursor":{"next":null}})) }))
            .route("/api/session/{sid}", get(move |axum::extract::Path(sid): axum::extract::Path<String>| async move {
                Json(json!({"data":{"id":sid,"metadata":{"factory_command":id},"location":{"directory":"/work"}}}))
            }))
            .route("/api/session/{sid}/message", get(move |Query(query): Query<BTreeMap<String,String>>| {
                 let (old, prompt, partial, complete) = native_messages.clone();
                 async move {
                     let prompt_id=prompt["id"].as_str().unwrap().to_owned();
                     match (query.get("order").map(String::as_str), query.get("cursor").map(String::as_str)) {
                         (Some("desc"), None) => Json(json!({"data":[partial,prompt],"positions":{"msg_reply":49,prompt_id:47},"cursor":{"next":"older"}})),
                         (Some("asc"), None) => Json(json!({"data":[old],"positions":{"msg_old":0},"cursor":{"next":"newer"}})),
                         (None, Some("newer")) => Json(json!({"data":[prompt,complete],"positions":{prompt_id:47,"msg_reply":49},"cursor":{"next":null}})),
                        _ => panic!("Unexpected archive query: {query:?}"),
                    }
                }
            }))
            .route("/v1/runners/{runner}/commands/{id}/archive", put(
                |State(seen): State<Arc<Mutex<Vec<ReportArchive>>>>, Json(body): Json<ReportArchive>| async move {
                    let batch = &body.batch;
                    let receipt = ArchiveStatus { session_id: batch.session_id.clone(), revision: batch.revision,
                        captured_unix_ms: batch.captured_unix_ms, final_scan_complete: batch.final_scan_complete };
                    seen.lock().unwrap().push(body);
                    Json(receipt)
                },
            ))
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = FactoryClient::new(&endpoint, "test-archive-token-0123456789abcdef").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let service = dir.path().join("service.json");
        std::fs::write(&service, json!({"url":endpoint,"password":"test"}).to_string()).unwrap();
        let args = Args::try_parse_from(["factory-runner", "--id", &runner.to_string(), "--name", "test",
            "--opencode-registration", service.to_str().unwrap()]).unwrap();
        let journal = Journal::open(&dir.path().join("journal"), &endpoint, runner).unwrap();
        let mut record = journal.receive(serde_json::from_value(json!({
            "id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
            "kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"prompt":"Implement the Intent","profile":ExecutionProfile::default(),"role":"implementer"}
        })).unwrap()).unwrap();
        record.agent = Some(serde_json::from_value(json!({
            "workspace":{"path":"/work","branch":"main","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"session_attempted":true,"prompt_attempted":true
        })).unwrap());
        record.archive.next = Some("stale-live-cursor".into());
        let (mut old,mut prompt,mut partial,mut complete)=(old,prompt,partial,complete);
        for (message,position) in [(&mut old,0),(&mut prompt,47),(&mut partial,49),(&mut complete,49)] {
            factory_core::conversation_order::wrap(message,position);
        }
        let registration = RegistrationId::new();
        assert!(step(&client, &journal, &mut record, &args, registration).await.unwrap());
        assert!(!record.archive.finished);
        assert!(record.archive.next.is_none());
        assert_eq!(seen.lock().unwrap()[0].batch.messages, vec![prompt.clone(), partial]);

        record.result = Some(CommandOutput::Agent { agent: AgentProgress {
            session_id: record.command.session_id(), message_id: agent_message_id(id),
            phase: AgentPhase::Succeeded, summary: "Done".into(),
        }});
        assert!(!step(&client, &journal, &mut record, &args, registration).await.unwrap());
        assert!(step(&client, &journal, &mut record, &args, registration).await.unwrap());
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 3);
        assert!(!seen[0].batch.final_scan_complete);
        assert_eq!(seen[1].batch.messages, vec![old]);
        assert_eq!(seen[2].batch.messages, vec![prompt, complete]);
        assert!(seen[2].batch.final_scan_complete);
        server.abort();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn publication_follows_full_native_page_and_survives_restart() {
        use axum::routing::get;
        use clap::Parser;
        use serde_json::json;
        let runner = RunnerId::new();
        let id = CommandId::new();
        let sid = agent_session_id(id);
        let session = sid.clone();
        let parent = sid.clone();
        let children = Arc::new(Mutex::new(Vec::<factory_protocol::subagents::SubagentScanPage>::new()));
        let child_receipts = children.clone();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = Router::new()
            .route("/api/session", get(move |axum::extract::Query(query): axum::extract::Query<std::collections::BTreeMap<String,String>>| {
                let parent = parent.clone();
                async move {
                    let data = match (query.get("parentID").map(String::as_str),query.get("cursor").map(String::as_str)) {
                        (Some(id), None) if id==parent => json!([{"id":"ses_child","parentID":parent,"title":"Child"}]),
                        (Some("ses_child"), None) => json!([{"id":"ses_nested","parentID":"ses_child","title":"Nested"}]),
                        _ => json!([]),
                    };
                    Json(json!({"data":data,"cursor":{"next":null}}))
                }
            }))
            .route("/api/session/active", get(|| async { Json(json!({"data":{}})) }))
            .route("/api/session/{id}", get(move || {
                let session = session.clone();
                async move { Json(json!({"data":{"id":session,"metadata":{"factory_command":id},"location":{"directory":"/work"}}})) }
            }))
            .route("/api/session/{id}/message", get(|axum::extract::Path(id): axum::extract::Path<String>| async move {
                let count = if id.starts_with("ses_factory_") {16} else {1};
                Json(json!({"data":(0..count).map(|i| json!({"id":format!("msg_{i}"),"type":"assistant","sessionID":id})).collect::<Vec<_>>(),
                    "positions":(0..count).map(|i|(format!("msg_{i}"),i)).collect::<std::collections::BTreeMap<_,_>>(),"cursor":{"next":null}}))
            }))
            .route("/v1/runners/{runner}/commands/{id}/subagent-scan", put(move |Json(body): Json<factory_protocol::subagents::SubagentScanPage>| {
                let receipts=child_receipts.clone();
                async move { receipts.lock().unwrap().push(body); Json(Vec::<factory_protocol::subagents::SubagentFileRef>::new()) }
            }))
            .route("/v1/runners/{runner}/commands/{id}/archive", put(receive))
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = FactoryClient::new(&endpoint, "test-archive-token-0123456789abcdef").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal");
        let service = dir.path().join("service.json");
        std::fs::write(&service, json!({"url":endpoint,"password":"test"}).to_string()).unwrap();
        let args = Args::try_parse_from(["factory-runner", "--id", &runner.to_string(), "--name", "test",
            "--opencode-registration", service.to_str().unwrap()]).unwrap();
        let journal = Journal::open(&path, &endpoint, runner).unwrap();
        let mut record = journal.receive(serde_json::from_value(json!({
            "id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
            "kind":"run_agent","state":"accepted","created_unix_ms":1
        })).unwrap()).unwrap();
        record.agent = Some(serde_json::from_value(json!({
            "workspace":{"path":"/work","branch":"main","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"session_attempted":true,"prompt_attempted":true
        })).unwrap());
        record.result = Some(CommandOutput::Agent { agent: AgentProgress {
            session_id: sid.clone(), message_id: agent_message_id(id), phase: AgentPhase::Succeeded, summary: "Done".into(),
        }});
        record.publication_notice = Some(PublicationNotice { unix_ms: 100, outcome: PublicationOutcome::Local });
        let registration = RegistrationId::new();
        assert!(step(&client, &journal, &mut record, &args, registration).await.is_err());
        drop(journal);
        let journal = Journal::open(&path, &endpoint, runner).unwrap();
        let mut record = journal.record(id).unwrap().unwrap();
        assert!(!step(&client, &journal, &mut record, &args, registration).await.unwrap());
        assert!(step(&client, &journal, &mut record, &args, registration).await.unwrap());
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 3);
        assert_eq!(seen[0].batch.messages, seen[1].batch.messages);
        assert_eq!(seen[1].batch.messages.len(), 16);
        assert!(!seen[1].batch.final_scan_complete);
        assert!(seen[2].batch.final_scan_complete);
        assert_eq!(seen[2].batch.messages, vec![publication_message(id, record.publication_notice.as_ref().unwrap())]);
        let children=children.lock().unwrap();
        assert_eq!(children.len(),4);
        assert_eq!(children[0].child.parent_session_id,sid);
        assert_eq!(children[2].child.parent_session_id,"ses_child");
        assert!(children.chunks_exact(2).all(|pages|pages[0].messages.len()==1 && pages[1].message_count==Some(1)));
        server.abort();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn native_child_deletion_requires_the_final_verified_receipt_and_is_retryable() {
        use axum::routing::get;
        use clap::Parser;
        use serde_json::json;
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        let runner=RunnerId::new();
        let id=CommandId::new();
        let child_exists=Arc::new(AtomicBool::new(true));
        let verify_allowed=Arc::new(AtomicBool::new(false));
        let listed=child_exists.clone();
        let lookup=child_exists.clone();
        let delete=child_exists.clone();
        let verify=verify_allowed.clone();
        let root=agent_session_id(id);
        let router=Router::new()
            .route("/api/session",get(move |axum::extract::Query(q):axum::extract::Query<std::collections::BTreeMap<String,String>>| {
                let listed=listed.clone(); let root=root.clone();
                async move { Json(json!({"data":if q.get("parentID")==Some(&root) && listed.load(SeqCst) {
                    json!([{"id":"ses_child","parentID":root}]) } else {json!([])},"cursor":{"next":null}})) }
            }))
            .route("/api/session/active",get(||async {Json(json!({"data":{}}))}))
            .route("/api/session/{sid}",get(move |axum::extract::Path(sid):axum::extract::Path<String>| {
                let lookup=lookup.clone();
                async move {
                    if sid=="ses_child" && !lookup.load(SeqCst) { return StatusCode::NOT_FOUND.into_response(); }
                    Json(json!({"data":{"id":sid,"metadata":{"factory_command":id},"location":{"directory":"/work"}}})).into_response()
                }
            }).delete(move || {let delete=delete.clone();async move { delete.store(false,SeqCst); Json(json!({"data":true})) }}))
            .route("/api/session/{sid}/inbox",get(||async {Json(json!({"data":[]}))}))
            .route("/api/session/{sid}/form",get(||async {Json(json!({"data":[]}))}))
            .route("/api/session/{sid}/permission",get(||async {Json(json!({"data":[]}))}))
            .route("/api/session/{sid}/message",get(||async {Json(json!({"data":[{"id":"msg_1"}],"positions":{"msg_1":0},"cursor":{"next":null}}))}))
            .route("/v1/runners/{runner}/commands/{id}/subagent-scan",put(move |Json(page):Json<factory_protocol::subagents::SubagentScanPage>| {
                let verify=verify.clone();
                async move {
                    if page.verify_only && page.message_count.is_some() && !verify.load(SeqCst) {
                        return StatusCode::CONFLICT.into_response();
                    }
                    Json(Vec::<factory_protocol::subagents::SubagentFileRef>::new()).into_response()
                }
            }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint=format!("http://{}",listener.local_addr().unwrap());
        let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
        let native=OpenCodeClient::from_credentials(endpoint.clone(),"mock-password".into()).unwrap();
        let factory=FactoryClient::new(&endpoint,"test-archive-token-0123456789abcdef").unwrap();
        let dir=tempfile::tempdir().unwrap();
        let journal=Journal::open(&dir.path().join("journal"),&endpoint,runner).unwrap();
        let mut record=journal.receive(serde_json::from_value(json!({
            "id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
            "kind":"run_agent","state":"succeeded","created_unix_ms":1
        })).unwrap()).unwrap();
        record.agent=Some(serde_json::from_value(json!({"workspace":{"path":"/work","branch":"main","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"session_attempted":true,"prompt_attempted":true})).unwrap());
        let args=Args::try_parse_from(["factory-runner","--id",&runner.to_string(),"--name","test"]).unwrap();
        let registration=RegistrationId::new();
        assert!(delete_final_children(&factory,&native,&journal,&record,&args,registration).await.is_err());
        record.reported=true;
        record.archive.finished=true;
        record.result=Some(CommandOutput::Agent {agent:AgentProgress {session_id:record.command.session_id(),
            message_id:agent_message_id(id),phase:AgentPhase::Succeeded,summary:"Done".into()}});
        assert!(delete_final_children(&factory,&native,&journal,&record,&args,registration).await.is_err());
        assert!(child_exists.load(SeqCst));
        verify_allowed.store(true,SeqCst);
        delete_final_children(&factory,&native,&journal,&record,&args,registration).await.unwrap();
        assert!(!child_exists.load(SeqCst));
        delete_final_children(&factory,&native,&journal,&record,&args,registration).await.unwrap();
        server.abort();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn unsent_terminal_turn_gets_an_empty_final_archive_and_retries_after_restart() {
        use clap::Parser;
        use serde_json::json;
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = Router::new()
            .route("/v1/runners/{runner}/commands/{id}/archive", put(receive))
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = FactoryClient::new(&endpoint, "test-archive-token-0123456789abcdef").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal");
        let runner = RunnerId::new();
        let id = CommandId::new();
        let args = Args::try_parse_from(["factory-runner", "--id", &runner.to_string(), "--name", "test"]).unwrap();
        let journal = Journal::open(&path, &endpoint, runner).unwrap();
        let command = serde_json::from_value(json!({
            "id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
            "kind":"run_agent","state":"accepted","created_unix_ms":1
        })).unwrap();
        let mut record = journal.receive(command).unwrap();
        record.agent = Some(serde_json::from_value(json!({
            "workspace":{"path":"/work","branch":"main","base_commit":"a".repeat(40)},
            "endpoint":"http://never-contacted","session_attempted":true,"prompt_attempted":false
        })).unwrap());
        let registration = RegistrationId::new();
        assert!(step(&client, &journal, &mut record, &args, registration).await.unwrap());
        assert!(!record.archive.finished, "An execution that may still send its prompt is not terminal");
        assert!(seen.lock().unwrap().is_empty());
        record.reported = true;
        record.result = Some(CommandOutput::Agent { agent: AgentProgress {
            session_id: record.command.session_id(), message_id: agent_message_id(id),
            phase: AgentPhase::Failed, summary: factory_protocol::releases::CONTINUATION_NOT_SENT.into(),
        }});
        let result = record.result.clone();
        journal.save(&record).unwrap();
        assert!(journal.archive_backfill(0).unwrap().is_some(), "Older unsent failures must be repairable");
        backfill(&client, &journal, &args, registration).await.unwrap();
        drop(journal);
        let journal = Journal::open(&path, &endpoint, runner).unwrap();
        let mut saved = journal.record(id).unwrap().unwrap();
        assert!(!saved.archive.finished, "Do not grant completion without the Factory receipt");
        assert!(saved.archive.pending.is_some());
        saved.archive.retry_after_ms = 0;
        journal.save(&saved).unwrap();
        backfill(&client, &journal, &args, registration).await.unwrap();
        let saved = journal.record(id).unwrap().unwrap();
        assert!(saved.archive.finished && saved.archive.supplement_scan_complete);
        assert_eq!(saved.result, result);
        assert!(!saved.agent.as_ref().unwrap().prompt_attempted);
        assert!(journal.archive_backfill(u64::MAX).unwrap().is_none());
        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].batch, requests[1].batch, "Replay the exact durable outbox after restart");
        assert!(requests[1].batch.final_scan_complete);
        assert!(requests[1].batch.messages.is_empty(), "Do not copy an older turn's transcript");
        drop(requests);
        let mut purged = saved;
        purged.inputs_purged = true;
        purged.archive.finished = false;
        purged.archive.supplement_scan_complete = false;
        journal.save(&purged).unwrap();
        assert!(journal.archive_backfill(u64::MAX).unwrap().is_none(), "Purged records must not starve repairable turns");
        server.abort();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn rejected_backfill_page_retries_from_durable_cursor_without_stopping_runner() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal");
        let runner = RunnerId::new();
        let id = CommandId::new();
        let journal = Journal::open(&path,"http://127.0.0.1:7432",runner).unwrap();
        let command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id":id,"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
        })).unwrap();
        let mut record = journal.receive(command).unwrap();
        record.archive.pending = Some(ArchiveBatch {
            session_id:record.command.session_id(),revision:1,captured_unix_ms:1,
            final_scan_complete:false,
            // A malformed native envelope still retries; arbitrary MCP input
            // fields are valid and must never trigger this recovery path.
            messages:vec![serde_json::json!({"id":"msg_bad","content":"not an array"})],
        });
        let error = journal.save(&record).unwrap_err();
        let retry = deferred_backfill(&journal,id,100,&error).unwrap();
        assert!(retry.archive.pending.is_none());
        assert!(!retry.archive.finished);
        assert_eq!(retry.archive.backfill_failures,1);
        assert_eq!(retry.archive.retry_after_ms,120_100);
        journal.save(&retry).unwrap();
        drop(journal);
        let journal = Journal::open(&path,"http://127.0.0.1:7432",runner).unwrap();
        let saved = journal.record(id).unwrap().unwrap();
        assert!(saved.archive.pending.is_none());
        assert_eq!(saved.archive.backfill_error,retry.archive.backfill_error);
        assert_eq!(saved.archive.retry_after_ms,120_100);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn historical_backfill_replays_outbox_after_restart_and_never_reexecutes_work() {
        use clap::Parser;
        let seen = Arc::new(Mutex::new(Vec::new()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new()
            .route("/v1/runners/{runner}/commands/{id}/archive", put(receive).get(|| async {Json(serde_json::json!({"status":null,"entries":[],"next_after":0,"termination":null}))}))
            .with_state(seen.clone());
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = FactoryClient::new(&endpoint, "test-archive-token-0123456789abcdef").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal");
        let runner = RunnerId::new();
        let id = CommandId::new();
        let command:RunnerCommand=serde_json::from_value(serde_json::json!({"id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1})).unwrap();
        let args = Args::try_parse_from([
            "factory-runner",
            "--id",
            &runner.to_string(),
            "--name",
            "test",
        ])
        .unwrap();
        let journal = Journal::open(&path, &endpoint, runner).unwrap();
        let mut record = journal.receive(command).unwrap();
        record.reported = true;
        record.result = Some(CommandOutput::Agent {
            agent: AgentProgress {
                session_id: record.command.session_id(),
                message_id: agent_message_id(id),
                phase: AgentPhase::Succeeded,
                summary: "original result".into(),
            },
        });
        record.agent=Some(serde_json::from_value(serde_json::json!({"workspace":{"path":"/work","branch":"main","base_commit":"a".repeat(40)},"endpoint":"http://never-contacted","session_attempted":true,"prompt_attempted":true})).unwrap());
        record.archive.pending = Some(ArchiveBatch {
            session_id: record.command.session_id(),
            revision: 1,
            captured_unix_ms: 42,
            final_scan_complete: true,
            messages: vec![serde_json::json!({"id":"msg_old","text":"historical content"})],
        });
        journal.save(&record).unwrap();
        let result = record.result.clone();
        backfill(&client, &journal, &args, RegistrationId::new())
            .await
            .unwrap();
        assert!(journal.archive_backfill(0).unwrap().is_none());
        drop(journal);
        let journal = Journal::open(&path, &endpoint, runner).unwrap();
        let mut saved = journal.record(id).unwrap().unwrap();
        assert_eq!(saved.archive.backfill_failures, 1);
        assert!(saved.archive.pending.is_some());
        saved.archive.retry_after_ms = 0;
        journal.save(&saved).unwrap();
        backfill(&client, &journal, &args, RegistrationId::new())
            .await
            .unwrap();
        let saved = journal.record(id).unwrap().unwrap();
        assert!(saved.archive.finished);
        assert_eq!(saved.result, result);
        assert!(saved.reported);
        backfill(&client, &journal, &args, RegistrationId::new())
            .await
            .unwrap();
        assert!(
            journal
                .record(id)
                .unwrap()
                .unwrap()
                .archive
                .supplement_scan_complete
        );
        assert!(journal.archive_backfill(u64::MAX).unwrap().is_none());
        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].batch, requests[1].batch);
        task.abort();
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn restart_replays_identical_archive_outbox_before_advancing() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new()
            .route("/v1/runners/{runner}/commands/{id}/archive", put(receive))
            .with_state(seen.clone());
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = FactoryClient::new(&endpoint, "test-archive-token-0123456789abcdef").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal");
        let runner = RunnerId::new();
        let command = RunnerCommand {
            intent_key: None,
            id: CommandId::new(),
            stream_id: StreamId::new(),
            runner_id: runner,
            ownership_epoch: 1,
            kind: CommandKind::RunAgent,
            state: CommandState::Accepted,
            result: None,
            created_unix_ms: 1,
            workspace_spec: None,
            agent_spec: None,
            agent_progress: None,
        };
        let journal = Journal::open(&path, &endpoint, runner).unwrap();
        let mut record = journal.receive(command.clone()).unwrap();
        record.archive.pending = Some(ArchiveBatch {
            session_id: agent_session_id(command.id),
            revision: 1,
            captured_unix_ms: 42,
            final_scan_complete: true,
            messages: vec![serde_json::json!({"id":"msg_test","text":"untruncated"})],
        });
        journal.save(&record).unwrap();
        assert!(
            upload(&client, &journal, &mut record, RegistrationId::new())
                .await
                .is_err()
        );
        drop(journal);
        let journal = Journal::open(&path, &endpoint, runner).unwrap();
        let mut record = journal.receive(command.clone()).unwrap();
        assert!(record.archive.pending.is_some());
        assert_eq!(record.archive.revision, 0);
        upload(&client, &journal, &mut record, RegistrationId::new())
            .await
            .unwrap();
        drop(journal);
        let journal = Journal::open(&path, &endpoint, runner).unwrap();
        let record = journal.receive(command).unwrap();
        assert!(record.archive.finished);
        assert!(record.archive.pending.is_none());
        assert_eq!(record.archive.revision, 1);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].batch, seen[1].batch);
        task.abort();
    }
}
