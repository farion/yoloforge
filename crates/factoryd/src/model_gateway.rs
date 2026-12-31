//! Factory model relay. Its keys do not authenticate any control API.
use crate::store::Store;
use anyhow::{ensure, Context, Result};
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use factory_protocol::models::{
    is_copilot_access, KeyModelProvider, COPILOT_INTEGRATION, OPENCODE_FREE_ACCESS,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use subtle::ConstantTimeEq;
use url::Url;

mod catalog;
pub(super) mod claude_agent;
mod copilot;
pub(crate) mod google_usage;
pub(super) mod key_provider;
mod native_tokens;
pub(super) mod opencode_free;
mod usage;

const CODEX: &str = "https://chatgpt.com/backend-api/codex/responses";

#[cfg(test)]
#[path = "../tests/unit/model_gateway/native_binding_tests.rs"]
mod native_binding_tests;

struct Registration {
    url: String,
    password: String,
}

#[derive(Clone)]
pub struct Gateway(Arc<Inner>);

type NativeGrant = (String, String, Vec<String>);
type NativeRequest = tokio::sync::OnceCell<Option<Value>>;

struct Inner {
    central: Registration,
    keys: Vec<[u8; 32]>,
    client: reqwest::Client,
    upstream: String,
    #[cfg(test)]
    copilot_test_upstream: Option<String>,
    pending: tokio::sync::Mutex<BTreeMap<String, PendingAuth>>,
    resolving: tokio::sync::Mutex<BTreeMap<NativeGrant, std::sync::Weak<NativeRequest>>>,
    usage_cache: tokio::sync::Mutex<BTreeMap<String, usage::Cached>>,
    usage_view: tokio::sync::Mutex<usage::UsageView>,
    google_usage: tokio::sync::Mutex<google_usage::Cache>,
    google_usage_wake: tokio::sync::Notify,
    status_observations: tokio::sync::Mutex<BTreeMap<(String, Option<String>), StatusObservation>>,
}

struct StatusObservation {
    state: &'static str,
    checked: Option<u64>,
    loading: bool,
}

impl Gateway {
    /// Desktop-managed runners authenticate with their revocable, runner-scoped
    /// device credential. Operator/admin control tokens are not model keys.
    async fn allows_runner(&self, headers: &HeaderMap, store: &Store) -> bool {
        if self.allows(headers) {
            return true;
        }
        let Some(token) = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .filter(|v| (32..=100).contains(&v.len()))
        else {
            return false;
        };
        let token = token.to_owned();
        let store = store.clone();
        matches!(tokio::task::spawn_blocking(move || store.authenticate_device(&token)).await,
            Ok(Ok(Some(device))) if device.role == factory_core::DeviceRole::Runner && device.runner_id.is_some())
    }

    pub fn managed(url: String, password: String, key: String) -> Result<Self> {
        let central = Registration { url, password };
        let url = Url::parse(&central.url).context("Invalid central OpenCode URL")?;
        ensure!(
            url.scheme() == "http"
                && matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))
                && url.username().is_empty()
                && url.password().is_none()
                && url.path() == "/"
                && url.query().is_none()
                && url.fragment().is_none()
                && central.password.len() >= 32,
            "Central OpenCode needs a private loopback registration"
        );
        ensure!(
            (32..=128).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic()),
            "Invalid Factory model key"
        );
        Ok(Self(Arc::new(Inner {
            central,
            keys: vec![Sha256::digest(key).into()],
            client: reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(5))
                .read_timeout(Duration::from_secs(310))
                .build()?,
            upstream: CODEX.into(),
            #[cfg(test)]
            copilot_test_upstream: None,
            pending: Default::default(),
            usage_cache: Default::default(),
            usage_view: Default::default(),
            google_usage: Default::default(),
            google_usage_wake: Default::default(),
            status_observations: Default::default(),
            resolving: Default::default(),
        })))
    }

    fn allows(&self, headers: &HeaderMap) -> bool {
        let Some(token) = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .filter(|v| (32..=128).contains(&v.len()))
        else {
            return false;
        };
        let hash: [u8; 32] = Sha256::digest(token).into();
        self.0
            .keys
            .iter()
            .fold(subtle::Choice::from(0), |ok, key| ok | key.ct_eq(&hash))
            .into()
    }

    async fn entries(&self) -> Option<Vec<Entry>> {
        let mut response = self
            .0
            .client
            .get(format!(
                "{}/api/credential",
                self.0.central.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.0.central.password))
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        let mut data = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if data.len() + chunk.len() > 1024 * 1024 {
                return None;
            }
            data.extend_from_slice(&chunk);
        }
        let payload: Credentials = serde_json::from_slice(&data).ok()?;
        Some(payload.data)
    }

    async fn binding(&self, store: Store, alias: String) -> Option<String> {
        tokio::task::spawn_blocking(move || store.model_binding(&alias))
            .await
            .ok()?
            .ok()?
    }

    async fn native_snapshot(
        &self,
        credential_id: &str,
    ) -> Result<Value, factory_protocol::provider_usage::UsageIssue> {
        use factory_protocol::provider_usage::UsageIssue;
        let entry = self
            .entries()
            .await
            .ok_or_else(|| {
                eprintln!("OpenAI status: central OpenCode credential inventory request failed");
                UsageIssue::RequestFailed
            })?
            .into_iter()
            .find(|entry| {
                entry.id == credential_id
                    && entry.integration_id == "openai"
                    && entry.value["type"] == "oauth"
            })
            .ok_or(UsageIssue::AuthenticationRequired)?;
        let response = self.0.client.post(format!("{}/api/rpc/yoloforge.native-auth/resolve",
            self.0.central.url.trim_end_matches('/')))
            .basic_auth("opencode",Some(&self.0.central.password))
            .timeout(Duration::from_secs(30))
            .json(&json!({"input":{"connection":{"type":"credential","id":entry.id,"label":entry.label,"method":"oauth"},
                "authorizationOnly":true}}))
            .send().await.map_err(|error| {
                eprintln!("OpenAI status: native authorization RPC transport failed (timeout={}, connect={})",
                    error.is_timeout(), error.is_connect());
                UsageIssue::RequestFailed
            })?;
        let status = response.status();
        let body = key_provider::read_json(response).await.ok_or_else(|| {
            eprintln!("OpenAI status: native authorization RPC returned invalid or oversized JSON");
            UsageIssue::RequestFailed
        })?;
        if !status.is_success() {
            let code = match body["type"].as_str() {
                Some(
                    code @ ("rpc.unavailable"
                    | "rpc.invalid_input"
                    | "rpc.method_not_found"
                    | "rpc.invalid_output"
                    | "rpc.internal"),
                ) => code,
                _ => "other",
            };
            eprintln!(
                "OpenAI status: native authorization RPC returned HTTP {status}, code={code}"
            );
            return Err(UsageIssue::RequestFailed);
        }
        let snapshot = body.get("output").ok_or_else(|| {
            // Never log the body: a successful RPC contains bearer credentials.
            eprintln!("OpenAI status: native authorization RPC returned no output");
            UsageIssue::RequestFailed
        })?;
        if snapshot["credential"].get("refresh").is_some()
            || snapshot["credential"]["access"]
                .as_str()
                .is_none_or(str::is_empty)
            || snapshot["credential"]["expires"]
                .as_u64()
                .is_none_or(|expires| expires <= crate::unix_ms())
            || snapshot["credential"]["accountID"]
                .as_str()
                .is_none_or(str::is_empty)
        {
            eprintln!("OpenAI status: native authorization RPC returned an incomplete or expired credential");
            return Err(UsageIssue::RequestFailed);
        }
        Ok(snapshot.clone())
    }

    async fn native_input(
        &self,
        alias: &str,
        credential_id: &str,
        models: &[String],
    ) -> Option<Value> {
        let provider = factory_opencode::native_access::integration(alias)?;
        let entry = self
            .entries()
            .await?
            .into_iter()
            .find(|entry| entry.id == credential_id && entry.integration_id == provider)?;
        let method = if provider == "openai" || provider == "github-copilot" {
            "oauth"
        } else {
            "key"
        };
        if entry.value["type"] != method {
            return None;
        }
        let mut input = json!({"providerID":provider,"models":models,
            "connection":{"type":"credential","id":entry.id,"label":entry.label,"method":method}});
        if provider == "github-copilot" {
            copilot::from_entry(&entry)?;
        }
        if let Some(provider) = KeyModelProvider::from_access_id(alias) {
            let credential = key_provider::from_entry(provider, &entry)?;
            if let Some(endpoint) = key_provider::native_endpoint(&credential) {
                input["endpoint"] = json!(endpoint);
            }
        }
        Some(input)
    }

    async fn native_access_snapshot(
        &self,
        alias: &str,
        credential_id: &str,
        models: &[String],
    ) -> Option<Value> {
        // Every caller has already checked its own runner token and current grant.
        // Share only overlapping RPCs. No completed credential is held by the map.
        let key = (alias.to_owned(), credential_id.to_owned(), models.to_vec());
        let request = {
            let mut active = self.0.resolving.lock().await;
            active.retain(|_, entry| entry.strong_count() != 0);
            match active
                .get(&key)
                .and_then(|entry| entry.upgrade())
                .filter(|rpc| rpc.get().is_none())
            {
                Some(rpc) => rpc,
                None => {
                    let rpc = Arc::new(NativeRequest::new());
                    active.insert(key, Arc::downgrade(&rpc));
                    rpc
                }
            }
        };
        let value = request
            .get_or_init(|| self.resolve_native(alias, credential_id, models))
            .await
            .as_ref()?;
        (value["credential"]["expires"].as_u64()? > crate::unix_ms()).then(|| value.clone())
    }

    async fn resolve_native(
        &self,
        alias: &str,
        credential_id: &str,
        models: &[String],
    ) -> Option<Value> {
        let input = self.native_input(alias, credential_id, models).await?;
        let response = self
            .0
            .client
            .post(format!(
                "{}/api/rpc/yoloforge.native-auth/resolve",
                self.0.central.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.0.central.password))
            .timeout(Duration::from_secs(30))
            .json(&json!({"input":input}))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        let body = key_provider::read_json(response).await?;
        let snapshot = body.get("output")?;
        if snapshot["credential"].get("refresh").is_some()
            || snapshot["credential"]["expires"]
                .as_u64()
                .is_none_or(|expires| expires <= crate::unix_ms())
            || !snapshot["models"].is_array()
            || snapshot["provider"]["id"].as_str()
                != factory_opencode::native_access::integration(alias)
        {
            return None;
        }
        Some(snapshot.clone())
    }

    /// Prepare a native account alias in the existing central OpenCode. Only
    /// control metadata crosses this boundary; generation stays in OpenCode.
    pub async fn prepare_native_merger(
        &self,
        store: Store,
        alias: &str,
        directory: &str,
    ) -> Result<()> {
        let id = self
            .binding(store.clone(), alias.to_owned())
            .await
            .context("Native model access is not connected")?;
        let alias = alias.to_owned();
        let access = tokio::task::spawn_blocking(move || store.factory_models())
            .await?
            .map_err(|error| anyhow::anyhow!("Factory model catalog: {error:?}"))?
            .accesses
            .into_iter()
            .find(|access| access.id == alias)
            .context("Native model access is missing")?;
        let mut input = self
            .native_input(&access.id, &id, &access.models)
            .await
            .context("Native model credential or endpoint is unavailable")?;
        input
            .as_object_mut()
            .expect("native input")
            .remove("models");
        input["access"] = json!({"id":access.id,"name":access.name,"models":access.models});
        self.bind_native_location(directory, input).await
    }

    async fn bind_native_location(&self, directory: &str, input: Value) -> Result<()> {
        const PATH: &str = "/api/rpc/yoloforge.native-auth/bind";
        let response = self
            .0
            .client
            .post(format!(
                "{}{PATH}",
                self.0.central.url.trim_end_matches('/')
            ))
            .query(&[("location[directory]", directory)])
            .basic_auth("opencode", Some(&self.0.central.password))
            .timeout(Duration::from_secs(30))
            .json(&json!({"input":input}))
            .send()
            .await
            .map_err(|_| anyhow::anyhow!("OpenCode native-auth/bind transport unavailable"))?;
        factory_opencode::RequestFailure::check_response(response, reqwest::Method::POST, PATH)
            .await?;
        Ok(())
    }

    pub(super) async fn access_status(&self, store: Store, alias: String) -> &'static str {
        if alias == factory_protocol::models::CLAUDE_AGENT_ACCESS {
            return match tokio::task::spawn_blocking(move || store.factory_models()).await {
                Ok(Ok(settings)) if settings.accesses.iter().any(|a| a.id == alias) => "local_only",
                Ok(Ok(_)) => "not_connected",
                _ => "unavailable",
            };
        }
        if alias == OPENCODE_FREE_ACCESS {
            return opencode_free::status(self, store).await;
        }
        let provider = factory_protocol::models::KeyModelProvider::from_access_id(&alias);
        let copilot = is_copilot_access(&alias);
        let credential_id = match tokio::task::spawn_blocking({
            let store = store.clone();
            let alias = alias.clone();
            move || store.model_binding(&alias)
        })
        .await
        {
            Ok(Ok(Some(id))) => id,
            Ok(Ok(None)) => return "not_connected",
            _ => return "unavailable",
        };
        let ready = match provider {
            Some(provider) => key_provider::credential(self, provider, &credential_id)
                .await
                .is_some(),
            None if copilot => copilot::credential(self, &credential_id).await.is_some(),
            None => native_tokens::resolve(self, store.clone(), &alias, &credential_id)
                .await
                .is_some(),
        };
        if ready {
            "ready"
        } else {
            "unavailable"
        }
    }

    /// UI status never waits for the credential inventory or provider RPC.
    /// Cache only the resulting state, never the inventory or authorization data.
    async fn observed_access_status(&self, alias: String) -> Value {
        let view = self.0.usage_view.lock().await;
        let Some((_, bindings)) = view.identity.as_ref() else {
            return json!({"state":"checking","checked_unix_ms":null,"refreshing":true});
        };
        if !view
            .catalog
            .as_ref()
            .is_some_and(|catalog| catalog.accesses.iter().any(|access| access.id == alias))
        {
            return json!({"state":"not_connected","checked_unix_ms":null,"refreshing":false});
        }
        let key = (alias.clone(), bindings.get(&alias).cloned());
        drop(view);
        let cache = self.0.status_observations.lock().await;
        let Some(entry) = cache.get(&key) else {
            return json!({"state":"checking","checked_unix_ms":null,"refreshing":true});
        };
        json!({"state":entry.state,"checked_unix_ms":entry.checked,"refreshing":entry.loading})
    }

    fn oauth(&self, alias: &str, suffix: &str) -> reqwest::RequestBuilder {
        self.0
            .client
            .post(format!(
                "{}/api/integration/{}/connect/oauth{suffix}",
                self.0.central.url.trim_end_matches('/'),
                oauth_integration(alias)
            ))
            .basic_auth("opencode", Some(&self.0.central.password))
    }
}

