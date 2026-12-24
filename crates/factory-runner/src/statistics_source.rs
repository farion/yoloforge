//! Independent, incremental source import. Its failure never prevents prompt
//! delivery, command execution or ordinary transcript publication.
use crate::{Args,journal::{Journal,statistics::Session}};
use anyhow::{Context,Result};
use factory_core::*;
use factory_opencode::OpenCodeClient;
use factory_protocol::{client::FactoryClient,statistics::ReportNativeStatistics};

fn requires_report(caught_up:u64,active:u64,has_events:bool)->bool {
    caught_up==0 || active>0 || has_events
}

#[cfg(test)]
pub(crate) async fn flush(factory:&FactoryClient,client:&OpenCodeClient,journal:&Journal,command:&RunnerCommand,
    registration:RegistrationId,session:&str,parent:Option<&str>,mut after:u64)->Result<u64> {
    loop {
        let page=client.statistics_page(session,after).await?;
        if !page.events.is_empty() {
            let (events,summaries)=journal.measure_statistics(command,&page.events)?;
            drop(page.events);
            anyhow::ensure!(factory.report_native_statistics(command,registration,&ReportNativeStatistics {
                ownership_epoch:command.ownership_epoch,session_id:session.to_owned(),
                parent_session_id:parent.map(str::to_owned),observed_unix_ms:page.observed_unix_ms,
                active_unix_ms:page.active_unix_ms,events,summaries,
            }).await?,"Native statistics receipt missing");
        }
        after=page.after;
        if !page.more {return Ok(after);}
    }
}

pub(crate) async fn step(factory:&FactoryClient,journal:&Journal,args:&Args,registration:RegistrationId)->Result<()> {
    journal.statistics_discover()?;
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as u64;
    let Some(session)=journal.statistics_session(now)? else {return Ok(());};
    if !session.import_error.is_empty() {
        anyhow::ensure!(session.import_registration!=registration.to_string(),
            "Statistics import blocked: {}; cursor and local state retained, automatically rechecking after a source continuation or Factory registration renewal",
            session.import_error);
        journal.statistics_import_resumed(&session.id)?;
    }
    let record=journal.record(session.command)?.context("Statistics command missing")?;
    if record.inputs_purged {
        journal.statistics_retire_command(session.command)?;
        return Ok(());
    }
    let attempt=async {
        if session.parent.is_none() && !session.final_done && record.archive.finished && record.result.is_some()
            && factory_protocol::statistics::intent_snapshot_allowed(&record.command) {
            if let Some(notice)=&record.publication_notice {
                if journal.statistics_can_finalize(record.command.id,notice.unix_ms)? {
                    finalize(factory,journal,&record,registration,&session).await?;
                }
            }
        }
        let client=OpenCodeClient::from_registration(args.opencode_registration.as_ref().context("Statistics registration missing")?)?;
        let page=client.statistics_page(&session.id,session.after).await?;
        let (after,more)=(page.after,page.more);
        // caught_up is advanced only after the Factory receipt and the durable
        // local cursor have succeeded. Announce even an empty new parent once,
        // but an idle sampling clock alone is not a new statistics fact.
        if requires_report(session.caught_up,page.active_unix_ms,!page.events.is_empty()) {
            let (events,summaries)=tokio::task::block_in_place(||journal.measure_statistics(&record.command,&page.events))?;
            anyhow::ensure!(factory.report_native_statistics(&record.command,registration,&ReportNativeStatistics {
                ownership_epoch:record.command.ownership_epoch,session_id:session.id.clone(),
                parent_session_id:session.parent.clone(),observed_unix_ms:page.observed_unix_ms,
                active_unix_ms:page.active_unix_ms,events,summaries,
            }).await?,"Native statistics receipt missing");
        }
        drop(page.events);
        let (children,cursor)=client.session_children(&session.id,session.children_cursor.as_deref()).await?;
        if !more && cursor.is_none() && client.session(&session.id).await?.is_none() {
            // A successful durable log read may outlive its native projection.
            // Flush that last cursor before retiring the absent source. A new
            // command for this session re-enqueues it through the journal.
            journal.statistics_progress(&session,&record,after,now,&children,None,now)?;
            journal.statistics_retired(&session.id)?;
            return Ok(());
        }
        journal.statistics_progress(&session,&record,after,now+if more {1}else {1_000},
            &children,cursor.as_deref(),if more {0}else {now})?;
        Ok::<_,anyhow::Error>(())
    }.await;
    if let Err(error)=&attempt {
        if error.downcast_ref::<factory_protocol::client::ClientError>()
            .is_some_and(factory_protocol::client::ClientError::session_purging) {
            journal.statistics_retire_command(session.command)?;
            return Ok(());
        }
        if matches!(error.downcast_ref::<factory_protocol::client::ClientError>(),
            Some(factory_protocol::client::ClientError::Http {status,code,..})
                if matches!(status.as_u16(),400|403|413) || matches!(code,
                    Some(factory_protocol::ErrorCode::WorkOwnershipChanged|factory_protocol::ErrorCode::WorkTransitionRejected))) {
            // FactoryClient has already split every reducible page. Repeating
            // the remaining single scalar measurement cannot repair an ingress
            // limit smaller than the shared contract. Format/assignment
            // rejections likewise need a new source/registration, not a loop.
            journal.statistics_import_blocked(&session.id,registration,&format!("{error:#}"))?;
            return attempt;
        }
        // Keep the durable cursor unchanged, but give other sessions a turn.
        journal.statistics_progress(&session,&record,session.after,now+10_000,&[],session.children_cursor.as_deref(),0)?;
    }
    attempt
}

