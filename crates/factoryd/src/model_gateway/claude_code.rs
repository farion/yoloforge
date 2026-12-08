//! Keyless "Claude Code (Abo)" access: runners with the Claude Code backend use the
//! login of their installed Claude Code; the Factory stores no credential.
use super::{error, login_context, private_json, Gateway};
use crate::{store::Store, App, Principal};
use axum::{extract::State, http::StatusCode, response::Response, Extension, Json};
use factory_core::RequestId;
use factory_protocol::models::{ModelAccess, CLAUDE_CODE_ACCESS, CLAUDE_CODE_MODELS};
use serde::Deserialize;
use serde_json::json;

/// Connected means configured; whether a runner's Claude Code is signed in is only known on that runner.
pub(super) async fn status(store: Store) -> &'static str {
    match tokio::task::spawn_blocking(move || store.factory_models()).await {
        Ok(Ok(settings)) if settings.accesses.iter().any(|a| a.id == CLAUDE_CODE_ACCESS) => "ready",
        Ok(Ok(_)) => "not_connected",
        _ => "unavailable",
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Connect {
    name: String,
}

pub(crate) async fn connect(
    State(app): State<App>,
    Extension(principal): Extension<Principal>,
    gateway: Option<Extension<Gateway>>,
    Json(body): Json<Connect>,
) -> Response {
    let (_, store) = match login_context(app, principal, gateway) {
        Ok(context) => context,
        Err(response) => return response,
    };
    let name = body.name.trim().to_owned();
    if !crate::valid_text(&name, 120) {
        return error(StatusCode::BAD_REQUEST, "Ungültiger Name für den Modellzugang.");
    }
    let models = CLAUDE_CODE_MODELS.iter().map(|m| (*m).to_owned()).collect();
    let access = ModelAccess { id: CLAUDE_CODE_ACCESS.into(), name, models, transports: Default::default() };
    match tokio::task::spawn_blocking(move || store.add_claude_code_access(access)).await {
        Ok(Ok(default)) => private_json(json!({"connected":true,"automatic_default":default})),
        Ok(Err(err)) => crate::db_error(err, RequestId::new()),
        Err(_) => crate::db_error(crate::store::StoreError::Internal, RequestId::new()),
    }
}
