use super::*;
use axum::{http::StatusCode, response::IntoResponse, routing::get, Json, Router};
use clap::Parser;
use serde_json::json;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

#[test]
fn purge_retry_policy_keeps_transport_failures_retryable_and_identity_failures_stopped() {
    let report = deletion_report(Err(anyhow::anyhow!("Factory nicht erreichbar")));
    assert!(!report.complete && report.retryable);
    assert!(report
        .blocker
        .unwrap()
        .contains("versucht den Löschauftrag erneut"));
    let report = deletion_report(
        require_identity(
            false,
            "Lokale Ausführungsidentität stimmt nicht mit dem Löschauftrag überein",
        )
        .context("deletion preflight"),
    );
    assert!(
        !report.complete && !report.retryable,
        "Typed identity failures survive error context"
    );
    assert!(report
        .blocker
        .unwrap()
        .contains("Automatische Löschversuche sind beendet"));
    let report = deletion_report(Ok(()));
    assert!(report.complete && report.blocker.is_none());
}

#[test]
fn purge_retry_policy_defaults_old_reports_to_retryable_without_changing_their_wire_format() {
    let legacy = json!({"complete":false,"blocker":"temporary failure"});
    let report: InputPurgeReport = serde_json::from_value(legacy.clone()).unwrap();
    assert!(report.retryable);
    assert_eq!(serde_json::to_value(report).unwrap(), legacy);
    let report = deletion_report(require_identity(
        false,
        "Ursprüngliches Runner-Journal fehlt",
    ));
    let encoded = serde_json::to_value(report).unwrap();
    assert_eq!(encoded["retryable"], false);
    let report: InputPurgeReport = serde_json::from_value(encoded).unwrap();
    assert!(!report.complete && !report.retryable);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn purge_retry_policy_missing_journal_stops_without_deleting_or_claiming_success() {
    let state = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let path = state.path().join("runner.sqlite3");
    let args = Args::parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--journal",
        path.to_str().unwrap(),
    ]);
    let journal = Journal::open(&path, "http://factory", runner).unwrap();
    let command = CommandId::new();
    let spool = state.path().join("archive-blobs").join(command.to_string());
    fs::create_dir_all(&spool).unwrap();
    fs::write(spool.join("a".repeat(64)), b"unattributed input").unwrap();
    let job = InputPurgeJob {
        request_id: RequestId::new(),
        ticket_id: TicketId::new(),
        runner_id: runner,
        commands: vec![InputPurgeCommand {
            id: command,
            root: command,
            ownership_epoch: 1,
            may_have_session: true,
        }],
    };
    let report = deletion_report(discard(&journal, &args, job.clone()).await);
    assert!(!report.complete && !report.retryable);
    assert!(report
        .blocker
        .unwrap()
        .contains("Ursprüngliches Runner-Journal fehlt"));
    assert!(
        !journal
            .input_purge_receipt(job.request_id)
            .unwrap()
            .unwrap()
            .complete
    );
    assert_eq!(
        fs::read(spool.join("a".repeat(64))).unwrap(),
        b"unattributed input"
    );
    assert!(
        journal.record(command).unwrap().is_none(),
        "Never reconstruct an execution identity"
    );
}