async fn finalize(factory:&FactoryClient,journal:&Journal,record:&crate::journal::Record,
    registration:RegistrationId,session:&Session)->Result<()> {
    // This only reads the immutable snapshot already saved by the Intent
    // workflow. No Chat path reaches either the plan or a Git command.
    let Some((repository,commit))=crate::publication::statistics_snapshot(journal,&record.command)? else {
        // A failed snapshot can still be recovered by the existing workflow.
        // Do not permanently seal statistics before that recovery completes.
        return Ok(());
    };
    let page=factory.native_statistics_paths(&record.command,registration,&session.final_after).await?;
    if !page.ready {return Ok(());}
    let paths=page.paths;
    let mut last=None;
    let mut files=Vec::new();
    let mut size=0;
    let mut missing=false;
    for path in &paths {
        let (content,complete)=tokio::task::block_in_place(||->Result<(Option<Vec<u8>>,bool)> {
            let tree=crate::workspace::git(&repository,&["ls-tree","-z",&commit,"--",&format!(":(literal){path}")])?;
            let object=match snapshot_entry(&tree)? {
                SnapshotEntry::Absent=>return Ok((None,true)),
                SnapshotEntry::Unsupported=>return Ok((None,false)),
                SnapshotEntry::Blob(object)=>object,
            };
            let length=crate::workspace::git(&repository,&["cat-file","-s",&object])?.parse::<u64>()?;
            if length>1024*1024 {return Ok((None,false));}
            Ok((Some(crate::workspace::statistics_blob(&repository,&object)?),true))
        })?;
        let length=content.as_ref().map_or(0,Vec::len);
        if size+length>1024*1024 && !files.is_empty() {break;}
        let complete=complete && length<=1024*1024;
        size+=if complete {length}else {0};
        missing|=!complete;
        files.push(factory_core::statistics_native::NativeStatisticFile {
            states:None,
            path:path.clone(),before:vec![],before_exists:false,
            after_exists:content.is_some() || !complete,after:if complete {content.unwrap_or_default()}else {vec![]},complete,
        });
        last=Some(path.clone());
    }
    if !files.is_empty() {
        let native=vec![factory_core::statistics_native::NativeStatisticEvent {
            sequence:session.final_page+1,origin:record.command.id.to_string(),
            at_ms:record.publication_notice.as_ref().context("Statistics publication boundary missing")?.unix_ms,
            kind:"intent.final".into(),tool_id:None,wait_id:None,message_id:None,
            file_order:record.publication_notice.as_ref().unwrap().unix_ms.saturating_mul(1000)+999,
            missing_files:missing,files,
        }];
        let (events,summaries)=journal.measure_statistics(&record.command,&native)?;
        drop(native);
        anyhow::ensure!(factory.report_native_statistics(&record.command,registration,&ReportNativeStatistics {
            ownership_epoch:record.command.ownership_epoch,session_id:session.id.clone(),parent_session_id:None,
            observed_unix_ms:record.publication_notice.as_ref().unwrap().unix_ms,
            active_unix_ms:0,
            events,summaries,
        }).await?,"Final statistics receipt missing");
    }
    let done=paths.len()<64 && last.as_ref()==paths.last();
    journal.statistics_final_progress(session,last.as_deref().unwrap_or(&session.final_after),done)?;
    Ok(())
}