fn oauth_integration(alias: &str) -> &'static str {
    if is_copilot_access(alias) {
        COPILOT_INTEGRATION
    } else {
        "openai"
    }
}

#[derive(Deserialize)]
struct Credentials {
    data: Vec<Entry>,
}
#[derive(Deserialize)]
struct Entry {
    id: String,
    #[serde(rename = "integrationID")]
    integration_id: String,
    label: String,
    #[serde(default)]
    active: bool,
    value: Value,
}
struct OAuthAccess {
    access: String,
    metadata: Account,
}
struct Account {
    account_id: String,
}

pub(super) fn routes(gateway: Gateway, store: Store) -> Router {
    Router::new()
        .route("/v1/model-gateway/catalog", get(catalog))
        .route("/v1/model-access/{access}/native", get(native_access))
        .route("/v1/model-gateway/{access}/responses", post(responses))
        .route(
            "/v1/model-gateway/{access}/chat/completions",
            post(key_provider::chat),
        )
        .route(
            "/v1/model-gateway/{access}/messages",
            post(key_provider::messages),
        )
        .route(
            "/v1/model-gateway/{access}/models/{operation}",
            post(key_provider::gemini),
        )
        .layer(DefaultBodyLimit::max(4 * 1024 * 1024))
        .with_state((gateway, store))
}

