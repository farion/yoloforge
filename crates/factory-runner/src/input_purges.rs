use crate::{journal::Journal, Args};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_opencode::OpenCodeClient;
use factory_protocol::{client::FactoryClient, input_purges::*};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, path::{Path, PathBuf}};

#[derive(Serialize, Deserialize)]
pub(crate) struct Receipt {
    pub(crate) job: InputPurgeJob,
    pub(crate) verified_roots: BTreeSet<CommandId>,
    pub(crate) complete: bool,
}

fn save(journal: &Journal, receipt: &Receipt) -> Result<()> {
    journal.save_input_purge_receipt(receipt)
}

/// Every destructive step is scoped to an authenticated, durable server manifest.
/// A lost confirmation repeats the receipt, never recreates attachments or a session.
pub(crate) async fn step(factory: &FactoryClient, journal: &Journal, args: &Args, registration: RegistrationId) -> Result<()> {
    let Some(job) = factory.pending_input_purges(args.id, registration).await?.into_iter().next() else { return Ok(()); };
    let roots: BTreeSet<_> = job.commands.iter().map(|item| item.root).collect();
    let Some(_claims) = roots.into_iter().map(|root| journal.claim(None, root)).collect::<Option<Vec<_>>>()
        else { return Ok(()); };
    let Some(_archive_claims) = job.commands.iter().map(|item| journal.claim_archive(item.id)).collect::<Option<Vec<_>>>()
        else { return Ok(()); };
    let request = job.request_id;
    let result = discard(journal, args, job).await;
    let report = match result {
        Ok(()) => InputPurgeReport { complete: true, blocker: None },
        Err(error) => {
            eprintln!("Input purge {request} deferred: {error:#}");
            let reason = error.to_string();
            let reason = if ["Native Session", "Die Session", "Runner-Journal", "Ursprüngliches Runner-Journal",
                "OpenCode-Endpunkt", "OpenCode-Registrierung", "Archivcache", "Lokale Ausführungsidentität"]
                .iter().any(|prefix| reason.starts_with(prefix)) { reason.as_str() }
                else { "Runner-Speicher oder ursprüngliche OpenCode-Runtime ist nicht verfügbar" };
            InputPurgeReport { complete: false, blocker: Some(format!(
                "Anhänge konnten nicht vollständig gelöscht werden: {}. Runner-Journal, Speicherplatz, Zugriffsrechte und OpenCode-Zuordnung prüfen; aktive oder verknüpfte Sessions zuerst sichern und beenden. Factory versucht den Löschauftrag erneut.",
                reason.chars().take(400).collect::<String>(),
            )) }
        }
    };
    factory.report_input_purge(args.id, registration, request, &report).await?;
    Ok(())
}

