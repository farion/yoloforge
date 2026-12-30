#[test]
fn stateless_factory_merger_only_grants_exact_git_commands_for_pinned_inputs() {
    let base="a".repeat(40);
    let source="b".repeat(64);
    let policy=super::merger_permissions(&[&base,&source]).unwrap();
    let rules=policy.as_array().unwrap();
    assert_eq!(rules[0],serde_json::json!({"action":"*","resource":"*","effect":"deny"}));
    let mut shell=Vec::new();
    for rule in &rules[1..] {
        assert_eq!(rule["effect"],"allow");
        match rule["action"].as_str().unwrap() {
            "shell"=>shell.push(rule["resource"].as_str().unwrap()),
            "read"|"glob"|"grep"|"edit"|"write"|"patch"|"apply_patch"=>(),
            other=>panic!("Unexpected Merger capability: {other}"),
        }
    }
    for command in &shell {
        assert!(command.starts_with("git "));
        assert!(command.bytes().all(|c|c.is_ascii_alphanumeric() || matches!(c,b'-'|b' ')));
    }
    for oid in [&base,&source] {
        assert!(shell.contains(&format!("git merge --no-edit {oid}").as_str()));
    }
    assert!(shell.contains(&"git add -u") && shell.contains(&"git commit --no-edit"));
    for forbidden in ["sh .factory/validate.sh","python3 -m unittest","git push",
        "git status --short && python3 test.py","git merge --no-edit HEAD"] {
        assert!(!shell.contains(&forbidden));
    }
    assert!(super::merger_permissions(&["*"]).is_err());
}

#[test]
fn orchestrator_first_start_creates_its_owned_directory_hierarchy_and_preserves_it() {
    let root=tempfile::tempdir().unwrap();
    let directory=root.path().join("factory-control").join("model-profile");
    let (plugin,grants)=super::orchestrator_directories(&directory).unwrap();
    for path in [directory.parent().unwrap(),directory.as_path(),plugin.as_path(),grants.as_path()] {
        assert!(path.is_dir());
        factory_platform::ensure_private(path).unwrap();
    }
    std::fs::write(grants.join("retained.json"),"original grant").unwrap();
    assert_eq!(super::orchestrator_directories(&directory).unwrap(),(plugin,grants.clone()));
    assert_eq!(std::fs::read_to_string(grants.join("retained.json")).unwrap(),"original grant");
}

