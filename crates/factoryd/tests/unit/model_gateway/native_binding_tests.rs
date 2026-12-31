use super::*;

#[tokio::test]
async fn stateless_native_resolve_shares_only_inflight_identical_grants() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let attempts = Arc::new(AtomicUsize::new(0));
    let calls = attempts.clone();
    let router=Router::new().route("/api/credential",get(||async {
        Json(json!({"data":[
            {"id":"a","label":"A","integrationID":"openai","value":{"type":"oauth"}},
            {"id":"b","label":"B","integrationID":"openai","value":{"type":"oauth"}}
        ]}))
    })).route("/api/rpc/yoloforge.native-auth/resolve",post(move |Json(body):Json<Value>| {
        let attempt=calls.fetch_add(1,Ordering::SeqCst);
        async move {Json(json!({"output":{
            "provider":{"id":"openai"},"models":body["input"]["models"],
            "credential":{"expires":crate::unix_ms()+60000,"account":body["input"]["connection"]["id"]},
            "attempt":attempt
        }}))}
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gateway = Gateway::managed(
        format!("http://{}", listener.local_addr().unwrap()),
        "p".repeat(32),
        "k".repeat(32),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let alias = format!("factory-openai-{}", factory_core::RequestId::new());
    let other = format!("factory-openai-{}", factory_core::RequestId::new());
    let models = vec!["one".to_owned()];
    let restricted = vec!["two".to_owned()];
    let (a, duplicate, b, different, independent) = tokio::join!(
        gateway.native_access_snapshot(&alias, "a", &models),
        gateway.native_access_snapshot(&alias, "a", &models),
        gateway.native_access_snapshot(&alias, "b", &models),
        gateway.native_access_snapshot(&alias, "a", &restricted),
        gateway.native_access_snapshot(&other, "a", &models)
    );
    assert_eq!(a, duplicate);
    assert_eq!(b.unwrap()["credential"]["account"], "b");
    assert_eq!(different.unwrap()["models"], json!(["two"]));
    assert_ne!(
        a.as_ref().unwrap()["attempt"],
        independent.unwrap()["attempt"]
    );
    assert_eq!(attempts.load(Ordering::SeqCst), 4);
    assert_eq!(
        gateway
            .native_access_snapshot(&alias, "a", &models)
            .await
            .unwrap()["attempt"],
        4
    );
    server.abort();
}

#[tokio::test]
async fn stateless_native_binding_preserves_permanent_and_loading_rpc_errors() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let attempts = Arc::new(AtomicUsize::new(0));
    let calls = attempts.clone();
    let router = Router::new().route(
        "/api/rpc/yoloforge.native-auth/bind",
        post(move || {
            let attempt = calls.fetch_add(1, Ordering::SeqCst);
            async move {
                (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "type":if attempt==0 {"rpc.unavailable"} else {"rpc.invalid_input"},
                        "message":"sensitive upstream message","data":{"token":"never log this"}
                    })),
                )
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gateway = Gateway::managed(
        format!("http://{}", listener.local_addr().unwrap()),
        "p".repeat(32),
        "k".repeat(32),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    for permanent in [false, true] {
        let error = gateway
            .bind_native_location("/private/workspace", json!({}))
            .await
            .unwrap_err();
        let failure = error
            .downcast_ref::<factory_opencode::RequestFailure>()
            .unwrap();
        assert_eq!(failure.permanent(), permanent);
        assert!(failure
            .to_string()
            .contains("POST /api/rpc/yoloforge.native-auth/bind"));
        assert!(
            !failure.to_string().contains("sensitive") && !failure.to_string().contains("/private")
        );
    }
    assert_eq!(
        attempts.load(Ordering::SeqCst),
        2,
        "No unchanged hidden retries in the binding adapter"
    );
    server.abort();
}
