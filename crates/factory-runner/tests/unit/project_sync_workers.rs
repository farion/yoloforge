use super::*;
use factory_platform::checkout as git_checkout;
use std::sync::atomic::{AtomicBool,AtomicUsize,Ordering};

#[test]
fn repair_completion_resumes_every_paused_lane_but_status_feedback_does_not() {
    let project=wire::Project {id:ProjectId::new(),branch:"main".into(),local:vec![],personal:vec![],
        legacy:None,external:None,initialize:false,authoritative:true,state:wire::State::default()};
    let mut input=Input {project,checkout:Some(wire::RunnerCheckout {project:ProjectId::new(),runner:RunnerId::new(),
        seen_ms:0,request:None,error:None,repair_command:Some(CommandId::new()),
        report:wire::TargetReport {name:"test".into(),path:"/checkout".into(),commit:None,
            phase:wire::TargetPhase::Waiting,auto_submit_at_ms:None}}),reconnect:0};
    for lane in [Lane::Cache,Lane::Checkout,Lane::Personal("/personal".into())] {
        let before=identity(&input,&lane);
        input.checkout.as_mut().unwrap().seen_ms+=1;
        input.project.state.revision+=1;
        assert_eq!(identity(&input,&lane),before,"status metadata is not new Git work");
        let repair=input.checkout.as_mut().unwrap().repair_command.take();
        assert_ne!(identity(&input,&lane),before,"repair completion wakes {lane:?}");
        input.checkout.as_mut().unwrap().repair_command=repair;
    }
}

#[tokio::test(flavor="multi_thread")]
async fn broken_checkout_and_stalled_external_tls_do_not_block_internal_project_delivery() {
    use axum::{routing::{get,put,post},Json,Router,extract::Query};
    use clap::Parser;
    let directory=tempfile::tempdir().unwrap();
    let root=directory.path().canonicalize().unwrap();
    let source=root.join("source");
    git_checkout::prepare(source.to_str().unwrap(),"main").unwrap();
    git_checkout::git(&source,&["-c","user.name=Test","-c","user.email=test@example.invalid","commit","--allow-empty","-m","base"]).unwrap();
    let head=git_checkout::current(source.to_str().unwrap()).unwrap().unwrap();
    let healthy=ProjectId::new();let bad=ProjectId::new();
    for id in [healthy,bad] {
        let cache=repo(&root,id).unwrap();
        init(&cache,&head).unwrap();
        fetch(&cache,&source,&format!("{head}:refs/heads/main")).unwrap();
        git_checkout::git(&cache,&["update-ref",APPLIED,&head]).unwrap();
    }
    let main=root.join(".project-main").join(healthy.to_string());
    fs::create_dir_all(main.parent().unwrap()).unwrap();
    git_checkout::git(&source,&["clone","--",&crate::workspace::git_path(&source).unwrap(),
        &crate::workspace::git_path(&main).unwrap()]).unwrap();
    let broken=root.join(".project-main").join(bad.to_string());
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join(".git"),"invalid gitdir").unwrap();
    let external_listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let external_url=format!("https://{}/repository",external_listener.local_addr().unwrap());
    let (tls_started,mut tls_waiting)=tokio::sync::mpsc::unbounded_channel();
    let (release,released)=tokio::sync::oneshot::channel();
    let external=tokio::spawn(async move {
        let (socket,_)=external_listener.accept().await.unwrap();
        tls_started.send(()).unwrap();
        released.await.unwrap();
        drop(socket);
    });
    let runner=RunnerId::new();let registration=RegistrationId::new();
    let make=|id,external|wire::Project {id,external,branch:"main".into(),local:vec![],personal:vec![],legacy:None,
        initialize:false,authoritative:true,state:wire::State {head:Some(head.clone()),..Default::default()}};
    let projects=vec![make(bad,None),make(healthy,Some(external_url))];
    let cursor=RequestId::new();
    let (events,event_cursor)=watch::channel(cursor);
    let requested=Arc::new(AtomicBool::new(false));
    let request=RequestId::new();
    let (finished,mut completions)=tokio::sync::mpsc::unbounded_channel();
    let reports=Arc::new(AtomicUsize::new(0));
    let (delivered,mut delivery)=tokio::sync::mpsc::unbounded_channel();
    let mut app=Router::new()
        .route(&format!("/v1/runners/{runner}/sync-events"),get(
            move |Query(query):Query<BTreeMap<String,String>>|{
                let mut event_cursor=event_cursor.clone();
                async move {
                    if let Some(after)=query.get("after") {
                        event_cursor.wait_for(|cursor|cursor.to_string()!=*after).await.unwrap();
                    }
                    let current=*event_cursor.borrow();
                    Json(current)
                }
            }))
        .route(&format!("/v1/runners/{runner}/project-sync"),get(move || {
            let projects=projects.clone();async move {Json(projects)}
        }))
        .route(&format!("/v1/runners/{runner}/checkouts"),get({
            let requested=requested.clone();let main=main.clone();
            move || {
                let rows=if requested.load(Ordering::SeqCst) {vec![wire::RunnerCheckout {
                    project:healthy,runner,seen_ms:0,request:Some(request),error:None,repair_command:None,
                    report:wire::TargetReport {name:"test".into(),path:main.to_str().unwrap().into(),commit:None,
                        phase:wire::TargetPhase::Waiting,auto_submit_at_ms:None},
                }]} else {vec![]};
                async move {Json(rows)}
            }
        }))
        .route(&format!("/v1/runners/{runner}/sync/{healthy}/checkout/{request}"),post(move || {
            let _=finished.send(());async {Json(())}
        }));
    for id in [healthy,bad] {
        app=app.route(&format!("/v1/runners/{runner}/project-sync/{id}"),post(||async {Json(())}))
            .route(&format!("/v1/runners/{runner}/project-sync/{id}/activity"),post(||async {Json(())}))
            .route(&format!("/v1/runners/{runner}/sync/{id}/checkout"),put({
                let reports=reports.clone();let delivered=delivered.clone();
                move |Json(report):Json<wire::TargetReport>|{
                    if id==healthy {
                        reports.fetch_add(1,Ordering::SeqCst);
                        if report.phase==wire::TargetPhase::Current {let _=delivered.send(());}
                    }
                    async {Json(())}
                }
            }));
    }
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client=FactoryClient::new(&format!("http://{}",listener.local_addr().unwrap()),&"x".repeat(32)).unwrap();
    let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap();});
    let mut args=Args::parse_from(["factory-runner","--id",&runner.to_string(),"--name","test"]);
    args.workspace_root=Some(root.clone());
    let (_connection,status)=watch::channel(None);
    let worker=tokio::spawn(async move {maintain(&client,&args,registration,&root.join("unused.sqlite3"),status).await;});
    tokio::time::timeout(std::time::Duration::from_secs(5),tls_waiting.recv()).await.unwrap().unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5),delivery.recv()).await.unwrap().unwrap();
    let count=reports.load(Ordering::SeqCst);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(reports.load(Ordering::SeqCst),count,"idle healthy projects are not scanned on another lane's failures");
    requested.store(true,Ordering::SeqCst);
    events.send_replace(RequestId::new());
    tokio::time::timeout(std::time::Duration::from_secs(3),completions.recv()).await.unwrap().unwrap();
    release.send(()).unwrap();
    external.await.unwrap();
    worker.abort();
    let _=worker.await;
    server.abort();
}