async fn native_access(
    State((gateway, store)): State<(Gateway, Store)>,
    Path(alias): Path<String>,
    headers: HeaderMap,
) -> Response {
    if !gateway.allows_runner(&headers, &store).await {
        return error(
            StatusCode::UNAUTHORIZED,
            "Factory runner authorization required",
        );
    }
    if factory_opencode::native_access::integration(&alias).is_none() {
        return error(
            StatusCode::BAD_REQUEST,
            "This access does not use a native provider",
        );
    }
    let lookup = alias.clone();
    let Ok(Ok(grant)) =
        tokio::task::spawn_blocking(move || store.native_model_grant(&lookup)).await
    else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Factory model catalog unavailable",
        );
    };
    let Some((binding, models)) = grant else {
        return error(StatusCode::NOT_FOUND, "Factory model access unavailable");
    };
    let Some(id) = binding else {
        return error(
            StatusCode::NOT_FOUND,
            "Native model access is not connected",
        );
    };
    let Some(mut snapshot) = gateway.native_access_snapshot(&alias, &id, &models).await else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Native OpenCode provider authorization failed; check the Factory OpenCode log",
        );
    };
    snapshot["models"]
        .as_array_mut()
        .expect("validated models")
        .retain(|model| {
            model["id"]
                .as_str()
                .is_some_and(|id| models.iter().any(|allowed| allowed == id))
        });
    private_json(snapshot)
}

