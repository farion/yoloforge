use super::*;
use serde_json::json;

#[tokio::test]
async fn missing_session_resources_preserve_a_typed_not_found_for_import_scheduling() {
    let app = axum::Router::new().fallback(|| async { axum::http::StatusCode::NOT_FOUND });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let client = OpenCodeClient {
        client: Client::new(),
        registration: ServiceRegistration {
            url: format!("http://{address}"),
            password: "test".into(),
        },
    };
    let error = client
        .session_items("ses_missing", "form")
        .await
        .unwrap_err();
    let failure = error
        .downcast_ref::<RequestFailure>()
        .expect("No string matching for missing sessions");
    assert_eq!(failure.status, StatusCode::NOT_FOUND);
    assert_eq!(failure.operation, "/api/session/ses_missing/form");
    task.abort();
}

#[test]
fn navigation_never_uses_an_old_idle_clock_as_the_end_of_a_continuation() {
    let info = json!({"time":{"created":1,"busy":30,"idle":20},"outcome":"succeeded"});
    assert_eq!(
        session_state(&info, true, false),
        ("working".into(), Some(1), None)
    );
    assert_eq!(
        session_state(&info, false, true),
        ("needs_input".into(), Some(1), None)
    );
    let completed = json!({"time":{"created":1,"busy":30,"idle":40},"outcome":"succeeded"});
    assert_eq!(
        session_state(&completed, false, false),
        ("succeeded".into(), Some(1), Some(40))
    );
    assert_eq!(
        session_state(&json!({"time":{"created":1}}), false, false),
        ("idle".into(), Some(1), None)
    );
}

#[tokio::test]
async fn navigation_imports_foreground_background_and_subsession_shells_until_native_exit() {
    use axum::{
        extract::{Path, Query, State},
        routing::get,
        Json, Router,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let phase = Arc::new(AtomicUsize::new(0));
    fn info(id: &str, status: &str) -> Value {
        json!({"id":id,"status":status,"command":id,"metadata":{"sessionID":if id=="sh_fg" {"ses_main"}else{"ses_child"}},
            "time":{"started":1,"completed":if status=="running" {Value::Null}else{json!(40)}}})
    }
    let app=Router::new()
        .route("/api/session/active",get(||async {Json(json!({"data":{}}))}))
        .route("/api/session/{id}",get(|Path(id):Path<String>|async move {
            Json(json!({"data":{"id":id,"title":"Main","location":{"directory":"/work"},"time":{"created":1}}}))
        }))
        .route("/api/session",get(|Query(q):Query<BTreeMap<String,String>>|async move {
            Json(if q.get("parentID").is_some_and(|id|id=="ses_main") {json!({"data":[{
                "id":"ses_child","parentID":"ses_main","title":"Finished child",
                "location":{"directory":"/work"},"time":{"created":1,"busy":10,"idle":20},"outcome":"succeeded"
            }]})}else{json!({"data":[]})})
        }))
        .route("/api/session/{id}/form",get(||async {Json(json!({"data":[]}))}))
        .route("/api/session/{id}/permission",get(||async {Json(json!({"data":[]}))}))
        .route("/api/shell",get(|State(phase):State<Arc<AtomicUsize>>|async move {
            let mut list=Vec::new();
            if phase.load(Ordering::SeqCst)==0 {list.push(info("sh_fg","running"));}
            if phase.load(Ordering::SeqCst)==2 {list.push(info("sh_fg","exited"));}
            if phase.load(Ordering::SeqCst)<2 {list.push(info("sh_bg","running"));}
            let mut foreign=info("sh_foreign","running");
            foreign["metadata"]["sessionID"]=json!("ses_foreign");list.push(foreign);
            Json(json!({"location":{"directory":"/work"},"data":list}))
        }))
        .route("/api/shell/{id}",get(|Path(id):Path<String>|async move {Json(json!({"location":{"directory":"/work"},"data":info(&id,"exited")}))}))
        .route("/api/shell/{id}/output",get(|Path(id):Path<String>,Query(q):Query<BTreeMap<String,String>>,State(phase):State<Arc<AtomicUsize>>|async move {
            let all=if phase.load(Ordering::SeqCst)==0 {"live"} else {"live finished"};
            let cursor=q.get("cursor").unwrap().parse::<usize>().unwrap();
            assert!(id!="sh_fg" || cursor<all.len(),"a fully acknowledged terminal shell must not re-read output");
            Json(json!({"location":{"directory":"/work"},"data":{"output":all.get(cursor..).unwrap_or(""),"cursor":all.len(),"size":all.len(),"truncated":false}}))
        })).with_state(phase.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let client = OpenCodeClient {
        client: Client::new(),
        registration: ServiceRegistration {
            url: format!("http://{address}"),
            password: "test".into(),
        },
    };
    let first = client.navigation("ses_main", &[]).await.unwrap();
    assert_eq!(first.sessions[0].status.as_deref(), Some("succeeded"));
    assert_eq!(
        first.shells.len(),
        2,
        "Finished agent and idle main do not end either shell"
    );
    assert!(first
        .shells
        .iter()
        .all(|s| s.status == "running" && s.output == "live"));
    phase.store(1, Ordering::SeqCst);
    let second = client.navigation("ses_main", &first.shells).await.unwrap();
    assert_eq!(
        second
            .shells
            .iter()
            .filter(|s| s.status == "running")
            .count(),
        1
    );
    assert!(second
        .shells
        .iter()
        .all(|s| s.output == " finished" && s.output_start == 4));
    for shell in &second.shells {
        let prefix = &first
            .shells
            .iter()
            .find(|old| old.id == shell.id)
            .unwrap()
            .output;
        assert_eq!(format!("{prefix}{}", shell.output), "live finished");
    }
    let foreground = second.shells.iter().find(|s| s.id == "sh_fg").unwrap();
    assert_eq!(foreground.ended_unix_ms, Some(40));
    phase.store(2, Ordering::SeqCst);
    let third = client.navigation("ses_main", &second.shells).await.unwrap();
    assert_eq!(third.shells.len(), 2);
    assert_eq!(
        third
            .shells
            .iter()
            .find(|s| s.id == "sh_fg")
            .unwrap()
            .output_cursor,
        13
    );
    assert!(third.shells.iter().all(|s| s.status == "exited"));
    task.abort();
}
