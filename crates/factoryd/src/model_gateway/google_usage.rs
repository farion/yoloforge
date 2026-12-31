//! Optional Google Cloud Monitoring reader; credentials never reach model execution.
use super::*;
use axum::Extension;
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use factory_protocol::provider_usage::{ProviderUsage, UsageIssue, UsageWindow};
use ring::{
    rand::SystemRandom,
    signature::{RsaKeyPair, RSA_PKCS1_SHA256},
};
use serde::Serialize;

const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const MONITORING: &str = "https://monitoring.googleapis.com";
const SERVICE: &str = "generativelanguage.googleapis.com";
const PREFIX: &str = "generativelanguage.googleapis.com/quota/";
// Published Gemini API quota metrics, including the legacy name for paid-tier requests.
const QUOTAS: [&str; 9] = [
    "generate_content_free_tier_requests",
    "generate_content_free_tier_input_token_count",
    "generate_requests_per_model",
    "generate_content_paid_tier_input_token_count",
    "generate_content_paid_tier_2_requests",
    "generate_content_paid_tier_2_input_token_count",
    "generate_content_paid_tier_3_requests",
    "generate_content_paid_tier_3_input_token_count",
    "generate_content_search_request_usage",
];

#[cfg(test)]
#[path = "../../tests/unit/model_gateway/google_usage_tests.rs"]
mod tests;

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct CloudSettings {
    pub project_id: String,
    pub client_email: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SaveCloudSettings {
    /// Null disables this optional integration.
    project_id: Option<String>,
    /// Omit to keep the stored key. JSON is accepted only on this admin endpoint.
    service_account_json: Option<String>,
}

pub(crate) struct CloudAccount {
    pub client_email: String,
    pub private_key_id: String,
    pub private_key: String,
}

pub(crate) struct CloudSource {
    pub alias: String,
    pub project: String,
    pub generation: String,
    pub account: CloudAccount,
}

#[derive(Default)]
pub(super) struct Cache {
    epoch: u64,
    loaded: bool,
    failed: bool,
    rows: BTreeMap<String, ProviderUsage>,
}

fn valid_project(project: &str) -> bool {
    (6..=30).contains(&project.len())
        && project.starts_with(|c: char| c.is_ascii_lowercase())
        && project.ends_with(|c: char| c.is_ascii_alphanumeric())
        && project
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn rsa_key(pem: &str) -> Option<RsaKeyPair> {
    let pem = pem
        .trim()
        .strip_prefix("-----BEGIN PRIVATE KEY-----")?
        .strip_suffix("-----END PRIVATE KEY-----")?;
    let der = STANDARD
        .decode(
            pem.chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>(),
        )
        .ok()?;
    RsaKeyPair::from_pkcs8(&der).ok()
}

fn parse_account(input: &str) -> Option<CloudAccount> {
    if input.len() > 32_768 {
        return None;
    }
    let value: Value = serde_json::from_str(input).ok()?;
    if value["type"] != "service_account" {
        return None;
    }
    let account = CloudAccount {
        client_email: value["client_email"].as_str()?.to_owned(),
        private_key_id: value["private_key_id"].as_str()?.to_owned(),
        private_key: value["private_key"].as_str()?.to_owned(),
    };
    if account.client_email.len() > 254
        || !account.client_email.ends_with(".iam.gserviceaccount.com")
        || !account.client_email.contains('@')
        || !account.client_email.bytes().all(|b| b.is_ascii_graphic())
        || account.private_key_id.len() > 200
        || !account
            .private_key_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric())
        || rsa_key(&account.private_key).is_none()
    {
        return None;
    }
    // Do not trust token_uri/universe_domain from imported JSON.
    Some(account)
}

pub(crate) async fn settings(
    State(app): State<crate::App>,
    Extension(principal): Extension<crate::Principal>,
    gateway: Option<Extension<Gateway>>,
    Path(alias): Path<String>,
) -> Response {
    let (_, store) = match login_context(app, principal, gateway) {
        Ok(ctx) => ctx,
        Err(response) => return response,
    };
    if KeyModelProvider::from_access_id(&alias) != Some(KeyModelProvider::Gemini) {
        return error(
            StatusCode::BAD_REQUEST,
            "Cloud-Kontingente sind nur für Gemini verfügbar.",
        );
    }
    match tokio::task::spawn_blocking(move || store.google_usage_settings(&alias)).await {
        Ok(Ok(settings)) => private_json(json!(settings)),
        _ => error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Cloud-Einstellungen konnten nicht geladen werden.",
        ),
    }
}