fn error(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({
            "error":{"message":message},
            "code":factory_protocol::ErrorCode::InvalidRequest,
            "message":message,
            "request_id":factory_core::RequestId::new()
        })),
    )
        .into_response()
}

async fn catalog(State((gateway, store)): State<(Gateway, Store)>, headers: HeaderMap) -> Response {
    if !gateway.allows_runner(&headers, &store).await {
        return error(StatusCode::UNAUTHORIZED, "Factory model key required");
    }
    let Ok(Ok((settings, bound))) = tokio::task::spawn_blocking(move || {
        Ok::<_, crate::store::StoreError>((store.factory_models()?, store.model_bindings()?))
    })
    .await
    else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Factory model catalog unavailable",
        );
    };
    let accesses: Vec<_> = settings
        .accesses
        .into_iter()
        .filter(|a| a.id == OPENCODE_FREE_ACCESS || bound.contains(&a.id))
        .collect();
    Json(accesses).into_response()
}

async fn responses(
    State((gateway, store)): State<(Gateway, Store)>,
    Path(alias): Path<String>,
    headers: HeaderMap,
    Json(mut data): Json<Value>,
) -> Response {
    if is_copilot_access(&alias) {
        return copilot::relay(
            (gateway, store),
            alias,
            headers,
            data,
            factory_protocol::models::ModelTransport::Responses,
        )
        .await;
    }
    if !gateway.allows_runner(&headers, &store).await {
        return error(StatusCode::UNAUTHORIZED, "Factory model key required");
    }
    let Some(body) = data.as_object_mut() else {
        return error(StatusCode::BAD_REQUEST, "Invalid Responses request");
    };
    let Some(model) = body.get("model").and_then(Value::as_str).map(str::to_owned) else {
        return error(StatusCode::BAD_REQUEST, "Model required");
    };
    let Some(credential_id) = gateway.binding(store.clone(), alias.clone()).await else {
        return error(StatusCode::NOT_FOUND, "Factory model access unavailable");
    };
    let catalog_store = store.clone();
    let Ok(Ok(settings)) =
        tokio::task::spawn_blocking(move || catalog_store.factory_models()).await
    else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Factory model catalog unavailable",
        );
    };
    if !settings
        .accesses
        .iter()
        .any(|a| a.id == alias && a.models.contains(&model))
    {
        return error(StatusCode::FORBIDDEN, "Model not permitted for this access");
    }
    if body.contains_key("previous_response_id") || body.contains_key("conversation") {
        return error(
            StatusCode::BAD_REQUEST,
            "Stateful Responses requests are not supported",
        );
    }
    body.insert("store".into(), Value::Bool(false));
    body.insert("stream".into(), Value::Bool(true));
    body.remove("max_output_tokens");
    body.entry("instructions").or_insert_with(|| {
        json!(factory_core::embedded_prompt!(
            "shared/responses-instructions.md"
        ))
    });
    let Some(credential) =
        native_tokens::resolve(&gateway, store.clone(), &alias, &credential_id).await
    else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Factory model access not ready",
        );
    };
    let result = gateway
        .0
        .client
        .post(&gateway.0.upstream)
        .bearer_auth(credential.access)
        .header("ChatGPT-Account-Id", credential.metadata.account_id)
        .header("Originator", "opencode")
        .header(header::ACCEPT, "text/event-stream")
        .json(&data)
        .send()
        .await;
    match result {
        Ok(response) if response.status().is_success() => model_stream(response).await,
        Ok(response) => error(
            StatusCode::BAD_GATEWAY,
            &format!(
                "Model provider rejected the request (HTTP {})",
                response.status().as_u16()
            ),
        ),
        Err(_) => error(StatusCode::BAD_GATEWAY, "Model provider unavailable"),
    }
}