#[test]
fn deletion_checkpoint_yields_to_live_readers_without_locking_runner_writes() {
    let state = tempfile::tempdir().unwrap();
    let journal = Journal::open(
        &state.path().join("journal"),
        "http://factory",
        RunnerId::new(),
    )
    .unwrap();
    let maintenance = journal.maintenance_lane().unwrap();
    assert_eq!(
        journal
            .db
            .query_row("PRAGMA secure_delete", [], |row| row.get::<_, u32>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        maintenance
            .db
            .query_row("PRAGMA secure_delete", [], |row| row.get::<_, u32>(0))
            .unwrap(),
        1
    );
    journal
        .db
        .execute_batch(
            "CREATE TABLE deletion_probe(value TEXT);
        INSERT INTO deletion_probe VALUES('keep the live reader');",
        )
        .unwrap();
    let reader = rusqlite::Connection::open(journal.path()).unwrap();
    reader.execute_batch("BEGIN").unwrap();
    let _: String = reader
        .query_row("SELECT value FROM deletion_probe", [], |row| row.get(0))
        .unwrap();
    journal
        .db
        .execute(
            "UPDATE deletion_probe SET value=?1",
            ["new committed value"],
        )
        .unwrap();
    let foreground = journal.write_guard().unwrap();
    let started = std::time::Instant::now();
    assert!(
        compact(&maintenance).is_err(),
        "Do not acknowledge deletion while old WAL frames remain pinned"
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "Cleanup must not wait behind the foreground writer or live reader"
    );
    drop(foreground);
    reader.execute_batch("ROLLBACK").unwrap();
    compact(&maintenance).unwrap();
    assert_eq!(
        journal
            .db
            .query_row("SELECT value FROM deletion_probe", [], |row| row
                .get::<_, String>(0))
            .unwrap(),
        "new committed value"
    );
    assert_eq!(
        maintenance
            .db
            .query_row("PRAGMA busy_timeout", [], |row| row.get::<_, u32>(0))
            .unwrap(),
        3000
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn original_purge_is_fenced_restart_safe_and_erases_inputs_without_rebuilding_the_journal() {
    let state = tempfile::tempdir().unwrap();
    // Cleanup requires the canonical workspace path used in production.
    let work = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
    crate::workspace::git(work.path(), &["init"]).unwrap();
    fs::write(work.path().join("user-work.txt"), b"keep this work").unwrap();
    let runner = RunnerId::new();
    let file =
        PromptFile::from_bytes("private.mkv".into(), b"private input not for retention").unwrap();
    let command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1,
        "agent_spec":{"prompt":"Inspect","profile":ExecutionProfile::default(),"files":[file]}
    }))
    .unwrap();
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
        .route(
            "/api/session/active",
            get(move || {
                let mut sessions = serde_json::Map::new();
                if active_flag.load(Ordering::SeqCst) {
                    sessions.insert(native_id.clone(), json!({}));
                }
                async move { Json(json!({"data":sessions})) }
            }),
        )
        .route(
            "/api/session",
            get(move || {
                let data = if child_flag.load(Ordering::SeqCst) {
                    json!([{"id":"foreign-child"}])
                } else {
                    json!([])
                };
                async move { Json(json!({"data":data,"cursor":{"next":null}})) }
            }),
        )
        .route(
            "/api/session/{id}",
            get(move || {
                let response = if read_exists.load(Ordering::SeqCst) {
                    Json(json!({"data":native})).into_response()
                } else {
                    StatusCode::NOT_FOUND.into_response()
                };
                async move { response }
            })
            .delete(move || {
                delete_exists.store(false, Ordering::SeqCst);
                delete_count.fetch_add(1, Ordering::SeqCst);
                async { StatusCode::SERVICE_UNAVAILABLE } // Delete happened; confirmation was lost.
            }),
        )
        .route(
            "/api/session/{id}/{kind}",
            get(|| async { Json(json!({"data":[]})) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let registration = state.path().join("registration.json");
    fs::write(
        &registration,
        json!({"url":endpoint,"password":"test"}).to_string(),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let db_path = state.path().join("runner.sqlite3");
    let args = Args::parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--journal",
        db_path.to_str().unwrap(),
        "--opencode-registration",
        registration.to_str().unwrap(),
    ]);
    let journal = Journal::open(&db_path, "http://factory", runner).unwrap();
    let mut record = journal.receive(command.clone()).unwrap();
    record.agent = Some(
        serde_json::from_value(json!({
            "workspace":{"path":work.path(),"branch":"factory/test","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"session_attempted":true,"prompt_attempted":true,
            "input_prompt":"Original","input_batches":{files_digest(&[file.clone()]):[file]}
        }))
        .unwrap(),
    );
    record.reported = true;
    journal.save(&record).unwrap();
    crate::input_files::prepare(work.path(), command.id, "", &[file.clone()]).unwrap();
    let spool = state
        .path()
        .join("archive-blobs")
        .join(command.id.to_string());
    fs::create_dir_all(&spool).unwrap();
    fs::write(spool.join("a".repeat(64)), b"spooled copy").unwrap();
    let job = InputPurgeJob {
        request_id: RequestId::new(),
        ticket_id: TicketId::new(),
        runner_id: runner,
        commands: vec![InputPurgeCommand {
            id: command.id,
            root: command.id,
            ownership_epoch: 1,
            may_have_session: true,
        }],
    };
    assert!(
        discard(&journal, &args, job.clone()).await.is_err(),
        "An active session must retain its files"
    );
    assert_eq!(deletes.load(Ordering::SeqCst), 0);
    active.store(false, Ordering::SeqCst);
    children.store(true, Ordering::SeqCst);
    assert!(
        discard(&journal, &args, job.clone()).await.is_err(),
        "Do not cascade into an unscoped child"
    );
    assert_eq!(deletes.load(Ordering::SeqCst), 0);
    children.store(false, Ordering::SeqCst);
    assert!(
        discard(&journal, &args, job.clone()).await.is_err(),
        "Lost deletion confirmation must not acknowledge completion"
    );
    assert_eq!(deletes.load(Ordering::SeqCst), 1);
    assert!(!journal.record(command.id).unwrap().unwrap().inputs_purged);
    drop(journal);
    let journal = Journal::open(&db_path, "http://factory", runner).unwrap();
    discard(&journal, &args, job.clone()).await.unwrap();
    assert_eq!(deletes.load(Ordering::SeqCst), 1);
    let purged = journal.record(command.id).unwrap().unwrap();
    assert!(purged.inputs_purged && purged.command.agent_spec.unwrap().files.is_empty());
    assert!(!spool.exists());
    assert!(!work
        .path()
        .join(".factory-inputs")
        .join(command.id.to_string())
        .exists());
    assert_eq!(
        fs::read(work.path().join("user-work.txt")).unwrap(),
        b"keep this work"
    );
    let raw = fs::read(&db_path).unwrap();
    assert!(!raw
        .windows(file.data.len())
        .any(|window| window == file.data.as_bytes()));
    assert_eq!(
        fs::metadata(db_path.with_extension("sqlite3-wal"))
            .unwrap()
            .len(),
        0
    );
    let mut delivered_again = command.clone();
    delivered_again.state = CommandState::Failed;
    assert!(journal.receive(delivered_again).unwrap().inputs_purged);
    assert!(
        journal.receive(command).is_err(),
        "A purged command must never re-enter execution"
    );
    discard(&journal, &args, job).await.unwrap();
    assert_eq!(deletes.load(Ordering::SeqCst), 1);
    server.abort();
}