pub(crate) async fn save(
    State(app): State<crate::App>,
    Extension(principal): Extension<crate::Principal>,
    gateway: Option<Extension<Gateway>>,
    Path(alias): Path<String>,
    Json(body): Json<SaveCloudSettings>,
) -> Response {
    let (gateway, store) = match login_context(app, principal, gateway) {
        Ok(ctx) => ctx,
        Err(response) => return response,
    };
    if KeyModelProvider::from_access_id(&alias) != Some(KeyModelProvider::Gemini)
        || body
            .project_id
            .as_deref()
            .is_some_and(|p| !valid_project(p))
    {
        return error(
            StatusCode::BAD_REQUEST,
            "Gib eine gültige Google-Cloud-Projekt-ID für Gemini ein.",
        );
    }
    let account = match body.service_account_json.as_deref() {
        Some(input) => match parse_account(input) {
            Some(account) => Some(account),
            None => {
                return error(
                    StatusCode::BAD_REQUEST,
                    "Gib einen gültigen Service-Account-Schlüssel als JSON ein.",
                )
            }
        },
        None => None,
    };
    // Saving only writes local configuration. Network/authentication happens independently.
    tokio::spawn(async move {
        let id = alias.clone();
        let enabled = body.project_id.is_some();
        let result = tokio::task::spawn_blocking(move || {
            store.set_google_usage(&id, body.project_id.as_deref(), account)
        })
        .await;
        match result {
            Ok(Ok(())) => {
                let mut cache = gateway.0.google_usage.lock().await;
                cache.epoch = cache.epoch.wrapping_add(1);
                cache.rows.remove(&alias);
                if enabled {
                    cache.rows.insert(alias, ProviderUsage::default());
                }
                drop(cache);
                gateway.0.google_usage_wake.notify_one();
                private_json(json!({"saved":true}))
            }
            Ok(Err(crate::store::StoreError::Invalid(message))) => {
                error(StatusCode::BAD_REQUEST, message)
            }
            Ok(Err(crate::store::StoreError::NotFound)) => {
                error(StatusCode::NOT_FOUND, "Der Gemini-Zugang wurde entfernt.")
            }
            _ => error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Cloud-Einstellungen konnten nicht gespeichert werden.",
            ),
        }
    })
    .await
    .unwrap_or_else(|_| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Cloud-Einstellungen konnten nicht gespeichert werden.",
        )
    })
}

struct Token {
    generation: String,
    access: String,
    expires: u64,
    // Discover the metrics this project actually exposes, rather than requiring
    // every historic/free/paid-tier metric to exist.
    quotas: Option<(std::time::Instant, Vec<String>)>,
}

