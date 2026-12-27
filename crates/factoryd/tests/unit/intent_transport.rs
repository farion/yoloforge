#[tokio::test]
async fn stateless_complete_intent_http_compression_preserves_all_native_content() {
    let original=serde_json::json!({"entries":(0..627).map(|id|
        serde_json::json!({"id":id,"text":"Original λ\u{0000}\nTool and subagent output.\n".repeat(32)})
    ).collect::<Vec<_>>(),"next_before":null});
    let data=original.clone();
    let router=axum::Router::new().route("/context",axum::routing::get(move || {
        let data=data.clone();
        async move {axum::Json(data)}
    }).layer(tower_http::compression::CompressionLayer::new()));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url=format!("http://{}/context?complete=true",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
    let wire=reqwest::Client::builder().gzip(false).build().unwrap().get(&url)
        .header("Accept-Encoding","gzip").send().await.unwrap();
    assert_eq!(wire.headers()["Content-Encoding"],"gzip");
    let compressed=wire.bytes().await.unwrap();
    let mut decoded=String::new();
    std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(compressed.as_ref()),&mut decoded).unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&decoded).unwrap(),original);
    assert!(compressed.len()*5<decoded.len(),"complete history must not cross the network as uncompressed JSON");
    let body=reqwest::Client::new().get(url).send().await.unwrap()
        .json::<serde_json::Value>().await.unwrap();
    assert_eq!(body,original,"standard Rust client negotiates and decodes gzip automatically");
    server.abort();
}
