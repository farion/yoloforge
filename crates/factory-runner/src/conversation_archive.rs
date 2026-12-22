//! A conversational turn waits only for local capture, never remote delivery.
use crate::{archive, journal::{conversation_archive::{batch, Session}, Journal, Record}, Args};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_opencode::OpenCodeClient;
use factory_protocol::{client::FactoryClient, subagents::{Subagent, SubagentScanPage}};

pub(crate) async fn capture(journal: &Journal, record: &mut Record, args: &Args) -> Result<()> {
    if record.archive.finished { return Ok(()); }
    if !journal.has_conversation_archive(record.command.id)
        && !record.agent.as_ref().is_some_and(|execution| execution.prompt_attempted) {
        // A pre-send failure must not scan an older turn in the shared session.
        let empty = Session { parent: None, title: String::new(), archive: archive::Cursor {
            pending: Some(ArchiveBatch { session_id: record.command.session_id(), revision: 1,
                captured_unix_ms: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?.as_millis() as u64,
                final_scan_complete: true, messages: vec![] }),
            ..Default::default()
        }};
        tokio::task::block_in_place(|| journal.save_conversation_archive(record, &[empty]))?;
    }
    if !journal.has_conversation_archive(record.command.id) {
        let execution = record.agent.as_ref().context("Archive execution missing")?.clone();
        let client = OpenCodeClient::from_registration(
            args.opencode_registration.as_ref().context("Archive registration missing")?)?;
        ensure!(execution.endpoint == client.endpoint(), "Archive endpoint changed");
        ensure!(archive::verify_native_idle(&client, record).await?, "Archive session missing");
        let root = record.command.session_id();
        let mut pending = vec![(root.clone(), None, String::new())];
        let mut visited = std::collections::HashSet::new();
        let mut sessions = Vec::new();
        let captured = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as u64;
        while let Some((id, parent, title)) = pending.pop() {
            ensure!(visited.insert(id.clone()), "Repeated child session identity");
            ensure!(!client.active(&id).await?, "Subagent still active; local capture waits for completion");
            let mut messages = Vec::new();
            let mut cursor = None;
            loop {
                let (mut page, next) = client.archive_page(&id, cursor.as_deref()).await?;
                page.retain(|message| message["type"] != PUBLICATION_ARCHIVE_TYPE);
                messages.extend(page);
                if next.is_none() { break; }
                ensure!(next != cursor, "Native archive cursor did not advance");
                cursor = next;
            }
            let mut stored = record.clone();
            if parent.is_some() {
                // All media belongs to this command's existing purge scope.
                stored.archive = Default::default();
            } else {
                tokio::task::block_in_place(|| crate::archive_files::capture(&mut messages, &execution.workspace.path))?;
                if let Some(notice) = &record.publication_notice {
                    messages.push(archive::publication_message(record.command.id, notice));
                }
            }
            tokio::task::block_in_place(|| crate::archive_blobs::capture(&mut stored, args, &messages, 1))?;
            if parent.is_none() { record.archive.blobs = stored.archive.blobs.clone(); }
            let local = archive::Cursor {
                pending: Some(ArchiveBatch { session_id: id.clone(), revision: 1,
                    captured_unix_ms: captured, final_scan_complete: true, messages }),
                blobs: stored.archive.blobs,
                ..Default::default()
            };
            sessions.push(Session { parent, title, archive: local });
            let mut cursor = None;
            let mut children = Vec::new();
            loop {
                let (page, next) = client.session_children(&id, cursor.as_deref()).await?;
                for child in page {
                    children.push((child["id"].as_str().context("Child identity missing")?.to_owned(),
                        Some(id.clone()), child["title"].as_str().unwrap_or("").chars().take(400).collect()));
                }
                if next.is_none() { break; }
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
        if !record.archive.blobs.iter().any(|existing| existing.file == blob.file) {
            record.archive.blobs.push(blob.clone());
        }
    }
    if !record.archive.next.as_deref().is_some_and(|next| next.starts_with("local:")) {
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
        ensure!(size < 7 * 1024 * 1024, "Native archive message exceeds delivery page limit");
        if bytes + size >= 7 * 1024 * 1024 { break; }
        bytes += size;
        end += 1;
    }
    Ok(end)
}

async fn children(factory: &FactoryClient, record: &Record, sessions: &[Session], registration: RegistrationId) -> Result<()> {
    for session in sessions.iter().skip(1) {
        let batch = batch(session)?;
        let child = Subagent { session_id: batch.session_id.clone(),
            parent_session_id: session.parent.clone().context("Child parent missing")?,
            title: session.title.clone(), complete: false };
        let mut start = 0;
        while start < batch.messages.len() {
            let end = page_end(&batch.messages, start)?;
            factory.scan_subagent(&record.command, registration, &SubagentScanPage {
                ownership_epoch: record.command.ownership_epoch, child: child.clone(),
                messages: batch.messages[start..end].to_vec(), message_count: None, verify_only: false,
            }).await?;
            start = end;
        }
        for blob in &session.archive.blobs {
            crate::subagent_files::upload_spooled(factory, record, registration, &batch.session_id, blob).await?;
        }
        factory.scan_subagent(&record.command, registration, &SubagentScanPage {
            ownership_epoch: record.command.ownership_epoch, child, messages: vec![],
            message_count: Some(batch.messages.len() as u64), verify_only: false,
        }).await?;
    }
    Ok(())
}

pub(crate) async fn deliver(factory: &FactoryClient, journal: &Journal, record: &mut Record,
    args: &Args, registration: RegistrationId) -> Result<bool> {
    if record.archive.finished {
        return archive::step(factory, journal, record, args, registration).await;
    }
    // Show the final live preview before backfilling a long history. A preview
    // failure neither blocks the next turn nor replaces the complete archive.
    if let Err(error) = crate::sync_excerpt(factory, registration, record).await {
        eprintln!("Conversational preview delivery deferred for {}: {error:#}", record.command.id);
    }
    let sessions = tokio::task::block_in_place(|| journal.conversation_archive(record.command.id))?;
    let source = batch(sessions.first().context("Local root archive missing")?)?;
    if record.archive.pending.is_none() {
        let start = record.archive.next.as_deref().and_then(|next| next.strip_prefix("local:"))
            .context("Local archive delivery cursor missing")?.parse::<usize>()?;
        ensure!(start <= source.messages.len(), "Local archive cursor exceeds source");
        let end = page_end(&source.messages, start)?;
        record.archive.pending = Some(ArchiveBatch {
            session_id: source.session_id.clone(),
            revision: record.archive.revision.checked_add(1).context("Archive revision exhausted")?,
            captured_unix_ms: source.captured_unix_ms,
            final_scan_complete: end == source.messages.len(),
            messages: source.messages[start..end].to_vec(),
        });
        record.archive.next = Some(format!("local:{end}"));
        tokio::task::block_in_place(|| journal.save(record))?;
    }
    if record.archive.pending.as_ref().is_some_and(|batch| batch.final_scan_complete) {
        // Only transcript/media mirrors remain here; Chats have no Git bundle.
        children(factory, record, &sessions, registration).await?;
    }
    archive::upload(factory, journal, record, registration).await?;
    Ok(record.archive.finished && record.archive.blobs.iter().all(|blob| blob.offset == blob.file.bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::{Path, Query, State}, http::StatusCode, response::{IntoResponse, Response},
        routing::{get, put}, Json, Router};
    use clap::Parser;
    use factory_protocol::ReportArchive;
    use serde_json::json;
    use std::{collections::BTreeMap, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}};

    #[derive(Clone, Default)]
    struct Fake {
        native_changed: Arc<AtomicBool>,
        transfer_available: Arc<AtomicBool>,
        received: Arc<Mutex<Vec<ReportArchive>>>,
    }

    async fn archive_upload(State(fake): State<Fake>, Json(body): Json<ReportArchive>) -> Response {
        fake.received.lock().unwrap().push(body.clone());
        if !fake.transfer_available.load(Ordering::SeqCst) {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        Json(ArchiveStatus { session_id: body.batch.session_id, revision: body.batch.revision,
            captured_unix_ms: body.batch.captured_unix_ms,
            final_scan_complete: body.batch.final_scan_complete }).into_response()
    }

    fn record(journal: &Journal, runner: RunnerId, endpoint: &str) -> Record {
        let mut record = journal.receive(serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"role":"direct","prompt":"hello","profile":ExecutionProfile::default()}
        })).unwrap()).unwrap();
        record.agent = Some(serde_json::from_value(json!({
            "workspace":{"path":"/work","branch":"chat","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"session_attempted":true,"prompt_attempted":true
        })).unwrap());
        record.result = Some(CommandOutput::Agent { agent: AgentProgress {
            session_id: record.command.session_id(), message_id: agent_message_id(record.command.id),
            phase: AgentPhase::Succeeded, summary: "Done".into(),
        }});
        record
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn local_capture_releases_conversation_while_transfer_fails_and_restarts_without_native_reads() {
        let fake = Fake::default();
        let messages = (0..20).map(|i| json!({"id":format!("msg_{i}"),"type":"user",
            "text":format!("Original {i}")})).collect::<Vec<_>>();
        let originals = messages.iter().enumerate().map(|(i,message)| {
            let mut message=message.clone();
            factory_core::conversation_order::wrap(&mut message,i as u64);
            message
        }).collect::<Vec<_>>();
        let root_id = Arc::new(Mutex::new(CommandId::new()));
        let native_id = root_id.clone();
        let router = Router::new()
            .route("/api/session/active", get(|| async { Json(json!({"data":{}})) }))
            .route("/api/session", get(|| async { Json(json!({"data":[],"cursor":{"next":null}})) }))
            .route("/api/session/{sid}", get(move |Path(sid): Path<String>| {
                let id = *native_id.lock().unwrap();
                async move { Json(json!({"data":{"id":sid,"metadata":{"factory_command":id},
                    "location":{"directory":"/work"}}})) }
            }))
            .route("/api/session/{sid}/message", get(move |State(fake): State<Fake>, Query(query): Query<BTreeMap<String,String>>| {
                let messages = messages.clone();
                async move {
                    assert!(!fake.native_changed.load(Ordering::SeqCst), "Delivery must never reread the next native turn");
                    if query.contains_key("cursor") {
                        Json(json!({"data":messages[16..],"positions":(16..20).map(|i|(format!("msg_{i}"),i)).collect::<BTreeMap<_,_>>(),"cursor":{"next":null}}))
                    } else { Json(json!({"data":messages[..16],"positions":(0..16).map(|i|(format!("msg_{i}"),i)).collect::<BTreeMap<_,_>>(),"cursor":{"next":"page2"}})) }
                }
            }))
            .route("/api/session/{sid}/{kind}", get(|| async { Json(json!({"data":[]})) }))
            .route("/v1/runners/{runner}/commands/{id}/archive", put(archive_upload))
            .with_state(fake.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal");
        let registration_file = dir.path().join("service.json");
        std::fs::write(&registration_file, json!({"url":endpoint,"password":"test"}).to_string()).unwrap();
        let runner = RunnerId::new();
        let args = Args::try_parse_from(["factory-runner","--id",&runner.to_string(),"--name","test",
            "--opencode-registration",registration_file.to_str().unwrap()]).unwrap();
        let journal = Journal::open(&path, &endpoint, runner).unwrap();
        let mut record = record(&journal, runner, &endpoint);
        *root_id.lock().unwrap() = record.command.id;
        capture(&journal, &mut record, &args).await.unwrap();
        assert!(fake.received.lock().unwrap().is_empty(), "Native completion does not upload anything");
        assert!(journal.has_conversation_archive(record.command.id));
        record.reported = true;
        journal.save(&record).unwrap();
        fake.native_changed.store(true, Ordering::SeqCst);
        let factory = FactoryClient::new(&endpoint, "test-archive-token-0123456789abcdef").unwrap();
        let registration = RegistrationId::new();
        {
            let _delivery = journal.claim_archive(record.command.id).unwrap();
            assert!(journal.claim_command(&record.command).is_none(), "One command cannot have two writers");
            let mut successor = record.command.clone();
            successor.id = CommandId::new();
            successor.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
                root_command_id: record.command.session_root(), previous_command_id: record.command.id,
            });
            let _next_turn = journal.claim_command(&successor).unwrap();
            assert!(deliver(&factory, &journal, &mut record, &args, registration).await.is_err());
        }
        let id = record.command.id;
        drop(journal);
        let journal = Journal::open(&path, &endpoint, runner).unwrap();
        let mut restarted = journal.record(id).unwrap().unwrap();
        let first = restarted.archive.pending.clone().unwrap();
        fake.transfer_available.store(true, Ordering::SeqCst);
        assert!(!deliver(&factory, &journal, &mut restarted, &args, registration).await.unwrap());
        assert!(deliver(&factory, &journal, &mut restarted, &args, registration).await.unwrap());
        let requests = fake.received.lock().unwrap();
        assert_eq!(requests.len(), 3);
        assert_eq!(serde_json::to_value(&requests[0].batch).unwrap(), serde_json::to_value(&first).unwrap());
        assert_eq!(serde_json::to_value(&requests[1].batch).unwrap(), serde_json::to_value(&first).unwrap(),
            "Lost receipts replay the exact durable body");
        let delivered = requests[1..].iter().flat_map(|request| request.batch.messages.clone()).collect::<Vec<_>>();
        assert_eq!(delivered, originals);
        assert!(requests.last().unwrap().batch.final_scan_complete);
        server.abort();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn unsent_failure_captures_empty_archive_without_reading_an_older_native_turn() {
        let directory = tempfile::tempdir().unwrap();
        let runner = RunnerId::new();
        let journal = Journal::open(&directory.path().join("journal"), "http://127.0.0.1:1", runner).unwrap();
        let mut record = record(&journal, runner, "http://127.0.0.1:1");
        record.agent.as_mut().unwrap().prompt_attempted = false;
        let args = Args::try_parse_from(["factory-runner","--id",&runner.to_string(),"--name","test"]).unwrap();
        capture(&journal, &mut record, &args).await.unwrap();
        let sessions = journal.conversation_archive(record.command.id).unwrap();
        assert!(batch(&sessions[0]).unwrap().messages.is_empty());
        assert!(sessions[0].parent.is_none());
    }
}