impl Gateway {
    pub(super) fn start_google_usage(
        &self,
        store: Store,
        stopping: Arc<std::sync::atomic::AtomicBool>,
    ) {
        let gateway = self.clone();
        tokio::spawn(async move {
            let mut tokens = BTreeMap::<String, Token>::new();
            loop {
                if stopping.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                let epoch = gateway.0.google_usage.lock().await.epoch;
                let db = store.clone();
                if let Ok(Ok(sources)) =
                    tokio::task::spawn_blocking(move || db.google_usage_sources()).await
                {
                    tokens.retain(|alias, token| {
                        sources
                            .iter()
                            .any(|s| &s.alias == alias && s.generation == token.generation)
                    });
                    {
                        let mut cache = gateway.0.google_usage.lock().await;
                        if cache.epoch == epoch {
                            cache.loaded = true;
                            cache.failed = false;
                            cache
                                .rows
                                .retain(|alias, _| sources.iter().any(|s| &s.alias == alias));
                            for source in &sources {
                                cache.rows.entry(source.alias.clone()).or_default();
                            }
                        }
                    }
                    let samples =
                        futures_util::future::join_all(sources.into_iter().map(|source| {
                            let old = tokens.remove(&source.alias);
                            let client = gateway.0.client.clone();
                            async move {
                                let result = tokio::time::timeout(
                                    Duration::from_secs(25),
                                    sample(&client, &source, old),
                                )
                                .await;
                                let (usage, token) = result
                                    .unwrap_or_else(|_| (failed(UsageIssue::RequestFailed), None));
                                (source.alias, usage, token)
                            }
                        }))
                        .await;
                    let mut cache = gateway.0.google_usage.lock().await;
                    if cache.epoch == epoch {
                        cache.rows.clear();
                        for (alias, usage, token) in samples {
                            if let Some(token) = token {
                                tokens.insert(alias.clone(), token);
                            }
                            cache.rows.insert(alias, usage);
                        }
                    }
                } else {
                    let mut cache = gateway.0.google_usage.lock().await;
                    cache.failed = true;
                    for row in cache.rows.values_mut() {
                        *row = failed(UsageIssue::RequestFailed);
                    }
                }
                tokio::select! {
                    _=tokio::time::sleep(Duration::from_secs(factory_protocol::provider_usage::REFRESH_SECONDS))=>{},
                    _=gateway.0.google_usage_wake.notified()=>{},
                }
            }
        });
    }

    pub(super) async fn overlay_google_usage(&self, rows: &mut [ProviderUsage]) {
        let cache = self.0.google_usage.lock().await;
        for row in rows.iter_mut().filter(|r| {
            KeyModelProvider::from_access_id(&r.access_id) == Some(KeyModelProvider::Gemini)
        }) {
            row.provider_id = "google".into();
            if let Some(sample) = cache.rows.get(&row.access_id) {
                row.windows = sample.windows.clone();
                row.checked_unix_ms = sample.checked_unix_ms;
                row.issue = if sample.checked_unix_ms.is_none() || sample.fresh(crate::unix_ms()) {
                    sample.issue
                } else {
                    Some(UsageIssue::RequestFailed)
                };
            } else {
                row.issue = if cache.failed {
                    Some(UsageIssue::RequestFailed)
                } else if cache.loaded {
                    Some(UsageIssue::CloudConfigurationRequired)
                } else {
                    None
                };
            }
        }
    }
}

fn failed(issue: UsageIssue) -> ProviderUsage {
    ProviderUsage {
        provider_id: "google".into(),
        checked_unix_ms: Some(crate::unix_ms()),
        issue: Some(issue),
        ..Default::default()
    }
}

fn assertion(account: &CloudAccount, now: u64) -> Option<String> {
    let key = rsa_key(&account.private_key)?;
    let header = URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(&json!({"alg":"RS256","typ":"JWT","kid":account.private_key_id}))
            .ok()?,
    );
    let claims = URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(&json!({
            "iss":account.client_email,"scope":"https://www.googleapis.com/auth/monitoring.read",
            "aud":TOKEN_URL,"iat":now,"exp":now+3600
        }))
        .ok()?,
    );
    let input = format!("{header}.{claims}");
    let mut signature = vec![0; key.public().modulus_len()];
    key.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        input.as_bytes(),
        &mut signature,
    )
    .ok()?;
    Some(format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature)))
}

async fn json_response(
    response: Result<reqwest::Response, reqwest::Error>,
) -> Result<Value, UsageIssue> {
    let response = response.map_err(|_| UsageIssue::RequestFailed)?;
    if matches!(response.status().as_u16(), 401 | 403) {
        return Err(UsageIssue::AuthenticationRequired);
    }
    if !response.status().is_success() {
        return Err(UsageIssue::RequestFailed);
    }
    key_provider::read_json(response)
        .await
        .ok_or(UsageIssue::RequestFailed)
}

