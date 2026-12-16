use super::*;
pub(super) async fn budget(State(app): State<App>, Path(id): Path<ProjectId>) -> Response {
    db_call(RequestId::new(), move || app.store.token_budget(id)).await
}
pub(super) async fn set_budget(
    State(app): State<App>,
    Path(id): Path<ProjectId>,
    body: Result<Json<SetTokenBudget>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid token budget",
        );
    };
    db_call(body.request_id, move || {
        app.store.set_token_budget(id, body)
    })
    .await
}
pub(super) async fn usage(State(app): State<App>, Path(id): Path<ProjectId>) -> Response {
    db_call(RequestId::new(), move || app.store.project_usage(id)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stateless_usage_http_preserves_evaluation_cause() {
        let response=db_call::<ProjectUsage,_>(RequestId::new(),||Err(StoreError::UsageEvaluation(
            "Project usage database evaluation failed: invalid column type for tokens_input".into()))).await;
        assert_eq!(response.status(),StatusCode::INTERNAL_SERVER_ERROR);
        let body=axum::body::to_bytes(response.into_body(),65536).await.unwrap();
        let error:ApiError=serde_json::from_slice(&body).unwrap();
        assert!(error.message.contains("invalid column type for tokens_input"));
        assert_eq!(error.code,ErrorCode::Internal);
    }
}
pub(super) async fn read(State(app): State<App>, Path(id): Path<KnowledgeId>) -> Response {
    db_call(RequestId::new(), move || app.store.knowledge_note(id)).await
}
pub(super) async fn create(
    State(app): State<App>,
    body: Result<Json<CreateKnowledge>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid knowledge request",
        );
    };
    db_call(body.request_id, move || app.store.create_knowledge(body)).await
}
pub(super) async fn retire(
    State(app): State<App>,
    Path(id): Path<KnowledgeId>,
    body: Result<Json<RetireKnowledge>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid retirement request",
        );
    };
    db_call(body.request_id, move || {
        app.store.retire_knowledge(id, body)
    })
    .await
}
pub(super) async fn list(State(app): State<App>, Path(id): Path<ProjectId>) -> Response {
    db_call(RequestId::new(), move || app.store.knowledge(id)).await
}
#[derive(serde::Deserialize)]
pub(super) struct ContextQuery {
    branch: Option<String>,
    ticket: Option<TicketId>,
    #[serde(default = "default_budget")]
    budget_bytes: usize,
}
fn default_budget() -> usize {
    8192
}
pub(super) async fn context(
    State(app): State<App>,
    Path(id): Path<ProjectId>,
    Query(query): Query<ContextQuery>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.knowledge_context_for_branch(
            id,
            query.ticket,
            query.branch.as_deref(),
            query.budget_bytes,
        )
    })
    .await
}
