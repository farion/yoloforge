use super::*;
#[tokio::test]
async fn stateless_native_binding_preserves_permanent_and_loading_rpc_errors() {
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
    let attempts=Arc::new(AtomicUsize::new(0));
    let calls=attempts.clone();
    let router=Router::new().route("/api/rpc/yoloforge.native-auth/bind",post(move || {
        let attempt=calls.fetch_add(1,Ordering::SeqCst);
        async move {(StatusCode::BAD_REQUEST,Json(json!({
            "type":if attempt==0 {"rpc.unavailable"} else {"rpc.invalid_input"},
            "message":"sensitive upstream message","data":{"token":"never log this"}
        })))}
    }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gateway=Gateway::managed(format!("http://{}",listener.local_addr().unwrap()),"p".repeat(32),"k".repeat(32)).unwrap();
    let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
    for permanent in [false,true] {
        let error=gateway.bind_native_location("/private/workspace",json!({})).await.unwrap_err();
        let failure=error.downcast_ref::<factory_opencode::RequestFailure>().unwrap();
        assert_eq!(failure.permanent(),permanent);
        assert!(failure.to_string().contains("POST /api/rpc/yoloforge.native-auth/bind"));
        assert!(!failure.to_string().contains("sensitive") && !failure.to_string().contains("/private"));
    }
    assert_eq!(attempts.load(Ordering::SeqCst),2,"No unchanged hidden retries in the binding adapter");
    server.abort();
}