async fn sample(
    client: &reqwest::Client,
    source: &CloudSource,
    old: Option<Token>,
) -> (ProviderUsage, Option<Token>) {
    let now = crate::unix_ms() / 1000;
    let mut token = if let Some(token) =
        old.filter(|t| t.generation == source.generation && t.expires > now + 60)
    {
        token
    } else {
        let Some(jwt) = assertion(&source.account, now) else {
            return (failed(UsageIssue::AuthenticationRequired), None);
        };
        let response = client
            .post(TOKEN_URL)
            .timeout(Duration::from_secs(8))
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", &jwt),
            ])
            .send()
            .await;
        // Google reports expired/revoked service-account keys as invalid_grant (400).
        if response
            .as_ref()
            .is_ok_and(|r| r.status() == StatusCode::BAD_REQUEST)
        {
            return (failed(UsageIssue::AuthenticationRequired), None);
        }
        let response = json_response(response).await;
        let value = match response {
            Ok(value) => value,
            Err(issue) => return (failed(issue), None),
        };
        let Some(access) = value["access_token"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 16_384)
        else {
            return (failed(UsageIssue::AuthenticationRequired), None);
        };
        Token {
            generation: source.generation.clone(),
            access: access.into(),
            expires: now + value["expires_in"].as_u64().unwrap_or(0).min(3600),
            quotas: None,
        }
    };
    if token
        .quotas
        .as_ref()
        .is_none_or(|(checked, _)| checked.elapsed() >= Duration::from_secs(900))
    {
        match discover_quotas_at(client, MONITORING, &source.project, &token.access).await {
            Ok(quotas) => token.quotas = Some((std::time::Instant::now(), quotas)),
            Err(issue) => {
                let keep = (!matches!(issue, UsageIssue::AuthenticationRequired)).then_some(token);
                return (failed(issue), keep);
            }
        }
    }
    let usage = load_quotas_at(
        client,
        MONITORING,
        &source.project,
        &token.access,
        &token.quotas.as_ref().expect("quota discovery completed").1,
        now,
    )
    .await
    .unwrap_or_else(failed);
    let token = (!matches!(usage.issue, Some(UsageIssue::AuthenticationRequired))).then_some(token);
    (usage, token)
}

async fn load_quotas_at(
    client: &reqwest::Client,
    base: &str,
    project: &str,
    access: &str,
    quotas: &[String],
    now: u64,
) -> Result<ProviderUsage, UsageIssue> {
    let start = day_start(now).unwrap_or(now).min(now.saturating_sub(600));
    let results = futures_util::future::try_join_all(quotas.iter().map(|quota| async move {
        let limits = series_at(
            client,
            base,
            project,
            access,
            &format!("{PREFIX}{quota}/limit"),
            now.saturating_sub(600),
            now,
        )
        .await?;
        if limits.is_empty() {
            return Ok((limits, Vec::new()));
        }
        let usage = series_at(
            client,
            base,
            project,
            access,
            &format!("{PREFIX}{quota}/usage"),
            start,
            now,
        )
        .await?;
        Ok::<_, UsageIssue>((limits, usage))
    }))
    .await?;
    let mut limits = Vec::new();
    let mut used = Vec::new();
    for (l, u) in results {
        limits.extend(l);
        used.extend(u);
    }
    Ok(parse_series(&limits, &used, now * 1000))
}

fn monitoring_error(status: StatusCode, body: &Value) -> UsageIssue {
    // Only known error categories leave the adapter. Upstream messages
    // may contain URLs, credentials or arbitrary user-controlled text.
    let reasons = body["error"]["details"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|detail| detail["reason"].as_str())
        .collect::<Vec<_>>();
    if reasons.contains(&"SERVICE_DISABLED") {
        return UsageIssue::CloudApiDisabled;
    }
    // timeSeries.list also returns this billing requirement without ErrorInfo.
    // Recognize only Google's fixed prefix; never expose its arbitrary message.
    if reasons.contains(&"BILLING_DISABLED")
        || reasons.contains(&"PROJECT_BILLING_DISABLED")
        || (status == StatusCode::FORBIDDEN
            && body["error"]["message"]
                .as_str()
                .is_some_and(|m| m.starts_with("This API method requires billing to be enabled.")))
    {
        return UsageIssue::CloudBillingRequired;
    }
    match status {
        StatusCode::UNAUTHORIZED => UsageIssue::AuthenticationRequired,
        StatusCode::FORBIDDEN => UsageIssue::CloudPermissionDenied,
        StatusCode::NOT_FOUND => UsageIssue::CloudResourceNotFound,
        StatusCode::BAD_REQUEST => UsageIssue::CloudInvalidRequest,
        _ => UsageIssue::RequestFailed,
    }
}

