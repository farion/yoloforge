use super::*;

#[tokio::test]
async fn stateless_usage_http_preserves_evaluation_cause() {
    let response = db_call::<ProjectUsage, _>(RequestId::new(), || {
        Err(StoreError::UsageEvaluation(
            "Project usage database evaluation failed: invalid column type for tokens_input".into(),
        ))
    })
    .await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let body = axum::body::to_bytes(response.into_body(), 65536)
        .await
        .unwrap();
    let error: ApiError = serde_json::from_slice(&body).unwrap();
    assert!(error
        .message
        .contains("invalid column type for tokens_input"));
    assert_eq!(error.code, ErrorCode::Internal);
}
