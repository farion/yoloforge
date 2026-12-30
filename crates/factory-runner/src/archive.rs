use crate::{
    journal::{Journal, Record},
    Args,
};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_opencode::OpenCodeClient;
use factory_protocol::{client::FactoryClient, ReportArchive};
use serde::{Deserialize, Serialize};

// Only successful live deliveries are reusable. A restart, lost receipt,
// different owner or intervening revision must send the sample again.
#[derive(Clone)]
pub(crate) struct LiveReceipts(moka::sync::Cache<CommandId,(u64,u64,[u8;32])>,
    moka::sync::Cache<(CommandId,u64),std::sync::Arc<conversation_order::BodyInventory>>);

impl Default for LiveReceipts {
    fn default()->Self {Self(moka::sync::Cache::new(1024),moka::sync::Cache::new(8))}
}

impl LiveReceipts {
    pub(crate) async fn inventory(&self,factory:&FactoryClient,command:&RunnerCommand,registration:RegistrationId)
        ->Result<std::sync::Arc<conversation_order::BodyInventory>> {
        let key=(command.id,command.ownership_epoch);
        if let Some(hit)=self.1.get(&key) {return Ok(hit);}
        let known=std::sync::Arc::new(factory.archive_inventory(command,registration).await?);
        self.1.insert(key,known.clone());
        Ok(known)
    }
    pub(crate) fn pending(&self,id:CommandId,epoch:u64,revision:u64,messages:&(impl Serialize+?Sized))->Result<Option<[u8;32]>> {
        use sha2::{Digest,Sha256};
        let mut hash=Sha256::new();
        serde_json::to_writer(&mut hash,messages)?;
        let digest=hash.finalize().into();
        Ok((self.0.get(&id)!=Some((epoch,revision,digest))).then_some(digest))
    }

    pub(crate) fn confirm(&self,id:CommandId,epoch:u64,revision:u64,digest:[u8;32]) {
        self.0.insert(id,(epoch,revision,digest));
    }
}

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
    registration: RegistrationId) -> Result<crate::maintenance_queues::Step> {
    use crate::maintenance_queues::Step;
    if let Some(record) = backfill_candidate(journal)? {
        let claim = if factory_protocol::directs::is_chat(&record.command)
            || journal.has_conversation_archive(record.command.id)
            || factory_protocol::interactive::background_archive(&record.command) && record.archive.finished {
            journal.claim_archive(record.command.id)
        } else { journal.claim_command(&record.command) };
        let Some(_claim) = claim else { return Ok(Step::Busy); };
        backfill_record(factory, journal, args, registration, record).await?;
        return Ok(Step::Completed);
    }
    Ok(Step::Empty)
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

/// A continuation already owns an existing native session, even while its next
/// prompt waits for the predecessor. Observing that session must not fabricate
/// admission of the new prompt or reopen a terminal, unsent execution.
fn observes_live_session(record: &Record) -> bool {
    record.agent.as_ref().is_some_and(|execution| execution.prompt_attempted
        || record.result.is_none() && streams_live_output(&record.command)
            && record.command.agent_spec.as_ref().is_some_and(|spec| spec.continuation.is_some()))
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
    if !observes_live_session(record)
        || terminal_tail && !record.agent.as_ref().unwrap().prompt_attempted {
        // A terminal pre-send failure has no native messages for this command.
        // Still persist and acknowledge an empty final archive: both Factory's
        // deferred turn queue and the next Runner turn require that receipt.
        // A live continuation observes its existing session independently of
        // prompt admission. Terminal pre-send failures still never scan history.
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
    let known=if !live_sample && record.command.session_root()!=record.command.id
        && factory_protocol::directs::is_chat(&record.command) {
        Some(journal.live_receipts.inventory(factory,&record.command,registration).await?)
    } else {None};
    let (mut messages, mut next) = if live_sample {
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
    if let Some(known)=known.filter(|k|!k.is_empty()) {
        let mut linked=link_page(&mut messages,&known);
        // The native API pages by 16. Group complete reference pages in
        // one durable outbox slot; keep the original cursor on overflow.
        while linked && messages.len()<=112 && !messages.is_empty() {
            let Some(cursor)=next.as_deref() else {break};
            let (mut page,following)=client.archive_page(&session_id,Some(cursor)).await?;
            page.retain(|message|message["type"]!=PUBLICATION_ARCHIVE_TYPE);
            tokio::task::block_in_place(||crate::archive_files::capture(&mut page,&execution.workspace.path))?;
            linked=link_page(&mut page,&known);
            if !linked && serde_json::to_vec(&page)?.len()>7*1024*1024 {break;}
            next=following;
            messages.extend(page);
        }
    }
    let live_digest=if live_sample && !record.archive.final_scan {
        let Some(digest)=journal.live_receipts.pending(record.command.id,record.command.ownership_epoch,
            record.archive.revision,&messages)? else {return Ok(!final_result);};
        Some(digest)
    } else {None};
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
    if let Some(digest)=live_digest {
        journal.live_receipts.confirm(record.command.id,record.command.ownership_epoch,record.archive.revision,digest);
    }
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
pub(crate) fn link_page(messages:&mut [serde_json::Value],known:&conversation_order::BodyInventory)->bool {
    let mut complete=true;
    for message in messages {
        // Supplemental file capture must still see the original native URI.
        if archive_file_references(message).is_empty() {
            if let Some(link)=conversation_order::reference(message,known) {
                *message=link;
                continue;
            }
        }
        complete=false;
    }
    complete
}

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
            let child=Subagent {session_id:id.clone(), parent_session_id:parent, title, complete:false,
                status:None,started_unix_ms:None,ended_unix_ms:None};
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
#[path = "../tests/unit/archive/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/unit/archive/continuation.rs"]
mod continuation_tests;