async fn model_stream(mut response: reqwest::Response) -> Response {
    use futures_util::StreamExt;
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_ascii_lowercase());
    let rejected = |format| {
        eprintln!("Model gateway: ChatGPT returned {format} instead of an event stream");
        error(
            StatusCode::BAD_GATEWAY,
            &format!("ChatGPT hat keinen Modell-Stream geliefert ({format})."),
        )
    };
    let body = match content_type.as_deref() {
        Some("text/event-stream") => Body::from_stream(response.bytes_stream()),
        // The ChatGPT Codex endpoint can send SSE without a Content-Type.
        // Inspect only a bounded prefix and replay each chunk unchanged.
        None if !response.headers().contains_key(header::CONTENT_TYPE) => {
            let mut prefix = Vec::new();
            let mut chunks = Vec::new();
            let sniff = async {
                while let Some(chunk) = response.chunk().await? {
                    let limit = (1024 - prefix.len()).min(chunk.len());
                    prefix.extend_from_slice(&chunk[..limit]);
                    chunks.push(chunk);
                    match event_stream_prefix(&prefix) {
                        Some(valid) => return Ok::<_, reqwest::Error>(valid),
                        None if prefix.len() == 1024 => break,
                        None => {}
                    }
                }
                Ok(false)
            };
            match tokio::time::timeout(Duration::from_secs(30), sniff).await {
                Ok(Ok(true)) => Body::from_stream(
                    futures_util::stream::iter(chunks.into_iter().map(Ok::<_, reqwest::Error>))
                        .chain(response.bytes_stream()),
                ),
                Ok(Ok(false)) => return rejected("kein SSE ohne Content-Type"),
                _ => return rejected("Streambeginn nicht verfügbar"),
            }
        }
        Some("text/html") => return rejected("HTML"),
        Some("application/json" | "application/problem+json") => return rejected("JSON"),
        _ => return rejected("anderes Format"),
    };
    ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response()
}

