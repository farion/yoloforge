use super::{error, login_context, private_json, Gateway};
use crate::{App, Principal};
use axum::{extract::State, http::StatusCode, response::Response, Extension, Json};
use factory_core::{RequestId, RunnerId};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    name: String,
    runner_id: Option<RunnerId>,
}

pub(crate) async fn runners(
    State(app): State<App>,
    Extension(principal): Extension<Principal>,
    gateway: Option<Extension<Gateway>>,
) -> Response {
    let (_, store) = match login_context(app, principal, gateway) {
        Ok(context) => context,
        Err(response) => return response,
    };
    match tokio::task::spawn_blocking(move || store.claude_runner_options()).await {
        Ok(Ok(options)) => private_json(serde_json::json!(options)),
        Ok(Err(err)) => crate::db_error(err, RequestId::new()),
        Err(_) => crate::db_error(crate::store::StoreError::Internal, RequestId::new()),
    }
}

pub(crate) async fn save(
    State(app): State<App>,
    Extension(principal): Extension<Principal>,
    gateway: Option<Extension<Gateway>>,
    Json(body): Json<Save>,
) -> Response {
    let (_, store) = match login_context(app, principal, gateway) {
        Ok(context) => context,
        Err(response) => return response,
    };
    let name = body.name.trim().to_owned();
    if !crate::valid_text(&name, 120) {
        return error(
            StatusCode::BAD_REQUEST,
            "Ungültiger Name für den Modellzugang.",
        );
    }
    match tokio::task::spawn_blocking(move || store.save_claude_agent_access(name, body.runner_id))
        .await
    {
        Ok(Ok(())) => private_json(serde_json::json!({"connected":true,"automatic_default":null})),
        Ok(Err(err)) => crate::db_error(err, RequestId::new()),
        Err(_) => crate::db_error(crate::store::StoreError::Internal, RequestId::new()),
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/model_gateway/claude_agent/support/stateless_claude_access_accepts_pending_or_runner_backed_provider_but_not_manual_models.rs"));
