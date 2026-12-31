#[tokio::test]
async fn stateless_prepared_deletion_returns_a_distinct_import_fence() {
    let response = db_error(StoreError::SessionPurging, RequestId::new());
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let error: ApiError = serde_json::from_slice(&body).unwrap();
    assert_eq!(error.code, ErrorCode::SessionPurging);
    assert!(error.message.contains("stop historical imports"));
}
