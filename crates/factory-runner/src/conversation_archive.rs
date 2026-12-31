//! A conversational turn waits only for local capture, never remote delivery.
use crate::{
    archive,
    journal::{
        conversation_archive::{batch, Session},
        Journal, Record,
    },
    Args,
};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_opencode::OpenCodeClient;
use factory_protocol::{
    client::FactoryClient,
    subagents::{Subagent, SubagentScanPage},
};

pub(crate) async fn capture(journal: &Journal, record: &mut Record, args: &Args) -> Result<()> {
    if record.archive.finished {
        return Ok(());
    }
    if !journal.has_conversation_archive(record.command.id)
        && !record
            .agent
            .as_ref()
            .is_some_and(|execution| execution.prompt_attempted)
    {
        // A pre-send failure must not scan an older turn in the shared session.
        let empty = Session {
            parent: None,
            title: String::new(),
            archive: archive::Cursor {
                pending: Some(ArchiveBatch {
                    session_id: record.command.session_id(),
                    revision: 1,
                    captured_unix_ms: std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)?
                        .as_millis() as u64,
                    final_scan_complete: true,
                    messages: vec![],
                }),
                ..Default::default()
            },
        };
        tokio::task::block_in_place(|| journal.save_conversation_archive(record, &[empty]))?;
    }
    if !journal.has_conversation_archive(record.command.id) {
        let execution = record
            .agent
            .as_ref()
            .context("Archive execution missing")?
            .clone();
        let client = OpenCodeClient::from_registration(
            args.opencode_registration
                .as_ref()
                .context("Archive registration missing")?,
        )?;
        ensure!(
            execution.endpoint == client.endpoint(),
            "Archive endpoint changed"
        );
        ensure!(
            archive::verify_native_idle(&client, record).await?,
            "Archive session missing"
        );
        let root = record.command.session_id();
        let mut pending = vec![(root.clone(), None, String::new())];
        let mut visited = std::collections::HashSet::new();
        let mut sessions = Vec::new();
        let captured = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis() as u64;
        while let Some((id, parent, title)) = pending.pop() {
            ensure!(
                visited.insert(id.clone()),
                "Repeated child session identity"
            );
            ensure!(
                !client.active(&id).await?,
                "Subagent still active; local capture waits for completion"
            );
            let mut messages = Vec::new();
            let mut cursor = None;
            loop {
                let (mut page, next) = client.archive_page(&id, cursor.as_deref()).await?;
                page.retain(|message| message["type"] != PUBLICATION_ARCHIVE_TYPE);
                messages.extend(page);
                if next.is_none() {
                    break;
                }
                ensure!(next != cursor, "Native archive cursor did not advance");
                cursor = next;
            }
            let mut stored = record.clone();
            if parent.is_some() {
                // All media belongs to this command's existing purge scope.
                stored.archive = Default::default();
            } else {
                tokio::task::block_in_place(|| {
                    crate::archive_files::capture(&mut messages, &execution.workspace.path)
                })?;
                if let Some(notice) = &record.publication_notice {
                    messages.push(archive::publication_message(record.command.id, notice));
                }
            }
            tokio::task::block_in_place(|| {
                crate::archive_blobs::capture(&mut stored, args, &messages, 1)
            })?;
            if parent.is_none() {
                record.archive.blobs = stored.archive.blobs.clone();
            }
            let local = archive::Cursor {
                pending: Some(ArchiveBatch {
                    session_id: id.clone(),
                    revision: 1,
                    captured_unix_ms: captured,
                    final_scan_complete: true,
                    messages,
                }),
                blobs: stored.archive.blobs,
                ..Default::default()
            };
            sessions.push(Session {
                parent,
                title,
                archive: local,
            });
            let mut cursor = None;
            let mut children = Vec::new();
            loop {
                let (page, next) = client.session_children(&id, cursor.as_deref()).await?;
                for child in page {
                    children.push((
                        child["id"]
                            .as_str()
                            .context("Child identity missing")?
                            .to_owned(),
                        Some(id.clone()),
                        child["title"]
                            .as_str()
                            .unwrap_or("")
                            .chars()
                            .take(400)
                            .collect(),
                    ));
                }
                if next.is_none() {
                    break;
                }
                ensure!(next != cursor, "Native children cursor did not advance");
                cursor = next;
            }
            // Parent rows precede children in the immutable relational source.
            children.reverse();
            pending.extend(children);
        }
        tokio::task::block_in_place(|| journal.save_conversation_archive(record, &sessions))?;
    }
    // Restore spooled files too if capture committed immediately before a crash.
    let sessions = tokio::task::block_in_place(|| journal.conversation_archive(record.command.id))?;
    let root = sessions.first().context("Local root archive missing")?;
    for blob in &root.archive.blobs {
        if !record
            .archive
            .blobs
            .iter()
            .any(|existing| existing.file == blob.file)
        {
            record.archive.blobs.push(blob.clone());
        }
    }
    if !record
        .archive
        .next
        .as_deref()
        .is_some_and(|next| next.starts_with("local:"))
    {
        record.archive.next = Some("local:0".into());
    }
    record.archive.final_scan = true;
    tokio::task::block_in_place(|| journal.save(record))?;
    Ok(())
}

