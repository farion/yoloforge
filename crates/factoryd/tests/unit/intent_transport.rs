#[tokio::test]
async fn stateless_mixed_image_and_file_input_passes_http_without_byte_changes() {
    use factory_core::{
        validate_files, validate_images, PromptFile, PromptImage, TASK_INPUT_BODY_BYTES,
    };
    use sha2::{Digest, Sha256};
    let mut image_bytes = vec![37; 32 * 1024 * 1024];
    image_bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    let images = vec![PromptImage::from_bytes("screenshot.png".into(), &image_bytes).unwrap()];
    let files =
        vec![PromptFile::from_bytes("data.bin".into(), &vec![13; 64 * 1024 * 1024]).unwrap()];
    let body = serde_json::to_vec(&serde_json::json!({"images":images,"files":files})).unwrap();
    let digest = format!("{:x}", Sha256::digest(&body));
    let router = axum::Router::new().route(
        "/input",
        axum::routing::post(|body: axum::body::Bytes| async move {
            let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
            let images: Vec<PromptImage> = serde_json::from_value(value["images"].clone()).unwrap();
            let files: Vec<PromptFile> = serde_json::from_value(value["files"].clone()).unwrap();
            validate_images(&images).unwrap();
            validate_files(&files).unwrap();
            format!("{:x}", Sha256::digest(&body))
        })
        .layer::<_, std::convert::Infallible>(axum::extract::DefaultBodyLimit::max(
            TASK_INPUT_BODY_BYTES,
        )),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/input", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let response = reqwest::Client::new()
        .post(url)
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.unwrap(), digest);
    server.abort();
}

#[tokio::test]
async fn stateless_intent_validation_reuses_only_an_exact_document_across_encodings() {
    let mut headers = axum::http::HeaderMap::new();
    headers.insert("if-none-match", "\"older\", \"current\"".parse().unwrap());
    headers.insert("accept-encoding", "gzip, zstd".parse().unwrap());
    let respond = |tag| super::document_response(&headers, tag, "full".into(), "compressed".into());
    let same = respond("W/\"current\"");
    assert_eq!(same.status(), 304);
    assert!(axum::body::to_bytes(same.into_body(), 0)
        .await
        .unwrap()
        .is_empty());
    let changed = respond("W/\"corrected\"");
    assert_eq!(changed.status(), 200);
    assert_eq!(changed.headers()["etag"], "W/\"corrected\"");
    assert_eq!(changed.headers()["content-encoding"], "zstd");
    assert_eq!(
        axum::body::to_bytes(changed.into_body(), 32).await.unwrap(),
        "compressed"
    );
}

#[tokio::test]
async fn stateless_report_limit_applies_to_decoded_json() {
    use std::io::Write;
    let router = axum::Router::new().route(
        "/report",
        axum::routing::put(|axum::Json(value): axum::Json<String>| async move { value })
            .layer::<_, std::convert::Infallible>(axum::extract::DefaultBodyLimit::max(2048))
            .layer(tower_http::decompression::RequestDecompressionLayer::new()),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/report", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    for (size, status) in [(500, 200), (4000, 413)] {
        let value = "λ".repeat(size);
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gzip.write_all(&serde_json::to_vec(&value).unwrap())
            .unwrap();
        let response = reqwest::Client::new()
            .put(&url)
            .header("Content-Encoding", "gzip")
            .header("Content-Type", "application/json")
            .body(gzip.finish().unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status().as_u16(), status);
        if status == 200 {
            assert_eq!(response.text().await.unwrap(), value);
        }
    }
    server.abort();
}

#[tokio::test]
async fn stateless_complete_intent_http_compression_preserves_all_native_content() {
    let original = serde_json::json!({"entries":(0..627).map(|id|
        serde_json::json!({"id":id,"text":"Original λ\u{0000}\nTool and subagent output.\n".repeat(32)})
    ).collect::<Vec<_>>(),"next_before":null});
    let data = original.clone();
    let router = axum::Router::new().route(
        "/context",
        axum::routing::get(move || {
            let data = data.clone();
            async move { axum::Json(data) }
        })
        .layer(
            tower_http::compression::CompressionLayer::new()
                .quality(tower_http::CompressionLevel::Precise(3)),
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/context?complete=true",
        listener.local_addr().unwrap()
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let wire = reqwest::Client::builder()
        .gzip(false)
        .build()
        .unwrap()
        .get(&url)
        .header("Accept-Encoding", "gzip")
        .send()
        .await
        .unwrap();
    assert_eq!(wire.headers()["Content-Encoding"], "gzip");
    let compressed = wire.bytes().await.unwrap();
    let mut decoded = String::new();
    std::io::Read::read_to_string(
        &mut flate2::read::GzDecoder::new(compressed.as_ref()),
        &mut decoded,
    )
    .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&decoded).unwrap(),
        original
    );
    assert!(
        compressed.len() * 5 < decoded.len(),
        "complete history must not cross the network as uncompressed JSON"
    );
    let negotiated = reqwest::Client::builder()
        .gzip(false)
        .zstd(false)
        .build()
        .unwrap()
        .get(&url)
        .header("Accept-Encoding", "gzip, zstd")
        .send()
        .await
        .unwrap();
    assert_eq!(negotiated.headers()["Content-Encoding"], "zstd");
    let body = reqwest::Client::new()
        .get(url)
        .send()
        .await
        .unwrap()
        .json::<serde_json::Value>()
        .await
        .unwrap();
    assert_eq!(
        body, original,
        "standard Rust client negotiates and decodes the complete document"
    );
    server.abort();
}
