use super::{error, login_context, private_json, Gateway};
use crate::{App, Principal};
use axum::{extract::State, http::StatusCode, response::Response, Extension, Json};
use factory_core::RequestId;
use factory_protocol::models::{ModelAccess, CLAUDE_AGENT_ACCESS};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Add {
    name: String,
    models: Vec<String>,
}

fn access(body: Add) -> Option<ModelAccess> {
    let name = body.name.trim().to_owned();
    let mut seen = std::collections::HashSet::new();
    if !crate::valid_text(&name, 120) || !(1..=256).contains(&body.models.len())
        || body.models.iter().any(|id| !crate::valid_text(id, 200)
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            || !seen.insert(id))
    {
        return None;
    }
    Some(ModelAccess { id: CLAUDE_AGENT_ACCESS.into(), name, models: body.models, transports: Default::default() })
}

pub(crate) async fn add(
    State(app): State<App>,
    Extension(principal): Extension<Principal>,
    gateway: Option<Extension<Gateway>>,
    Json(body): Json<Add>,
) -> Response {
    let (_, store) = match login_context(app, principal, gateway) {
        Ok(context) => context,
        Err(response) => return response,
    };
    let Some(access) = access(body) else {
        return error(StatusCode::BAD_REQUEST, "Name und eindeutige OpenCode-Modell-IDs ohne Provider oder Variante eingeben.");
    };
    match tokio::task::spawn_blocking(move || store.add_claude_agent_access(access)).await {
        Ok(Ok(_)) => private_json(serde_json::json!({"connected":true,"automatic_default":null})),
        Ok(Err(err)) => crate::db_error(err, RequestId::new()),
        Err(_) => crate::db_error(crate::store::StoreError::Internal, RequestId::new()),
    }
}

#[test]
fn only_catalog_ids_are_registered() {
    let input = |ids: &[&str]| Add { name: "Claude Agent".into(), models: ids.iter().map(|s| s.to_string()).collect() };
    assert_eq!(access(input(&["opus", "sonnet"])).unwrap().id, CLAUDE_AGENT_ACCESS);
    for invalid in [&[][..], &["claude-agent/opus"], &["opus#high"], &["opus", "opus"]] {
        assert!(access(input(invalid)).is_none());
    }
}