fn page_end(messages: &[serde_json::Value], start: usize) -> Result<usize> {
    let mut end = start;
    let mut bytes = 0;
    while end < messages.len() && end - start < 16 {
        let size = serde_json::to_vec(&messages[end])?.len();
        ensure!(
            size < 7 * 1024 * 1024,
            "Native archive message exceeds delivery page limit"
        );
        if bytes + size >= 7 * 1024 * 1024 {
            break;
        }
        bytes += size;
        end += 1;
    }
    Ok(end)
}

async fn children(
    factory: &FactoryClient,
    record: &Record,
    sessions: &[Session],
    registration: RegistrationId,
) -> Result<()> {
    for session in sessions.iter().skip(1) {
        let batch = batch(session)?;
        let child = Subagent {
            session_id: batch.session_id.clone(),
            parent_session_id: session.parent.clone().context("Child parent missing")?,
            title: session.title.clone(),
            complete: false,
            status: None,
            started_unix_ms: None,
            ended_unix_ms: None,
        };
        let mut start = 0;
        while start < batch.messages.len() {
            let end = page_end(&batch.messages, start)?;
            factory
                .scan_subagent(
                    &record.command,
                    registration,
                    &SubagentScanPage {
                        ownership_epoch: record.command.ownership_epoch,
                        child: child.clone(),
                        messages: batch.messages[start..end].to_vec(),
                        message_count: None,
                        verify_only: false,
                    },
                )
                .await?;
            start = end;
        }
        for blob in &session.archive.blobs {
            crate::subagent_files::upload_spooled(
                factory,
                record,
                registration,
                &batch.session_id,
                blob,
            )
            .await?;
        }
        factory
            .scan_subagent(
                &record.command,
                registration,
                &SubagentScanPage {
                    ownership_epoch: record.command.ownership_epoch,
                    child,
                    messages: vec![],
                    message_count: Some(batch.messages.len() as u64),
                    verify_only: false,
                },
            )
            .await?;
    }
    Ok(())
}

pub(crate) async fn deliver(
    factory: &FactoryClient,
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    registration: RegistrationId,
) -> Result<bool> {
    if record.archive.finished {
        return archive::step(factory, journal, record, args, registration).await;
    }
    // Show the final live preview before backfilling a long history. A preview
    // failure neither blocks the next turn nor replaces the complete archive.
    if let Err(error) = crate::sync_excerpt(factory, journal, registration, record).await {
        eprintln!(
            "Conversational preview delivery deferred for {}: {error:#}",
            record.command.id
        );
    }
    let sessions = tokio::task::block_in_place(|| journal.conversation_archive(record.command.id))?;
    let source = batch(sessions.first().context("Local root archive missing")?)?;
    if record.archive.pending.is_none() {
        let start = record
            .archive
            .next
            .as_deref()
            .and_then(|next| next.strip_prefix("local:"))
            .context("Local archive delivery cursor missing")?
            .parse::<usize>()?;
        ensure!(
            start <= source.messages.len(),
            "Local archive cursor exceeds source"
        );
        let mut end = page_end(&source.messages, start)?;
        let mut messages = source.messages[start..end].to_vec();
        if record.command.session_root() != record.command.id
            && factory_protocol::directs::is_chat(&record.command)
        {
            let known = journal
                .live_receipts
                .inventory(factory, &record.command, registration)
                .await?;
            let mut offset = 0;
            while archive::link_page(&mut messages[offset..], &known)
                && end < source.messages.len()
                && messages.len() <= 112
            {
                let next = page_end(&source.messages, end)?;
                let page = &source.messages[end..next];
                if serde_json::to_vec(page)?.len() + serde_json::to_vec(&messages)?.len()
                    >= 7 * 1024 * 1024
                {
                    break;
                }
                offset = messages.len();
                messages.extend_from_slice(page);
                end = next;
            }
        }
        record.archive.pending = Some(ArchiveBatch {
            session_id: source.session_id.clone(),
            revision: record
                .archive
                .revision
                .checked_add(1)
                .context("Archive revision exhausted")?,
            captured_unix_ms: source.captured_unix_ms,
            final_scan_complete: end == source.messages.len(),
            messages,
        });
        record.archive.next = Some(format!("local:{end}"));
        tokio::task::block_in_place(|| journal.save(record))?;
    }
    if record
        .archive
        .pending
        .as_ref()
        .is_some_and(|batch| batch.final_scan_complete)
    {
        // Only transcript/media mirrors remain here; Chats have no Git bundle.
        children(factory, record, &sessions, registration).await?;
    }
    archive::upload(factory, journal, record, registration).await?;
    Ok(record.archive.finished
        && record
            .archive
            .blobs
            .iter()
            .all(|blob| blob.offset == blob.file.bytes))
}

#[cfg(test)]
#[path = "../tests/unit/conversation_archive/tests.rs"]
mod tests;