#[derive(Debug,PartialEq,Eq)]
enum SnapshotEntry {Absent,Blob(String),Unsupported}
fn snapshot_entry(tree:&str)->Result<SnapshotEntry> {
    if tree.is_empty() {return Ok(SnapshotEntry::Absent);}
    let header=tree.split_once('\t').context("Invalid statistics tree entry")?.0;
    let mut fields=header.split_whitespace();
    let mode=fields.next().context("Missing statistics tree mode")?;
    let kind=fields.next().context("Missing statistics tree kind")?;
    let object=fields.next().context("Missing statistics tree object")?;
    anyhow::ensure!(valid_git_oid(object),"Invalid statistics tree object");
    if kind!="blob" || !matches!(mode,"100644"|"100755") {return Ok(SnapshotEntry::Unsupported);}
    Ok(SnapshotEntry::Blob(object.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router,Json,routing::{get,put},response::IntoResponse};
    use std::sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}};
    use serde_json::json;
    #[test]
    fn idle_statistics_pages_stop_after_the_first_receipt_without_suppressing_new_work() {
        assert!(requires_report(0,0,false),"A new parent needs a durable Factory binding");
        for caught_up in [1,1000,u64::MAX] {
            assert!(!requires_report(caught_up,0,false),"A later idle sampling clock is not new work");
            assert!(requires_report(caught_up,1,false),"Live execution observation must advance");
            assert!(requires_report(caught_up,0,true),"New facts, including wait boundaries, must be delivered");
        }
        assert!(requires_report(0,0,false),"A failed first receipt leaves the catch-up cursor unset");
    }
    #[tokio::test]
    async fn statistics_413_splits_actual_serialized_measurements_without_repeating_the_same_page() {
        use factory_protocol::statistics::MeasuredEvent;
        use factory_core::statistics_measurements::FileMeasurement;
        let command:RunnerCommand=serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
        })).unwrap();
        let attempts=Arc::new(Mutex::new(Vec::new()));
        let receipts=Arc::new(Mutex::new(std::collections::BTreeMap::new()));
        let sent=attempts.clone();let saved=receipts.clone();
        const LIMIT:usize=1500;
        let app=Router::new().route("/v1/runners/{runner}/commands/{id}/statistics-source",put(move |Json(body):Json<ReportNativeStatistics>| {
            let sent=sent.clone();let saved=saved.clone();
            async move {
                let bytes=serde_json::to_vec(&body).unwrap();
                sent.lock().unwrap().push(bytes.clone());
                if bytes.len()>LIMIT {return axum::http::StatusCode::PAYLOAD_TOO_LARGE.into_response();}
                for event in body.events {
                    let value=serde_json::to_vec(&event).unwrap();
                    if let Some(previous)=saved.lock().unwrap().insert((event.sequence,event.part),value.clone()) {assert_eq!(previous,value);}
                }
                Json(true).into_response()
            }
        }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint=format!("http://{}",listener.local_addr().unwrap());
        let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
        let factory=FactoryClient::new(&endpoint,"test-compact-measurements-token-at-least-32").unwrap();
        let body=ReportNativeStatistics {ownership_epoch:1,session_id:command.session_id(),parent_session_id:None,
            observed_unix_ms:10,active_unix_ms:0,summaries:vec![],events:(1..=8).map(|sequence|MeasuredEvent {
                sequence,part:0,at_ms:sequence,kind:"session.file.boundary".into(),origin:String::new(),
                tool_id:Some(format!("tool-{sequence}")),wait_id:None,file_order:sequence*1000,message_id:None,missing_files:false,
                files:vec![FileMeasurement {path:format!("file-{sequence}.rs"),before_hash:format!("1:{}","0".repeat(64)),
                    after_hash:format!("1:{}","1".repeat(64)),before_exists:true,after_exists:true,complete:true,binary:false,added:1,removed:0}],
            }).collect()};
        assert!(factory.report_native_statistics(&command,RegistrationId::new(),&body).await.unwrap());
        assert_eq!(receipts.lock().unwrap().len(),8);
        let attempts=attempts.lock().unwrap();
        assert!(attempts.first().unwrap().len()>LIMIT);
        assert!(attempts.iter().skip(1).all(|page|page!=&attempts[0]),"A 413 must change the next request");
        assert!(attempts.iter().any(|page|page.len()<=LIMIT));
        server.abort();
    }

    #[tokio::test(flavor="multi_thread",worker_threads=2)]
    async fn statistics_irreducible_413_keeps_cursor_and_durable_error_until_registration_renewal() {
        use clap::Parser;
        let directory=tempfile::tempdir().unwrap();
        let runner=RunnerId::new();
        let command:RunnerCommand=serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
        })).unwrap();
        let source=command.session_id();
        let denied=Arc::new(AtomicBool::new(true));let deny=denied.clone();
        let attempts=Arc::new(std::sync::atomic::AtomicUsize::new(0));let requests=attempts.clone();
        let app=Router::new()
            .route("/api/session",get(||async {Json(json!({"data":[],"cursor":{"next":null}}))}))
            .route("/factory-statistics",get(move || {let source=source.clone();async move {
                Json(json!({"after":7,"more":false,"sampled_at":10,"events":[
                    {"type":"session.execution.started","created":10,"durable":{"seq":7},"data":{"sessionID":source}}]}))
            }}))
            .route("/v1/runners/{runner}/commands/{id}/statistics-source",put(move || {
                let deny=deny.clone();let requests=requests.clone();async move {
                    requests.fetch_add(1,Ordering::SeqCst);
                    if deny.load(Ordering::SeqCst) {axum::http::StatusCode::PAYLOAD_TOO_LARGE.into_response()}
                    else {Json(true).into_response()}
                }
            }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint=format!("http://{}",listener.local_addr().unwrap());
        let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
        let registration=directory.path().join("registration");
        std::fs::write(&registration,json!({"url":endpoint,"password":"test"}).to_string()).unwrap();
        let mut args=Args::parse_from(["runner","--id",&runner.to_string(),"--name","test","--server",&endpoint]);
        args.opencode_registration=Some(registration);
        let path=directory.path().join("journal");
        let journal=Journal::open(&path,&endpoint,runner).unwrap();
        let mut record=journal.receive(command.clone()).unwrap();
        record.agent=Some(serde_json::from_value(json!({
            "workspace":{"path":"/retained","branch":"retained","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"prompt_attempted":true,"session_attempted":true
        })).unwrap());
        journal.save(&record).unwrap();
        let factory=FactoryClient::new(&endpoint,"test-irreducible-statistics-at-least-32").unwrap();
        let lease=RegistrationId::new();
        assert!(step(&factory,&journal,&args,lease).await.is_err());
        assert_eq!(attempts.load(Ordering::SeqCst),1);
        drop(journal);
        let journal=Journal::open(&path,&endpoint,runner).unwrap();
        assert!(step(&factory,&journal,&args,lease).await.unwrap_err().to_string().contains("registration renewal"));
        assert_eq!(attempts.load(Ordering::SeqCst),1);
        assert_eq!(journal.statistics_cursor(&command.session_id()).unwrap(),0);
        denied.store(false,Ordering::SeqCst);
        step(&factory,&journal,&args,RegistrationId::new()).await.unwrap();
        assert_eq!(attempts.load(Ordering::SeqCst),2);
        assert_eq!(journal.statistics_cursor(&command.session_id()).unwrap(),7);
        server.abort();
    }
    #[tokio::test(flavor="multi_thread",worker_threads=2)]
    async fn absent_native_source_is_retired_only_after_its_remaining_events_are_received() {
        use clap::Parser;
        let directory=tempfile::tempdir().unwrap();
        let runner=RunnerId::new();
        let command:RunnerCommand=serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1
        })).unwrap();
        let session=command.session_id();
        let source=session.clone();
        let receipts=Arc::new(Mutex::new(Vec::new()));
        let received=receipts.clone();
        let app=Router::new()
            .route("/api/session",get(||async {Json(json!({"data":[],"cursor":{"next":null}}))}))
            .route("/factory-statistics",get(move || {
                let session=source.clone();
                async move {Json(json!({"after":7,"more":false,"sampled_at":10,"events":[{
                    "type":"session.execution.started","created":10,"durable":{"seq":7},"data":{"sessionID":session}
                }]}))}
            }))
            .route("/v1/runners/{runner}/commands/{id}/statistics-source",put(move |Json(body):Json<ReportNativeStatistics>| {
                let received=received.clone();
                async move {received.lock().unwrap().push(body);Json(true)}
            }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint=format!("http://{}",listener.local_addr().unwrap());
        let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
        let registration=directory.path().join("registration.json");
        std::fs::write(&registration,json!({"url":endpoint,"password":"test"}).to_string()).unwrap();
        let mut args=Args::parse_from(["runner","--id",&runner.to_string(),"--name","test","--server",&endpoint]);
        args.opencode_registration=Some(registration);
        let path=directory.path().join("journal");
        let journal=Journal::open(&path,&endpoint,runner).unwrap();
        let mut record=journal.receive(command.clone()).unwrap();
        record.agent=Some(serde_json::from_value(json!({
            "workspace":{"path":"/retained","branch":"retained","base_commit":"a".repeat(40)},
            "endpoint":endpoint,"prompt_attempted":true,"session_attempted":true
        })).unwrap());
        journal.save(&record).unwrap();
        let factory=FactoryClient::new(&endpoint,"statistics-test-token-at-least-32").unwrap();
        step(&factory,&journal,&args,RegistrationId::new()).await.unwrap();
        assert_eq!(journal.statistics_cursor(&session).unwrap(),7);
        assert!(journal.statistics_session(u64::MAX-1).unwrap().is_none());
        assert_eq!(receipts.lock().unwrap().len(),1);
        drop(journal);
        let journal=Journal::open(&path,&endpoint,runner).unwrap();
        assert!(journal.statistics_session(u64::MAX-1).unwrap().is_none(),"Retirement must survive restart");
        assert_eq!(journal.record(command.id).unwrap().unwrap().agent.unwrap().workspace.path,"/retained");
        server.abort();
    }
    #[test]
    fn statistics_final_tree_distinguishes_deletion_regular_binary_and_nonregular_objects() {
        let oid="a".repeat(40);
        assert_eq!(snapshot_entry("").unwrap(),SnapshotEntry::Absent);
        for mode in ["100644","100755"] {
            assert_eq!(snapshot_entry(&format!("{mode} blob {oid}\tfile.bin\0")).unwrap(),SnapshotEntry::Blob(oid.clone()));
        }
        for (mode,kind) in [("120000","blob"),("040000","tree"),("160000","commit")] {
            assert_eq!(snapshot_entry(&format!("{mode} {kind} {oid}\tpath\0")).unwrap(),SnapshotEntry::Unsupported);
        }
        assert!(snapshot_entry("100644 blob --option\tfile\0").is_err());
        assert!(snapshot_entry("broken").is_err());
    }
    #[tokio::test]
    async fn statistics_source_flush_does_not_acknowledge_before_the_durable_receipt() {
        let command=RunnerCommand {id:CommandId::new(),intent_key:None,stream_id:StreamId::new(),
            runner_id:RunnerId::new(),ownership_epoch:1,kind:CommandKind::RunAgent,state:CommandState::Succeeded,
            result:None,workspace_spec:None,agent_spec:None,agent_progress:None,created_unix_ms:1};
        let session=command.session_id();
        let native_session=session.clone();
        let receipts=Arc::new(Mutex::new(Vec::new()));
        let received=receipts.clone();
        let deny=Arc::new(AtomicBool::new(true));
        let reject=deny.clone();
        let router=Router::new()
            .route("/factory-statistics",get(move || {
                let session=native_session.clone();
                async move {Json(json!({"after":2,"more":false,"events":[
                    {"type":"session.execution.started","created":10,"durable":{"seq":1},"data":{"sessionID":session}},
                    {"type":"session.tool.success","created":20,"durable":{"seq":2},"data":{"sessionID":session,"id":"shell"},
                        "metadata":{"factory_statistics":{"files":[
                            {"path":"a.rs","before":"610a","after":"610a620a"}],"missing":false}}}
                ]}))}
            }))
            .route("/v1/runners/{runner}/commands/{id}/statistics-source",put(move |Json(body):Json<ReportNativeStatistics>| {
                let reject=reject.clone();let received=received.clone();
                async move {
                    if reject.load(Ordering::SeqCst) {return Json(false).into_response();}
                    received.lock().unwrap().push(body);
                    Json(true).into_response()
                }
            }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint=format!("http://{}",listener.local_addr().unwrap());
        let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
        let native=OpenCodeClient::from_credentials(endpoint.clone(),"statistics-test".into()).unwrap();
        let factory=FactoryClient::new(&endpoint,"test-statistics-token-0123456789abcdef").unwrap();
        let registration=RegistrationId::new();
        let directory=tempfile::tempdir().unwrap();
        let journal=Journal::open(&directory.path().join("journal"),&endpoint,command.runner_id).unwrap();
        assert!(flush(&factory,&native,&journal,&command,registration,&session,None,0).await.is_err());
        assert!(receipts.lock().unwrap().is_empty());
        deny.store(false,Ordering::SeqCst);
        assert_eq!(flush(&factory,&native,&journal,&command,registration,&session,None,0).await.unwrap(),2);
        let receipts=receipts.lock().unwrap();
        assert_eq!(receipts.len(),1);
        assert_eq!(receipts[0].events[1].files[0].added,1);
        assert_eq!(receipts[0].events[1].files[0].removed,0);
        let wire=serde_json::to_string(&receipts[0]).unwrap();
        for forbidden in ["\"610a\"","\"610a620a\"","\"before\"","\"after\"","\"states\"","\"lines\""] {
            assert!(!wire.contains(forbidden));
        }
        assert_eq!(receipts[0].session_id,session);
        server.abort();
    }
}