async fn discard(journal: &Journal, args: &Args, job: InputPurgeJob) -> Result<()> {
    ensure!(job.runner_id == args.id, "Löschauftrag gehört zu einem anderen Runner");
    let mut receipt = if let Some(receipt) = journal.input_purge_receipt(job.request_id)? {
        ensure!(receipt.job == job, "Löschauftrag wurde nachträglich verändert");
        receipt
    } else {
        Receipt { job, verified_roots: BTreeSet::new(), complete: false }
    };
    tokio::task::block_in_place(|| save(journal, &receipt))?;
    if !receipt.complete {
        for item in &receipt.job.commands {
            let Some(mut record) = tokio::task::block_in_place(|| journal.record(item.id))? else {
                ensure!(!item.may_have_session, "Ursprüngliches Runner-Journal fehlt; zur sicheren Zuordnung aus der Sicherung wiederherstellen");
                continue;
            };
            ensure!(!record.recovery_required && record.command.runner_id == args.id
                && record.command.id == item.id && record.command.session_root() == item.root
                && record.command.ownership_epoch == item.ownership_epoch,
                "Lokale Ausführungsidentität stimmt nicht mit dem Löschauftrag überein");
            // The authenticated manifest is issued only for server-terminal commands.
            // A lost old result receipt must not block unrelated work while purge retries.
            if !record.reported {
                record.reported = true;
                tokio::task::block_in_place(|| journal.save(&record))?;
            }
            if record.inputs_purged { continue; }
            let effective = crate::setup::effective(args, &record.command)?;
            if let Some(execution) = &record.agent {
                if !receipt.verified_roots.contains(&item.root) {
                    let api = OpenCodeClient::from_registration(effective.opencode_registration.as_ref()
                        .context("OpenCode-Registrierung fehlt; die ursprüngliche Runtime-Zuordnung wiederherstellen")?)?;
                    ensure!(api.endpoint() == execution.endpoint, "OpenCode-Endpunkt wurde ersetzt; ursprüngliche Runtime-Zuordnung wiederherstellen");
                    let id = record.command.session_id();
                    if let Some(session) = api.session(&id).await? {
                        ensure!(session["id"] == id
                            && session["metadata"]["factory_command"] == item.root.to_string()
                            && session["location"]["directory"] == execution.workspace.path,
                            "Native Session gehört nicht zur protokollierten Ausführung");
                        ensure!(!api.active(&id).await?, "Native Session ist noch aktiv; zuerst beenden");
                        for kind in ["inbox", "form", "permission"] {
                            ensure!(api.session_items(&id, kind).await?.as_array().is_some_and(|items| items.is_empty()),
                                "Native Session hat noch offene Eingaben; zuerst klären oder abbrechen");
                        }
                        api.ensure_no_session_children(&id).await?;
                        // Persist verification before deletion: replay after a lost response sees absence.
                        receipt.verified_roots.insert(item.root);
                        tokio::task::block_in_place(|| save(journal, &receipt))?;
                        api.delete_session(&id).await?;
                    } else {
                        receipt.verified_roots.insert(item.root);
                        tokio::task::block_in_place(|| save(journal, &receipt))?;
                    }
                } else {
                    // A verification marker is not a deletion receipt. Always confirm absence.
                    let api = OpenCodeClient::from_registration(effective.opencode_registration.as_ref().context("OpenCode-Registrierung fehlt")?)?;
                    ensure!(api.endpoint() == execution.endpoint, "OpenCode-Endpunkt wurde ersetzt");
                    let id = record.command.session_id();
                    if let Some(session) = api.session(&id).await? {
                        ensure!(session["metadata"]["factory_command"] == item.root.to_string()
                            && session["location"]["directory"] == execution.workspace.path
                            && !api.active(&id).await?, "Sessionidentität oder Aktivität wurde seit dem Löschversuch geändert");
                        for kind in ["inbox", "form", "permission"] {
                            ensure!(api.session_items(&id, kind).await?.as_array().is_some_and(|items| items.is_empty()),
                                "Native Session hat seit dem Löschversuch neue offene Eingaben");
                        }
                        api.ensure_no_session_children(&id).await?;
                        api.delete_session(&id).await?;
                    }
                }
                tokio::task::block_in_place(|| crate::input_files::cleanup(Path::new(&execution.workspace.path), item.id))?;
            }
            tokio::task::block_in_place(|| purge_spool(&effective, item.id))?;
            tokio::task::block_in_place(|| journal.remove_conversation_archive(item.id))?;
        }
        tokio::task::block_in_place(|| {
            journal.db.execute_batch("PRAGMA secure_delete=ON;")?;
            for item in &receipt.job.commands {
                let Some(record) = journal.record(item.id)? else { continue; };
                let mut value = serde_json::to_value(&record)?;
                redact_input_attachments(&mut value);
                // Follow-up payloads are typed PromptFiles; their original bytes must not
                // survive as base64 in the write-ahead record.
                if value["agent"].is_object() { value["agent"]["input_batches"] = serde_json::json!({}); }
                let mut record: crate::journal::Record = serde_json::from_value(value)?;
                record.inputs_purged = true;
                record.reported = true;
                record.archive.finished = true;
                record.archive.supplement_scan_complete = true;
                record.archive.native_archived = true;
                record.archive.blobs.clear();
                if let Some(execution) = &mut record.agent {
                    execution.input_batches.clear();
                    execution.inputs_cleaned = true;
                }
                journal.save(&record)?;
            }
            receipt.complete = true;
            save(journal, &receipt)
        })?;
    }
    // Secure deletion overwrites the released cells during the actual scoped
    // mutation. Only retire its WAL afterwards; never rebuild the entire journal
    // under the process-wide writer mutex for every deleted Intent.
    tokio::task::block_in_place(|| compact(journal))
}

fn compact(journal: &Journal) -> Result<()> {
    // Do not wait for readers or another lane's writer. An incomplete checkpoint
    // keeps the deletion receipt pending and is retried on its existing schedule.
    journal.db.busy_timeout(std::time::Duration::ZERO)?;
    let result=journal.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get::<_,u32>(0));
    journal.db.busy_timeout(std::time::Duration::from_secs(3))?;
    let busy=result?;
    ensure!(busy == 0, "Runner-Journal wird noch gelesen; Leser schließen und Löschung erneut bestätigen lassen");
    Ok(())
}

