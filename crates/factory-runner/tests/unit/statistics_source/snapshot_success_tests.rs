use super::*;
use crate::workspace::git;
use axum::extract::Query;
use std::collections::BTreeMap;

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn final_snapshot_ignores_external_paths_and_reads_literal_git_paths_at_its_original_boundary() {
    let temp=tempfile::tempdir().unwrap();
    let repo=temp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo,&["init","-b","main"]).unwrap();
    std::fs::write(repo.join("file [1].rs"),"one\ntwo\n").unwrap();
    git(&repo,&["add","--all"]).unwrap();
    git(&repo,&["-c","user.name=Test","-c","user.email=test@example.invalid",
        "-c","commit.gpgsign=false","commit","-m","original result"]).unwrap();
    let snapshot=git(&repo,&["rev-parse","HEAD"]).unwrap();
    let command:RunnerCommand=serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1
    })).unwrap();
    let bodies=Arc::new(Mutex::new(Vec::<ReportNativeStatistics>::new()));
    let captured=bodies.clone();
    let app=Router::new().route("/v1/runners/{runner}/commands/{id}/statistics-source",
        get(|Query(query):Query<BTreeMap<String,String>>|async move {
            assert_eq!(query["through"],"12345","A later continuation must not change this final event's paths");
            Json(json!({"ready":true,"paths":["/dev/shm/external","deleted.rs","file [1].rs"]}))
        }).put(move |Json(body):Json<ReportNativeStatistics>| {
            let captured=captured.clone();
            async move {captured.lock().unwrap().push(body);Json(true)}
        }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
    let journal=Journal::open(&temp.path().join("journal"),&endpoint,command.runner_id).unwrap();
    let mut record=journal.receive(command.clone()).unwrap();
    record.publication_notice=Some(PublicationNotice {unix_ms:12345,outcome:PublicationOutcome::Managed});
    journal.save(&record).unwrap();
    journal.save_publication(command.id,&crate::publication::Plan {
        snapshot:Some(snapshot.clone()),merger_target:None,recovery_failed_at:None,recovery_reported:false,
        checkout_preview:None,stream:command.stream_id,epoch:1,target:repo.clone(),
        repository:repo,branch:"main".into(),parent:snapshot.clone(),commit:snapshot,published:false,
    }).unwrap();
    journal.statistics_enqueue_source(&command,&command.session_id(),None).unwrap();
    let session=journal.statistics_session(1).unwrap().unwrap();
    let client=FactoryClient::new(&endpoint,"test-snapshot-success-token-at-least-32").unwrap();
    finalize(&client,&journal,&record,RegistrationId::new(),&session).await.unwrap();
    let bodies=bodies.lock().unwrap();
    assert_eq!(bodies.len(),1);
    assert_eq!(bodies[0].events.iter().flat_map(|event|event.files.iter().map(|file|file.path.as_str())).collect::<Vec<_>>(),
        ["deleted.rs","file [1].rs"]);
    assert!(!bodies[0].events[0].files[0].after_exists);
    assert_eq!(bodies[0].events[1].files[0].added,2);
    let done:bool=journal.db.query_row("SELECT final_done FROM statistics_sessions WHERE session_id=?1",
        [&session.id],|row|row.get(0)).unwrap();
    assert!(done,"Excluded external files must not strand the finalization cursor");
    server.abort();
}