fn event_stream_prefix(bytes: &[u8]) -> Option<bool> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    for line in bytes.split_inclusive(|b| matches!(b, b'\n' | b'\r')) {
        // A first event can be large (for example if it echoes tool schemas).
        // The field name is sufficient; don't wait for the full data line.
        if line.starts_with(b"data:") {
            return Some(true);
        }
        let Some((end, line)) = line.split_last() else {
            continue;
        };
        if !matches!(end, b'\n' | b'\r') {
            return None;
        }
        if line.is_empty() || line.starts_with(b":") {
            continue;
        }
        // `event:`, `id:` and `retry:` are valid metadata, not proof of a payload.
        if ![b"event:".as_slice(), b"id:", b"retry:"]
            .iter()
            .any(|key| line.starts_with(key))
        {
            return Some(false);
        }
    }
    None
}

struct PendingAuth {
    prompt: OAuthPrompt,
    attempt: String,
    label: String,
    expires: u64,
    completing: bool,
    previous: Option<(String, String)>,
    name: Option<String>,
    cancel: Arc<tokio::sync::Notify>,
    auto: bool,
}

#[derive(Clone, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct OAuthPrompt {
    #[serde(rename = "attemptID")]
    attempt_id: String,
    url: String,
    instructions: String,
    mode: String,
}

#[derive(Deserialize)]
pub(super) struct FinishAuth {
    attempt_id: String,
    code: Option<String>,
}

fn private_json(body: Value) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

mod credential_cleanup;
use credential_cleanup::clean_credential;
pub(super) use credential_cleanup::start_credential_cleanup;

include!("model_gateway/authentication.rs");

#[cfg(test)]
#[path = "../tests/unit/model_gateway/tests.rs"]
mod tests;