fn purge_spool(args: &Args, command: CommandId) -> Result<()> {
    let journal = args.journal.clone().unwrap_or_else(|| PathBuf::from(format!(".factory-data/runner-{}.sqlite3", args.id)));
    let parent = journal.parent().unwrap_or(Path::new(".")).canonicalize()?;
    let root = parent.join("archive-blobs");
    let directory = root.join(command.to_string());
    if !directory.try_exists()? { return Ok(()); }
    ensure!(fs::symlink_metadata(&root)?.is_dir() && root.canonicalize()? == root
        && fs::symlink_metadata(&directory)?.is_dir() && directory.canonicalize()? == directory,
        "Archivkopien wurden umgeleitet; keine fremden Dateien löschen");
    let mut files = Vec::new();
    for entry in fs::read_dir(&directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_str().context("Unbekannter Name im Archivcache")?;
        ensure!(entry.file_type()?.is_file()
            && (name.starts_with(".tmp") || (name.len() == 64 && name.bytes().all(|c| c.is_ascii_hexdigit()))),
            "Archivcache enthält fremde Einträge; vor dem Löschen prüfen und sichern");
        files.push(entry.path());
    }
    for file in files { fs::remove_file(file)?; }
    fs::remove_dir(directory)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Json, Router, http::StatusCode, response::IntoResponse};
    use clap::Parser;
    use serde_json::json;
    use std::sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}};

    #[test]
    fn deletion_checkpoint_yields_to_live_readers_without_locking_runner_writes() {
        let state=tempfile::tempdir().unwrap();
        let journal=Journal::open(&state.path().join("journal"),"http://factory",RunnerId::new()).unwrap();
        let maintenance=journal.maintenance_lane().unwrap();
        assert_eq!(journal.db.query_row("PRAGMA secure_delete",[],|row|row.get::<_,u32>(0)).unwrap(),1);
        assert_eq!(maintenance.db.query_row("PRAGMA secure_delete",[],|row|row.get::<_,u32>(0)).unwrap(),1);
        journal.db.execute_batch("CREATE TABLE deletion_probe(value TEXT);
            INSERT INTO deletion_probe VALUES('keep the live reader');").unwrap();
        let reader=rusqlite::Connection::open(journal.path()).unwrap();
        reader.execute_batch("BEGIN").unwrap();
        let _:String=reader.query_row("SELECT value FROM deletion_probe",[],|row|row.get(0)).unwrap();
        journal.db.execute("UPDATE deletion_probe SET value=?1",["new committed value"]).unwrap();
        let foreground=journal.write_guard().unwrap();
        let started=std::time::Instant::now();
        assert!(compact(&maintenance).is_err(),"Do not acknowledge deletion while old WAL frames remain pinned");
        assert!(started.elapsed()<std::time::Duration::from_secs(1),
            "Cleanup must not wait behind the foreground writer or live reader");
        drop(foreground);
        reader.execute_batch("ROLLBACK").unwrap();
        compact(&maintenance).unwrap();
        assert_eq!(journal.db.query_row("SELECT value FROM deletion_probe",[],|row|row.get::<_,String>(0)).unwrap(),
            "new committed value");
        assert_eq!(maintenance.db.query_row("PRAGMA busy_timeout",[],|row|row.get::<_,u32>(0)).unwrap(),3000);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn original_purge_is_fenced_restart_safe_and_erases_inputs_without_rebuilding_the_journal() {
        let state = tempfile::tempdir().unwrap();
        // Cleanup requires the canonical workspace path used in production.
        let work = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        crate::workspace::git(work.path(), &["init"]).unwrap();
        fs::write(work.path().join("user-work.txt"), b"keep this work").unwrap();
        let runner = RunnerId::new();
        let file = PromptFile::from_bytes("private.mkv".into(), b"private input not for retention").unwrap();
        let command: RunnerCommand = serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1,
            "agent_spec":{"prompt":"Inspect","profile":ExecutionProfile::default(),"files":[file]}
        })).unwrap();
        let exists = Arc::new(AtomicBool::new(true));
        let active = Arc::new(AtomicBool::new(true));
        let children = Arc::new(AtomicBool::new(false));
        let deletes = Arc::new(AtomicUsize::new(0));
        let native = json!({"id":command.session_id(),"metadata":{"factory_command":command.id},
            "location":{"directory":work.path()}});
        let native_id = command.session_id();
        let read_exists = exists.clone();
        let delete_exists = exists.clone();
        let delete_count = deletes.clone();
        let active_flag = active.clone();
        let child_flag = children.clone();
        let app = Router::new()
            .route("/api/session/active", get(move || {
                let mut sessions = serde_json::Map::new();
                if active_flag.load(Ordering::SeqCst) { sessions.insert(native_id.clone(), json!({})); }
                async move { Json(json!({"data":sessions})) }
            }))
            .route("/api/session", get(move || {
                let data = if child_flag.load(Ordering::SeqCst) { json!([{"id":"foreign-child"}]) } else { json!([]) };
                async move { Json(json!({"data":data,"cursor":{"next":null}})) }
            }))
            .route("/api/session/{id}", get(move || {
                let response = if read_exists.load(Ordering::SeqCst) { Json(json!({"data":native})).into_response() }
                    else { StatusCode::NOT_FOUND.into_response() };
                async move { response }
            }).delete(move || {
                delete_exists.store(false, Ordering::SeqCst);
                delete_count.fetch_add(1, Ordering::SeqCst);
                async { StatusCode::SERVICE_UNAVAILABLE } // Delete happened; confirmation was lost.
            }))
            .route("/api/session/{id}/{kind}", get(|| async { Json(json!({"data":[]})) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let registration = state.path().join("registration.json");
        fs::write(&registration, json!({"url":endpoint,"password":"test"}).to_string()).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let db_path = state.path().join("runner.sqlite3");
        let args = Args::parse_from(["factory-runner","--id",&runner.to_string(),"--name","test",
            "--journal",db_path.to_str().unwrap(),"--opencode-registration",registration.to_str().unwrap()]);
        let journal = Journal::open(&db_path, "http://factory", runner).unwrap();
        let mut record = journal.receive(command.clone()).unwrap();
        record.agent = Some(serde_json::from_value(json!({
            "workspace":{"path":work.path(),"branch":"factory/test","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"session_attempted":true,"prompt_attempted":true,
            "input_prompt":"Original","input_batches":{files_digest(&[file.clone()]):[file]}
        })).unwrap());
        record.reported = true;
        journal.save(&record).unwrap();
        crate::input_files::prepare(work.path(), command.id, "", &[file.clone()]).unwrap();
        let spool = state.path().join("archive-blobs").join(command.id.to_string());
        fs::create_dir_all(&spool).unwrap();
        fs::write(spool.join("a".repeat(64)), b"spooled copy").unwrap();
        let job = InputPurgeJob { request_id: RequestId::new(), ticket_id: TicketId::new(), runner_id: runner,
            commands: vec![InputPurgeCommand { id: command.id, root: command.id, ownership_epoch: 1, may_have_session: true }] };
        assert!(discard(&journal, &args, job.clone()).await.is_err(), "An active session must retain its files");
        assert_eq!(deletes.load(Ordering::SeqCst), 0);
        active.store(false, Ordering::SeqCst);
        children.store(true, Ordering::SeqCst);
        assert!(discard(&journal, &args, job.clone()).await.is_err(), "Do not cascade into an unscoped child");
        assert_eq!(deletes.load(Ordering::SeqCst), 0);
        children.store(false, Ordering::SeqCst);
        assert!(discard(&journal, &args, job.clone()).await.is_err(), "Lost deletion confirmation must not acknowledge completion");
        assert_eq!(deletes.load(Ordering::SeqCst), 1);
        assert!(!journal.record(command.id).unwrap().unwrap().inputs_purged);
        drop(journal);
        let journal = Journal::open(&db_path, "http://factory", runner).unwrap();
        discard(&journal, &args, job.clone()).await.unwrap();
        assert_eq!(deletes.load(Ordering::SeqCst), 1);
        let purged = journal.record(command.id).unwrap().unwrap();
        assert!(purged.inputs_purged && purged.command.agent_spec.unwrap().files.is_empty());
        assert!(!spool.exists());
        assert!(!work.path().join(".factory-inputs").join(command.id.to_string()).exists());
        assert_eq!(fs::read(work.path().join("user-work.txt")).unwrap(), b"keep this work");
        let raw = fs::read(&db_path).unwrap();
        assert!(!raw.windows(file.data.len()).any(|window| window == file.data.as_bytes()));
        assert_eq!(fs::metadata(db_path.with_extension("sqlite3-wal")).unwrap().len(), 0);
        let mut delivered_again = command.clone();
        delivered_again.state = CommandState::Failed;
        assert!(journal.receive(delivered_again).unwrap().inputs_purged);
        assert!(journal.receive(command).is_err(), "A purged command must never re-enter execution");
        discard(&journal, &args, job).await.unwrap();
        assert_eq!(deletes.load(Ordering::SeqCst), 1);
        server.abort();
    }
}