async fn monitoring_response(
    response: Result<reqwest::Response, reqwest::Error>,
) -> Result<Value, UsageIssue> {
    let response = response.map_err(|_| UsageIssue::RequestFailed)?;
    let status = response.status();
    let body = key_provider::read_json(response).await;
    if status.is_success() {
        body.ok_or(UsageIssue::RequestFailed)
    } else {
        Err(monitoring_error(status, &body.unwrap_or(Value::Null)))
    }
}

async fn discover_quotas_at(
    client: &reqwest::Client,
    base: &str,
    project: &str,
    token: &str,
) -> Result<Vec<String>, UsageIssue> {
    let mut types = std::collections::BTreeSet::new();
    let mut page = String::new();
    for _ in 0..8 {
        let value = monitoring_response(
            client
                .get(format!("{base}/v3/projects/{project}/metricDescriptors"))
                .bearer_auth(token)
                .timeout(Duration::from_secs(8))
                .query(&[
                    (
                        "filter",
                        format!("metric.type = starts_with(\"{PREFIX}generate\")"),
                    ),
                    ("fields", "metricDescriptors(type),nextPageToken".into()),
                    ("pageSize", "1000".into()),
                    ("pageToken", page),
                ])
                .send()
                .await,
        )
        .await?;
        for descriptor in value["metricDescriptors"].as_array().into_iter().flatten() {
            if let Some(kind) = descriptor["type"]
                .as_str()
                .filter(|s| s.starts_with(PREFIX))
            {
                types.insert(kind.to_owned());
            }
        }
        page = value["nextPageToken"].as_str().unwrap_or_default().into();
        if page.is_empty() {
            return Ok(QUOTAS
                .iter()
                .filter(|quota| {
                    types.contains(&format!("{PREFIX}{quota}/limit"))
                        && types.contains(&format!("{PREFIX}{quota}/usage"))
                })
                .map(|quota| (*quota).to_owned())
                .collect());
        }
    }
    Err(UsageIssue::RequestFailed)
}

fn timestamp(seconds: u64) -> Option<String> {
    chrono::DateTime::from_timestamp(i64::try_from(seconds).ok()?, 0).map(|d| d.to_rfc3339())
}

async fn series_at(
    client: &reqwest::Client,
    base: &str,
    project: &str,
    token: &str,
    metric: &str,
    start: u64,
    end: u64,
) -> Result<Vec<Value>, UsageIssue> {
    // Monitoring timeSeries.list requires exactly one metric type per query.
    let filter=format!("resource.type = \"{SERVICE}/Location\" AND resource.labels.project_id = \"{project}\" AND metric.type = \"{metric}\"");
    let mut page = String::new();
    let mut rows = Vec::new();
    for _ in 0..16 {
        let value = monitoring_response(
            client
                .get(format!("{base}/v3/projects/{project}/timeSeries"))
                .bearer_auth(token)
                .timeout(Duration::from_secs(8))
                .query(&[
                    ("filter", filter.clone()),
                    (
                        "interval.startTime",
                        timestamp(start).ok_or(UsageIssue::RequestFailed)?,
                    ),
                    (
                        "interval.endTime",
                        timestamp(end).ok_or(UsageIssue::RequestFailed)?,
                    ),
                    ("view", "FULL".into()),
                    ("pageSize", "100000".into()),
                    ("pageToken", page),
                ])
                .send()
                .await,
        )
        .await?;
        if value
            .get("executionErrors")
            .and_then(Value::as_array)
            .is_some_and(|e| !e.is_empty())
        {
            return Err(UsageIssue::RequestFailed);
        }
        if let Some(items) = value["timeSeries"].as_array() {
            rows.extend(items.iter().cloned());
        }
        if rows.len() > 2048 {
            return Err(UsageIssue::RequestFailed);
        }
        page = value["nextPageToken"].as_str().unwrap_or_default().into();
        if page.is_empty() {
            return Ok(rows);
        }
    }
    Err(UsageIssue::RequestFailed)
}

mod metrics;
use metrics::{day_start, parse_series};