#[tokio::test]
async fn orchestrator_resumes_accepted_input_without_replaying_or_interrupting_work() {
    use axum::{extract::State,http::{Method,StatusCode,Uri},response::IntoResponse,Json,Router};
    use factory_opencode::InteractiveTurn;
    use serde_json::{json,Value};
    use std::sync::Mutex;
    struct Native {
        inbox: Option<Value>, active: bool, delivered: bool,
        question: Option<&'static str>, failed_read: Option<&'static str>,
        lose_receipt: bool, wakes: usize,
    }
    async fn native(State(state): State<Arc<Mutex<Native>>>, method: Method, uri: Uri,
        body: axum::body::Bytes) -> axum::response::Response {
        let mut state=state.lock().unwrap();
        let path=uri.path();
        if method==Method::GET {
            if state.failed_read.is_some_and(|suffix|path.ends_with(suffix)) {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
            let data=match path {
                "/api/session/ses_orchestrator/inbox"=>json!(state.inbox.iter().collect::<Vec<_>>()),
                "/api/session/active"=>if state.active {json!({"ses_orchestrator":{}})} else {json!({})},
                "/api/session/ses_orchestrator/form"|"/api/session/ses_orchestrator/permission"=>{
                    if state.question.is_some_and(|kind|path.ends_with(kind)) {json!([{"id":"waiting"}])}
                    else {json!([])}
                },
                "/api/session/ses_orchestrator/message/msg_orchestrator"=>{
                    if !state.delivered {return StatusCode::NOT_FOUND.into_response();}
                    json!({"id":"msg_orchestrator","type":"user","text":"evaluate intent","time":{"created":100}})
                },
                "/api/session/ses_orchestrator/message"=>json!([]),
                "/api/session/ses_orchestrator"=>json!({"id":"ses_orchestrator",
                    "time":{"busy":110,"idle":if state.active {0} else {200}},
                    "outcome":if state.delivered && !state.active {Some("succeeded")} else {None}}),
                _=>panic!("Unexpected native read: {path}"),
            };
            return Json(json!({"data":data})).into_response();
        }
        assert!(!state.active && state.question.is_none(),"Never interrupt active work or skip user input");
        let body:Value=serde_json::from_slice(&body).unwrap();
        assert_eq!(body["delivery"],"steer");
        let item=state.inbox.take().expect("Wake only an existing native input");
        assert_eq!(item["id"],"msg_orchestrator");
        if method==Method::POST {
            assert_eq!(path,"/api/session/ses_orchestrator/prompt");
            assert_eq!(body["id"],item["id"]);
            assert_eq!(body["text"],item["payload"]["text"]);
            assert_eq!(body["resume"],true);
            assert_eq!(item["delivery"],"steer","Same-mode recovery uses native ID deduplication");
        } else {
            assert_eq!(method,Method::PATCH);
            assert_eq!(path,"/api/session/ses_orchestrator/inbox/msg_orchestrator");
            assert_eq!(item["delivery"],"queue");
        }
        state.wakes+=1;
        state.delivered=true;
        state.active=true;
        if state.lose_receipt {return StatusCode::SERVICE_UNAVAILABLE.into_response();}
        if method==Method::PATCH {return StatusCode::NO_CONTENT.into_response();}
        Json(json!({"data":item})).into_response()
    }
    for delivery in ["steer","queue"] {
        for scenario in ["idle","active","form","permission","foreign","inbox_failed","active_failed","lost_receipt"] {
            let state=Arc::new(Mutex::new(Native {
                inbox:Some(json!({"id":if scenario=="foreign" {"msg_other"} else {"msg_orchestrator"},
                    "type":"user","delivery":delivery,"payload":{"text":"evaluate intent"}})),
                active:scenario=="active",delivered:false,
                question:match scenario {"form"=>Some("form"),"permission"=>Some("permission"),_=>None},
                failed_read:match scenario {"inbox_failed"=>Some("/inbox"),"active_failed"=>Some("/active"),_=>None},
                lose_receipt:scenario=="lost_receipt",wakes:0,
            }));
            let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url=format!("http://{}",listener.local_addr().unwrap());
            let client=OpenCodeClient::from_credentials(url.clone(),"test".into()).unwrap();
            let app=Router::new().fallback(native).with_state(state.clone());
            let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
            let result=super::orchestrator_turn(&client,"ses_orchestrator","msg_orchestrator").await;
            let blocked=matches!(scenario,"active"|"form"|"permission"|"foreign"|"inbox_failed"|"active_failed");
            assert_eq!(state.lock().unwrap().wakes,usize::from(!blocked),"{delivery}: {scenario}");
            match scenario {
                "inbox_failed"|"active_failed"|"lost_receipt"=>assert!(result.is_err(),"{scenario}"),
                "active"=>assert_eq!(result.unwrap(),InteractiveTurn::Delivering),
                "form"|"permission"=>assert_eq!(result.unwrap(),InteractiveTurn::NeedsInput),
                "foreign"=>assert_eq!(result.unwrap(),InteractiveTurn::Recovering),
                _=>assert_eq!(result.unwrap(),InteractiveTurn::Working),
            }
            if scenario!="foreign" {
                {
                    let mut state=state.lock().unwrap();
                    if blocked {state.active=false;}
                    state.question=None;
                    state.failed_read=None;
                    state.lose_receipt=false;
                }
                // A fresh worker/client retains the exact accepted input.
                let client=OpenCodeClient::from_credentials(url,"test".into()).unwrap();
                for _ in 0..2 {
                    assert_eq!(super::orchestrator_turn(&client,"ses_orchestrator","msg_orchestrator")
                        .await.unwrap(),InteractiveTurn::Working,"{delivery}: {scenario}");
                    assert_eq!(state.lock().unwrap().wakes,1,"Only one turn may start");
                }
                state.lock().unwrap().active=false;
                assert_eq!(super::orchestrator_turn(&client,"ses_orchestrator","msg_orchestrator")
                    .await.unwrap(),InteractiveTurn::Succeeded);
                assert_eq!(state.lock().unwrap().wakes,1,"Completed input is never replayed");
            }
            server.abort();
        }
    }
    let source=include_str!("../../../src/factory_sessions/orchestrator.rs");
    let runtime=source.split("async fn run_orchestrator(").nth(1).unwrap()
        .split("#[derive(Default)]").next().unwrap();
    assert!(runtime.contains("orchestrator_turn(client,&session,&message)"));
}

#[test]
fn orchestrator_retains_model_answer_or_concrete_native_error_without_git() {
    let response=serde_json::json!([
        {"id":"prompt","type":"user","text":"name this"},
        {"id":"interim","type":"assistant","text":"interim"},
        {"id":"answer","type":"assistant","content":[{"type":"text","text":"{\"intent_title\":\"Factory Orchestrator\"}"}]},
        {"id":"idle","type":"idle","outcome":"succeeded"}
    ]);
    assert_eq!(super::orchestrator_result(response.as_array().unwrap(),true),
        "{\"intent_title\":\"Factory Orchestrator\"}");
    let error=serde_json::json!([
        {"type":"idle","outcome":"failed","error":{"message":"Provider rejected the selected model"}}
    ]);
    assert_eq!(super::orchestrator_result(error.as_array().unwrap(),false),
        "Provider rejected the selected model");
    let source=include_str!("../../../src/factory_sessions/orchestrator.rs");
    let runtime=source.split("async fn run_orchestrator(").nth(1).unwrap()
        .split("#[derive(Default)]").next().unwrap();
    for forbidden in ["prepare(", "git(", "configure(store", "sync_questions(", "mcp_gateway"] {
        assert!(!runtime.contains(forbidden), "{forbidden}");
    }
    assert!(runtime.contains("configure_orchestrator("));
    assert!(runtime.contains("orchestrator_result(&messages,success)"));
}

#[test]
fn storage_and_contract_errors_are_not_reported_as_connection_loss() {
    use factory_core::CommandKind;
    let internal=anyhow::anyhow!("tickets_status_check rejected integration_agent_merge")
        .context("Merger receipt");
    assert_eq!(super::execution_failure_blocker(&internal,CommandKind::RunAgent,false),"internal_failure");
    let observation:anyhow::Error=factory_opencode::ObservationReadFailed("connection refused".into()).into();
    assert_eq!(super::execution_failure_blocker(&observation,CommandKind::RunAgent,false),"opencode_unavailable");
    assert_eq!(super::execution_failure_blocker(&internal,CommandKind::PrepareWorkspace,false),"workspace_failed");
    assert_eq!(super::execution_failure_blocker(&internal,CommandKind::RunAgent,true),"claude_agent_unconfigured");
}

#[test]
fn archive_batches_keep_full_live_tail_and_the_added_prompt_within_message_limit() {
    let messages=(0..17).map(|id|serde_json::json!({"id":format!("msg_{id}"),"text":"native"}))
        .collect::<Vec<_>>();
    let batches=super::archive_batches("ses_integrator",46,1,messages.clone(),true,8*1024*1024).unwrap();
    assert_eq!(batches.iter().map(|b|b.messages.len()).collect::<Vec<_>>(),vec![16,1]);
    assert_eq!(batches.iter().map(|b|b.revision).collect::<Vec<_>>(),vec![47,48]);
    assert!(!batches[0].final_scan_complete);
    assert!(batches[1].final_scan_complete);
    assert_eq!(batches.into_iter().flat_map(|b|b.messages).collect::<Vec<_>>(),messages);
}

#[test]
fn archive_batches_bound_encoded_bytes_without_dropping_or_truncating_native_messages() {
    let messages=(0..5).map(|id|serde_json::json!({"id":id,"text":"ä\\\"\n".repeat(12)}))
        .collect::<Vec<_>>();
    let batches=super::archive_batches("ses_integrator",9,1,messages.clone(),false,400).unwrap();
    assert!(batches.len()>1);
    for batch in &batches {
        assert!(serde_json::to_vec(batch).unwrap().len()<=400);
        assert!(!batch.final_scan_complete);
    }
    assert_eq!(batches.into_iter().flat_map(|b|b.messages).collect::<Vec<_>>(),messages);
    let too_large=serde_json::json!({"id":"large","text":"x".repeat(500)});
    assert!(super::archive_batches("ses_integrator",0,1,vec![too_large],false,400).is_err());
}

#[test]
fn archive_batches_empty_final_page_still_acknowledges_completion() {
    let batches=super::archive_batches("ses_integrator",46,1,vec![],true,400).unwrap();
    assert_eq!(batches.len(),1);
    assert_eq!(batches[0].revision,47);
    assert!(batches[0].messages.is_empty());
    assert!(batches[0].final_scan_complete);
}

#[tokio::test]
async fn native_archive_keeps_prompt_before_answer_even_outside_the_live_page() {
    use super::*;
    use axum::{routing::get,Json,Router};
    use serde_json::json;
    use std::sync::atomic::AtomicUsize;
    let prompt=json!({"id":"msg_current","type":"user","text":"Bitte ändern",
        "metadata":{"factory_files":["native-attachment"]},"time":{"created":1}});
    let native=prompt.clone();
    let reads=Arc::new(AtomicUsize::new(0));
    let observed=reads.clone();
    let router=Router::new().route("/api/session/ses_engineer/message/msg_current",get(move || {
        let native=native.clone();
        observed.fetch_add(1,Ordering::SeqCst);
        async move {Json(json!({"data":native}))}
    }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client=OpenCodeClient::from_credentials(format!("http://{}",listener.local_addr().unwrap()),"test".into()).unwrap();
    let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
    let answer=json!({"id":"reply","type":"assistant","finish":"stop","model":{"id":"gpt-6.1-sol"},
        "time":{"created":2,"completed":3},"content":[{"type":"text","text":"Geändert"}]});
    let mut tail=vec![answer.clone()];
    include_live_prompt(&client,"ses_engineer","msg_current",&mut tail).await.unwrap();
    assert_eq!(tail,vec![prompt,answer],"Preserve the exact native messages and completion metadata");
    include_live_prompt(&client,"ses_engineer","msg_current",&mut tail).await.unwrap();
    assert_eq!(reads.load(Ordering::SeqCst),1,"Do not reread or duplicate a prompt already present");
    let source=include_str!("../../../src/factory_sessions.rs");
    let archive=source.split("async fn archive_execution(").nth(1).unwrap()
        .split("fn archive_batches(").next().unwrap();
    assert!(archive.find("include_live_prompt(").unwrap()<archive.find("store.report_archive(").unwrap(),
        "The native prompt is included before publishing the archive");
    server.abort();
}

#[test]
fn factory_agents_and_tools_are_published_as_explicit_private_location_configuration() {
    let temp=tempfile::tempdir().unwrap();
    let workspace=temp.path().join("factory-merger/project/repository");
    let private=temp.path().join("runtime/config");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::create_dir(private.parent().unwrap()).unwrap();
    factory_platform::private_dir(&private).unwrap();
    std::fs::write(workspace.join("opencode.json"),"user configuration").unwrap();
    let config=serde_json::json!({"plugins":["/private/factory-tools"],
        "agents":{"build":{"mode":"primary","system":"test build configuration"}}});
    super::write_location_config(&private,&workspace,&config).unwrap();
    let file=factory_opencode::isolated_runtime::location_config_file(&private,&workspace).unwrap();
    let loaded:serde_json::Value=serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(loaded,config);
    assert_eq!(loaded["agents"]["build"]["mode"],"primary");
    assert_eq!(loaded["plugins"][0],"/private/factory-tools");
    assert_eq!(std::fs::read_to_string(workspace.join("opencode.json")).unwrap(),"user configuration");
    assert!(!workspace.parent().unwrap().join("opencode.json").exists());
    let modified=std::fs::metadata(&file).unwrap().modified().unwrap();
    super::write_location_config(&private,&workspace,&config).unwrap();
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(),modified,
        "Polling must not continuously reload unchanged configuration");
}

use super::*;

#[tokio::test]
async fn engineer_archive_refreshes_live_revisions_and_walks_final_history() {
    use axum::{extract::Query,routing::get,Json,Router};
    use serde_json::json;
    use std::{collections::HashMap,sync::atomic::AtomicUsize};
    let calls=Arc::new(AtomicUsize::new(0));
    let observed=calls.clone();
    let server=Router::new().route("/api/session/ses_engineer/message",get(
        move |Query(query):Query<HashMap<String,String>>| {
            let call=observed.fetch_add(1,Ordering::SeqCst);
            async move {
                if call<2 {
                    assert_eq!(query.get("order").map(String::as_str),Some("desc"));
                    assert!(!query.contains_key("cursor"));
                    let mut reply=json!({"id":"reply","type":"assistant","model":{"id":"gpt-6.1-sol"},
                        "time":{"created":1000},"content":[{"type":"text","text":"Hallo, ich bin da."}]});
                    if call==1 {
                        reply["finish"]=json!("stop");
                        reply["time"]["completed"]=json!(2000);
                        reply["tokens"]=json!({"output":10});
                    }
                    Json(json!({"data":[reply],"positions":{"reply":1},"cursor":{"next":"older"}}))
                } else if call==2 {
                    assert_eq!(query.get("order").map(String::as_str),Some("asc"));
                    assert!(!query.contains_key("cursor"));
                    Json(json!({"data":[{"id":"prompt","type":"user","text":"Hallo?"}],"positions":{"prompt":0},
                        "cursor":{"next":"final-next"}}))
                } else {
                    assert_eq!(query.get("cursor").map(String::as_str),Some("final-next"));
                    assert!(!query.contains_key("order"));
                    Json(json!({"data":[{"id":"idle","type":"idle","outcome":"succeeded"}],"positions":{"idle":2},
                        "cursor":{"next":null}}))
                }
            }
        }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client=OpenCodeClient::from_credentials(format!("http://{}",listener.local_addr().unwrap()),"test".into()).unwrap();
    let server=tokio::spawn(async move {axum::serve(listener,server).await.unwrap()});
    let (first,next)=execution_archive_page(&client,"ses_engineer",Some("stale"),false).await.unwrap();
    assert!(next.is_none());
    assert!(first[0]["time"]["completed"].is_null());
    let (updated,next)=execution_archive_page(&client,"ses_engineer",None,false).await.unwrap();
    assert!(next.is_none());
    assert_eq!(updated[0]["id"],first[0]["id"]);
    assert_eq!(updated[0]["model"]["id"],"gpt-6.1-sol");
    assert_eq!(updated[0]["time"]["completed"],2000);
    assert_eq!(updated[0]["tokens"]["output"],10);
    let (history,next)=execution_archive_page(&client,"ses_engineer",None,true).await.unwrap();
    assert_eq!(history[0]["id"],"prompt");
    let (end,next)=execution_archive_page(&client,"ses_engineer",next.as_deref(),true).await.unwrap();
    assert_eq!(end[0]["outcome"],"succeeded");
    assert!(next.is_none());
    assert_eq!(calls.load(Ordering::SeqCst),4);
    server.abort();
}

#[test]
fn accepted_engineer_with_inactive_native_turn_releases_followup_without_reexecution() {
    use factory_opencode::{interactive_turn,InteractiveTurn};
    use factory_core::direct_recovery::{next_prompt,NextPrompt};
    let prompt=serde_json::json!({"id":"msg_factory_original","type":"user","time":{"created":100}});
    let native=serde_json::json!({"id":"ses_factory_original","outcome":"succeeded","time":{"idle":20,"busy":10}});
    for role in [factory_protocol::releases::AGENT_ROLE,factory_protocol::directs::ROLE,"implementer"] {
        assert_eq!(next_prompt(CommandKind::RunAgent,CommandState::Accepted,false,false),NextPrompt::Wait);
        assert_eq!(interactive_turn(&prompt,&native,None,false,false,false,30100.0),InteractiveTurn::Stopped,"{role}");
        assert!(!InteractiveTurn::Stopped.terminal(false));
        assert!(InteractiveTurn::Stopped.terminal(true));
        // The executor writes Failed, never Succeeded, for a stopped turn.
        // The existing FIFO admission then continues the next saved input.
        assert_eq!(next_prompt(CommandKind::RunAgent,CommandState::Failed,false,false),NextPrompt::StartFollowup);
        assert_eq!(interactive_turn(&prompt,&native,None,true,false,false,30100.0),InteractiveTurn::Working);
        assert_eq!(interactive_turn(&prompt,&native,None,false,false,true,30100.0),InteractiveTurn::NeedsInput);
        assert_eq!(interactive_turn(&prompt,&native,None,false,true,false,30100.0),InteractiveTurn::Delivering);
    }
    let source=include_str!("../../../src/factory_sessions.rs").replace("\r\n","\n");
    let production=source.split("#[cfg(test)]\nmod tests").next().unwrap();
    assert!(production.contains("client.observe_interactive_turn"));
    assert!(production.contains("client.resume_interactive_inbox"));
    assert!(!production.contains("stalled && !engineer"));
}

#[test]
fn prompt_queue_and_active_execution_project_distinct_wait_and_work_states() {
    use factory_opencode::InteractiveTurn;
    use factory_protocol::interactive::{self, InteractiveState};
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
    })).unwrap();
    for (turn, expected, label) in [
        (InteractiveTurn::Delivering, InteractiveState::WaitingTurn, "In Warteschlange"),
        (InteractiveTurn::Working, InteractiveState::Working, "Arbeitet"),
    ] {
        let (phase, summary) = interactive_progress(turn, false);
        assert_eq!(summary, label);
        command.agent_progress = Some(AgentProgress {session_id:command.session_id(),
            message_id:agent_message_id(command.id),phase,summary:summary.into()});
        assert_eq!(interactive::state(&command,false,false), expected);
        assert_eq!(interactive_progress(turn,true).0, AgentPhase::WaitingInput);
    }
}

#[test]
fn retired_engineer_has_no_workspace_preparation_or_execution_lane() {
    let queue=include_str!("../../../src/store/factory_merger.rs");
    assert!(queue.contains("AND (w.branch IS NULL OR w.branch<>$5 OR (c.state='accepted' AND EXISTS("));
    assert!(queue.contains("agent_policy_stops stopped WHERE stopped.command_id=c.id"));
    assert!(!queue.contains("join(\"factory-engineer\")"));
    let source=include_str!("../../../src/factory_sessions.rs").replace("\r\n","\n");
    // Checkout line endings must not pull the assertions themselves into
    // the production-code scan. Exercise both Unix and Windows sources.
    for source in [source.clone(),source.replace("\n","\r\n")] {
        let source=source.replace("\r\n","\n");
        let runtime=source.split("#[cfg(test)]\nmod tests").next().unwrap();
        assert!(!runtime.contains("fn prepare_engineer_with"));
        assert!(!runtime.contains("engineer_lane"));
        let execution=runtime.split("async fn run_command_inner(").nth(1).unwrap();
        assert!(execution.find("if let Some(reason)=store.factory_agent_policy_stop").unwrap()
            < execution.find("if initial_cancelled").unwrap(),
            "Retired native turns must actually stop before any initial-prompt shortcut settles them");
    }
}

#[test]
fn stateless_completed_merger_publishes_without_waiting_for_archive_pages() {
    use factory_opencode::{interactive_turn,InteractiveTurn};
    let prompt=serde_json::json!({"time":{"created":100}});
    let session=serde_json::json!({"outcome":"succeeded","time":{"idle":120}});
    assert_eq!(interactive_turn(&prompt,&session,None,false,false,false,200.0),InteractiveTurn::Succeeded);
    assert_eq!(interactive_turn(&prompt,&session,None,true,false,false,200.0),InteractiveTurn::Working);
    assert_eq!(interactive_turn(&prompt,&session,None,false,false,true,200.0),InteractiveTurn::NeedsInput);
}

#[tokio::test]
async fn native_delivery_recovers_lost_receipts_without_duplicate_turns_or_failed_read_replays() {
    use axum::{extract::State,http::{Method,StatusCode,Uri},response::IntoResponse,Json,Router};
    use serde_json::json;
    use std::sync::atomic::AtomicUsize;
    #[derive(Clone,Default)]
    struct Native {
        mode: Arc<AtomicUsize>,
        posts: Arc<AtomicUsize>,
        admitted: Arc<AtomicBool>,
    }
    async fn native(State(state): State<Native>, method: Method, uri: Uri,
        body: axum::body::Bytes) -> axum::response::Response {
        let mode=state.mode.load(Ordering::SeqCst);
        let path=uri.path();
        if method==Method::POST {
            let body:serde_json::Value=serde_json::from_slice(&body).unwrap();
            assert_eq!(path,"/api/session/ses_test/prompt");
            assert_eq!(body["id"],"msg_test");
            assert_eq!(body["text"],"merge the reviewed commit");
            if mode==0 {assert_eq!(body["delivery"],"queue");}
            state.posts.fetch_add(1,Ordering::SeqCst);
            state.admitted.store(true,Ordering::SeqCst);
            if mode==5 {return StatusCode::SERVICE_UNAVAILABLE.into_response();}
            return Json(json!({"data":{"id":"msg_test","payload":{"text":"merge the reviewed commit"}}})).into_response();
        }
        if mode==4 {return StatusCode::SERVICE_UNAVAILABLE.into_response();}
        if path.ends_with("/message/msg_test") {
            if state.admitted.load(Ordering::SeqCst) || mode==1 || mode==6 {
                return Json(json!({"data":{"text":if mode==6 {"different prompt"} else {"merge the reviewed commit"}}})).into_response();
            }
            return StatusCode::NOT_FOUND.into_response();
        }
        if path.ends_with("/inbox") {
            if mode==7 {return StatusCode::SERVICE_UNAVAILABLE.into_response();}
            return Json(json!({"data":if mode==2 {vec![json!({"id":"msg_test","payload":{"text":"merge the reviewed commit"}})]} else {vec![]}})).into_response();
        }
        if path.ends_with("/form") || path.ends_with("/permission") {
            return Json(json!({"data":[]})).into_response();
        }
        assert_eq!(path,"/api/session/active");
        if mode==8 {return StatusCode::SERVICE_UNAVAILABLE.into_response();}
        Json(json!({"data":if mode==3 {json!({"ses_test":{"type":"running"}})} else {json!({})}})).into_response()
    }
    let state=Native::default();
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client=OpenCodeClient::from_credentials(format!("http://{}",listener.local_addr().unwrap()),"test".into()).unwrap();
    let app=Router::new().fallback(native).with_state(state.clone());
    let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
    for queue in [false,true] {
        state.admitted.store(false,Ordering::SeqCst);
        for mode in [1,2,3,4,6,7,8] {
            state.mode.store(mode,Ordering::SeqCst);
            let result=deliver_missing(&client,"ses_test","msg_test","merge the reviewed commit",queue).await;
            match mode {1|2=>assert!(result.unwrap()),3=>assert!(!result.unwrap()),_=>assert!(result.is_err())}
            assert_eq!(state.posts.load(Ordering::SeqCst),0);
        }
    }
    state.mode.store(5,Ordering::SeqCst);
    assert!(deliver_missing(&client,"ses_test","msg_test","merge the reviewed commit",false).await.is_err());
    assert_eq!(state.posts.load(Ordering::SeqCst),1);
    state.mode.store(0,Ordering::SeqCst);
    assert!(deliver_missing(&client,"ses_test","msg_test","merge the reviewed commit",false).await.unwrap());
    assert_eq!(state.posts.load(Ordering::SeqCst),1,"Lost admission receipt is reconciled, not replayed");
    state.admitted.store(false,Ordering::SeqCst);
    assert!(deliver_missing(&client,"ses_test","msg_test","merge the reviewed commit",true).await.unwrap());
    assert_eq!(state.posts.load(Ordering::SeqCst),2,"Truly absent, idle input is delivered automatically");
    server.abort();
}

fn test_git(path: &Path,args: &[&str]) -> Result<String> {
    let output=std::process::Command::new("git").current_dir(path)
        .args(["-c","user.name=YoloForge","-c","user.email=factory@yoloforge.invalid",
            "-c","core.hooksPath=/dev/null"]).args(args).output()?;
    ensure!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

#[test]
fn maintenance_advances_stale_clean_base_but_preserves_dirty_and_diverged_work() {
    let temp=tempfile::tempdir().unwrap();
    let path=temp.path();
    test_git(path,&["init","--initial-branch=main"]).unwrap();
    test_git(path,&["commit","--allow-empty","-m","old base"]).unwrap();
    let old=test_git(path,&["rev-parse","HEAD"]).unwrap();
    test_git(path,&["checkout","-b","factory/test"]).unwrap();
    test_git(path,&["checkout","main"]).unwrap();
    test_git(path,&["commit","--allow-empty","-m","new Factory base"]).unwrap();
    let base=test_git(path,&["rev-parse","HEAD"]).unwrap();
    test_git(path,&["checkout","factory/test"]).unwrap();
    let draft=path.join("draft.txt");
    std::fs::write(&draft,"keep this work").unwrap();
    advance_maintenance_base(path,"factory/test",&base,test_git).unwrap();
    assert_eq!(test_git(path,&["rev-parse","HEAD"]).unwrap(),old);
    assert_eq!(std::fs::read_to_string(&draft).unwrap(),"keep this work");
    std::fs::remove_file(draft).unwrap();
    advance_maintenance_base(path,"factory/test",&base,test_git).unwrap();
    assert_eq!(test_git(path,&["rev-parse","HEAD"]).unwrap(),base);
    test_git(path,&["commit","--allow-empty","-m","saved repair"]).unwrap();
    let repair=test_git(path,&["rev-parse","HEAD"]).unwrap();
    test_git(path,&["checkout","main"]).unwrap();
    test_git(path,&["commit","--allow-empty","-m","another Factory base"]).unwrap();
    let newer=test_git(path,&["rev-parse","HEAD"]).unwrap();
    test_git(path,&["checkout","factory/test"]).unwrap();
    advance_maintenance_base(path,"factory/test",&newer,test_git).unwrap();
    assert_eq!(test_git(path,&["rev-parse","HEAD"]).unwrap(),repair);
    assert!(advance_maintenance_base(path,"other-branch",&newer,test_git).is_err());
}

#[test]
fn workspace_preparation_creates_private_parents_and_preserves_existing_work() {
    let temp=tempfile::tempdir().unwrap();
    let repository=temp.path().join("repository");
    std::fs::create_dir(&repository).unwrap();
    test_git(&repository,&["init","--initial-branch=main"]).unwrap();
    test_git(&repository,&["commit","--allow-empty","-m","base"]).unwrap();
    let base=test_git(&repository,&["rev-parse","HEAD"]).unwrap();
    let directory=temp.path().join("factory-merger-workspaces").join("project").join("stream");
    let spec=WorkspaceSpec {
        project_id:ProjectId::new(),branch:"factory/test".into(),base_branch:"main".into(),
        checkpoint:None,target_git:None,setup:Some(ProjectSetup {
            repository_source:format!("{SYNC_REPOSITORY_PREFIX}{base}"),
            runner_id:FACTORY_EXECUTOR_ID.parse().unwrap(),repository_path:String::new(),
            service_registration:String::new(),harness:None,
        }),
    };
    let prepared=prepare_with(&spec,&repository,&directory,test_git).unwrap();
    assert!(directory.join(".git").is_file());
    assert_eq!(test_git(&directory,&["rev-parse","--path-format=absolute","--git-common-dir"]).unwrap(),
        test_git(&repository,&["rev-parse","--path-format=absolute","--git-common-dir"]).unwrap());
    assert_eq!(prepared.base_commit,base);
    assert_eq!(prepared.branch,spec.branch);
    factory_platform::ensure_private(directory.parent().unwrap()).unwrap();
    factory_platform::ensure_private(directory.parent().unwrap().parent().unwrap()).unwrap();
    assert_eq!(prepare_with(&spec,&repository,&directory,test_git).unwrap(),prepared);
    let draft=directory.join("uncommitted.txt");
    std::fs::write(&draft,"Preserve this work").unwrap();
    assert!(prepare_with(&spec,&repository,&directory,test_git).is_err());
    assert_eq!(std::fs::read_to_string(&draft).unwrap(),"Preserve this work");
    std::fs::remove_file(draft).unwrap();
    test_git(&directory,&["commit","--allow-empty","-m","keep this new commit"]).unwrap();
    let changed=test_git(&directory,&["rev-parse","HEAD"]).unwrap();
    assert_eq!(test_git(&repository,&["rev-parse",&spec.branch]).unwrap(),changed);
    assert!(prepare_with(&spec,&repository,&directory,test_git).is_err());
    assert_eq!(test_git(&directory,&["rev-parse","HEAD"]).unwrap(),changed);
}

#[test]
fn legacy_merger_reuses_files_and_publishes_directly_in_factory_git() {
    let temp=tempfile::tempdir().unwrap();
    let repo=temp.path().join("factory.git");
    let dir=temp.path().join("merger");
    std::fs::create_dir(&repo).unwrap();
    test_git(&repo,&["init","--bare"]).unwrap();
    test_git(temp.path(),&["clone",repo.to_str().unwrap(),dir.to_str().unwrap()]).unwrap();
    test_git(&dir,&["switch","-c","factory/example"]).unwrap();
    let file=dir.join("file");
    std::fs::write(&file,b"local").unwrap();
    test_git(&dir,&["add","file"]).unwrap();
    test_git(&dir,&["commit","-m","legacy"]).unwrap();
    let head=test_git(&dir,&["rev-parse","HEAD"]).unwrap();
    test_git(&dir,&["update-ref",&format!("refs/factory/inputs/{head}"),&head]).unwrap();
    std::fs::write(&file,b"pending").unwrap();
    assert!(project_git::ensure_shared(&repo,&dir,"factory/example",&mut test_git).is_err());
    assert_eq!(std::fs::read(&file).unwrap(),b"pending");
    std::fs::write(&file,b"local").unwrap();
    let before=std::fs::metadata(&file).unwrap().modified().unwrap();
    for _ in 0..2 {
        project_git::ensure_shared(&repo,&dir,"factory/example",&mut test_git).unwrap();
    }
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(),before);
    assert!(dir.join(".git").is_file());
    assert_eq!(test_git(&repo,&["rev-parse","factory/example"]).unwrap(),head);
    assert_eq!(test_git(&repo,&["worktree","list","--porcelain"]).unwrap().lines()
        .filter(|l|l.starts_with("worktree ")).count(),2);
    test_git(&dir,&["commit","--allow-empty","-m","repair"]).unwrap();
    assert_eq!(test_git(&repo,&["rev-parse","factory/example"]).unwrap(),
        test_git(&dir,&["rev-parse","HEAD"]).unwrap());
}

#[test]
fn missing_unadmitted_prompts_retry_automatically_but_active_or_admitted_turns_do_not() {
    for admitted in [false,true] {
        for active in [false,true] {
            assert_eq!(may_send_initial(admitted,active),!(admitted||active));
        }
    }
}

#[test]
fn a_previous_turns_idle_receipt_cannot_finish_a_new_merger_prompt() {
    use factory_opencode::{interactive_turn,InteractiveTurn};
    for (prompt,idle,expected) in [
        (Some(200.0),Some(100.0),InteractiveTurn::Recovering),
        (Some(200.0),None,InteractiveTurn::Recovering),
        (None,Some(300.0),InteractiveTurn::Recovering),
        (Some(200.0),Some(200.0),InteractiveTurn::Succeeded),
        (Some(200.0),Some(300.0),InteractiveTurn::Succeeded),
    ] {
        assert_eq!(interactive_turn(&serde_json::json!({"time":{"created":prompt}}),
            &serde_json::json!({"outcome":"succeeded","time":{"idle":idle}}),
            None,false,false,false,400.0),expected);
    }
}

#[test]
fn factory_reuses_one_native_service_without_runner_processes_or_sidecars() {
    let main=include_str!("../../../src/main.rs");
    assert!(main.contains("opencode.execution_client()"));
    assert!(!main.contains("merger_worker::"));
    for compose in [include_str!("../../../../../deploy/compose.yaml"),include_str!("../../../../../deploy/package/compose.yaml")] {
        assert!(!compose.contains("  merger:"));
        assert!(!compose.contains("FACTORY_MERGER_EXTERNAL"));
        assert!(!compose.contains("merger-access"));
    }
    let schema=include_str!("../../../postgres/current/factory_merger.sql");
    for forbidden in ["json","payload","CREATE VIEW","CREATE TRIGGER"] {assert!(!schema.contains(forbidden));}
}

#[test]
fn merger_uses_direct_native_providers_for_every_supported_access() {
    use factory_protocol::models::{KeyModelProvider,COPILOT_ACCESS_PREFIX};
    let mut providers = KeyModelProvider::ALL.into_iter()
        .filter(|provider| *provider != KeyModelProvider::OpenCodeConsole)
        .map(|provider|provider.new_access_id()).collect::<Vec<_>>();
    providers.push(format!("{COPILOT_ACCESS_PREFIX}{}",RequestId::new()));
    for provider_id in providers {
        let profile=ExecutionProfile { reasoning_variant: None,context_planning:None,toolchain:String::new(),
            start_command:String::new(),test_command:String::new(),
            provider_id:provider_id.clone(),model_id:"native-model".into()};
        let config=model_configuration(&profile,"https://factory.example",None).unwrap();
        let native=&config["providers"][&provider_id];
        assert_eq!(native["canonical"],factory_opencode::native_access::integration(&provider_id).unwrap());
        assert_eq!(native["settings"]["apiKey"],"");
        assert!(native["settings"].get("baseURL").is_none());
        assert_eq!(native["models"]["native-model"],serde_json::json!({}));
        assert!(!config.to_string().contains("model-gateway"));
    }
}

#[test]
fn merger_configuration_uses_the_existing_factory_key_without_persisting_credentials() {
    let mut profile=ExecutionProfile { reasoning_variant: None,context_planning:None,toolchain:String::new(),
        start_command:String::new(),test_command:String::new(),
        provider_id:format!("factory-openai-{}",RequestId::new()),model_id:"gpt-6.2-sol".into()};
    let config=model_configuration(&profile,"http://127.0.0.1:7432",None).unwrap();
    assert_eq!(config["providers"][&profile.provider_id]["settings"]["apiKey"],"");
    assert!(config["providers"][&profile.provider_id]["settings"].get("baseURL").is_none());
    assert_eq!(config["providers"][&profile.provider_id]["canonical"],"openai");
    assert_eq!(config["providers"][&profile.provider_id]["package"],"@opencode/ai/providers/openai/responses");
    profile.provider_id="opencode".into();
    let free=model_configuration(&profile,"http://127.0.0.1:7432",None).unwrap();
    assert!(free.get("providers").is_none(),"Signed-out free models must not acquire a proxy credential");
    profile.provider_id=factory_protocol::models::CLAUDE_AGENT_ACCESS.into();
    assert!(model_configuration(&profile,"http://127.0.0.1:7432",None).is_err());
    let claude=model_configuration(&profile,"http://127.0.0.1:7432",Some(Path::new("/Users/me/.claude"))).unwrap();
    assert_eq!(claude["providers"]["claude-agent"],serde_json::json!({"settings":{"configDir":"/Users/me/.claude"}}));
    assert!(claude["providers"]["claude-agent"].get("settings").and_then(|s|s.get("apiKey")).is_none());
}
#[test]
fn engineer_native_input_identity_includes_attachments() {
    let files=vec![PromptFile {name:"note.txt".into(),mime:"text/plain".into(),data:"dGVzdA==".into()}];
    let receipt=serde_json::json!({"text":"repair","metadata":{
        "factory_images":image_digest(&[]),"factory_files":files_digest(&files),
    }});
    assert!(validate_input(&receipt,"repair",&[],&files).is_ok());
    assert!(validate_input(&receipt,"repair",&[],&[]).is_err());
    assert!(validate_input(&receipt,"other",&[],&files).is_err());
    assert!(validate_input(&serde_json::json!({"text":"repair"}),"repair",&[],&files).is_err());
}
#[test]
fn engineer_release_requests_come_from_full_assistant_text_not_tool_output() {
    let line="FACTORY_RELEASE_REQUEST:{}";
    let text=format!("{}\n{line}","x".repeat(9000));
    let message=serde_json::json!({"type":"assistant","content":[
        {"type":"tool","state":{"content":[{"type":"text","text":"FACTORY_RELEASE_REQUEST:{\"UNTRUSTED\":true}"}]}},
        {"type":"text","text":text},
    ]});
    assert_eq!(assistant_text(&message).as_deref(),Some(text.as_str()));
    assert!(assistant_text(&message).unwrap().ends_with(line));
    assert!(assistant_text(&serde_json::json!({"type":"user","text":line})).is_none());
    assert!(assistant_text(&serde_json::json!({"type":"assistant","content":[
        {"type":"tool","state":{"content":[{"type":"text","text":line}]}}
    ]})).is_none());
}
#[test]
fn factory_orientation_is_embedded_in_merger_and_orchestrator_system_hooks() {
    let context = serde_json::to_string(factory_core::prompts::FACTORY_CONTEXT_SYSTEM).unwrap();
    for (source, role_setup) in [
        (super::configuration::project_knowledge_plugin(), "await registerProjectKnowledge(ctx)"),
        (super::configuration::orchestrator_plugin(), "await registerOrchestratorTools(ctx,registerFactoryValues)"),
    ] {
        assert!(source.contains(&format!("await registerFactoryContext(ctx,{context});")));
        assert!(source.contains(role_setup));
        assert!(source.contains("from './project-knowledge.js'"));
        assert_eq!(source.matches("You work within YoloForge.").count(), 1);
        assert!(!source.contains("FACTORY_DIRECT_SYSTEM"));
    }
}
