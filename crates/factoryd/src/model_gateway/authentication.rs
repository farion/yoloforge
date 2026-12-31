// Account connection and OAuth flow handlers, in the gateway module context.
fn login_context(
    app: super::App,
    principal: super::Principal,
    gateway: Option<axum::Extension<Gateway>>,
) -> Result<(Gateway, Store), Response> {
    if principal.role != factory_core::DeviceRole::Admin {
        return Err(error(
            StatusCode::FORBIDDEN,
            "Nur Factory-Admins können Modellzugänge verbinden",
        ));
    }
    gateway
        .map(|axum::Extension(gateway)| (gateway, app.store))
        .ok_or_else(|| {
            error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Factory model gateway not configured",
            )
        })
}

pub(super) async fn remove_access(
    State(app): State<super::App>,
    axum::Extension(principal): axum::Extension<super::Principal>,
    gateway: Option<axum::Extension<Gateway>>,
    Path(alias): Path<String>,
) -> Response {
    let (gateway, store) = match login_context(app, principal, gateway) {
        Ok(ctx) => ctx,
        Err(response) => return response,
    };
    // Complete local revocation and credential cleanup even if the UI closes.
    tokio::spawn(async move {
        let pending = gateway.0.pending.lock().await;
        if pending
            .get(&alias)
            .is_some_and(|p| p.completing || p.expires > crate::unix_ms())
        {
            return error(
                StatusCode::CONFLICT,
                "Die Anmeldung für diesen Modellzugang läuft noch.",
            );
        }
        let db = store.clone();
        let (settings, credential) =
            match tokio::task::spawn_blocking(move || db.remove_model_access(&alias)).await {
                Ok(Ok(result)) => result,
                Ok(Err(err)) => return crate::db_error(err, factory_core::RequestId::new()),
                Err(_) => {
                    return crate::db_error(
                        crate::store::StoreError::Internal,
                        factory_core::RequestId::new(),
                    )
                }
            };
        drop(pending);
        let mut credential_removed = true;
        if let Some(credential) = credential {
            credential_removed = clean_credential(&gateway, &credential).await;
            if credential_removed {
                let _ = tokio::task::spawn_blocking(move || {
                    store.finish_model_credential_cleanup(&credential)
                })
                .await;
            }
        }
        private_json(json!({"settings":settings,"credential_removed":credential_removed}))
    })
    .await
    .unwrap_or_else(|_| {
        crate::db_error(
            crate::store::StoreError::Internal,
            factory_core::RequestId::new(),
        )
    })
}

pub(super) async fn active_attempt(
    State(app): State<super::App>,
    axum::Extension(principal): axum::Extension<super::Principal>,
    gateway: Option<axum::Extension<Gateway>>,
    Path((alias, provider)): Path<(String, String)>,
) -> Response {
    if provider != oauth_integration(&alias) {
        return error(StatusCode::NOT_FOUND, "Unknown OAuth provider");
    }
    let (gateway, _) = match login_context(app, principal, gateway) {
        Ok(ctx) => ctx,
        Err(response) => return response,
    };
    let attempts = gateway.0.pending.lock().await;
    let Some(active) = attempts
        .get(&alias)
        .filter(|p| p.completing || p.expires > crate::unix_ms())
    else {
        return error(
            StatusCode::NOT_FOUND,
            "Für diesen Modellzugang läuft keine Anmeldung.",
        );
    };
    private_json(json!(active.prompt))
}

pub(super) async fn begin(
    State(app): State<super::App>,
    axum::Extension(principal): axum::Extension<super::Principal>,
    gateway: Option<axum::Extension<Gateway>>,
    Path((alias, provider)): Path<(String, String)>,
) -> Response {
    if provider != oauth_integration(&alias) {
        return error(StatusCode::NOT_FOUND, "Unknown OAuth provider");
    }
    let (gateway, store) = match login_context(app, principal, gateway) {
        Ok(ctx) => ctx,
        Err(e) => return e,
    };
    begin_attempt(gateway, store, alias, None).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NameAccess {
    name: String,
}

pub(super) async fn begin_named(
    State(app): State<super::App>,
    axum::Extension(principal): axum::Extension<super::Principal>,
    gateway: Option<axum::Extension<Gateway>>,
    Path((alias, provider)): Path<(String, String)>,
    Json(body): Json<NameAccess>,
) -> Response {
    if provider != oauth_integration(&alias) {
        return error(StatusCode::NOT_FOUND, "Unknown OAuth provider");
    }
    let (gateway, store) = match login_context(app, principal, gateway) {
        Ok(ctx) => ctx,
        Err(e) => return e,
    };
    let name = body.name.trim();
    if !crate::valid_text(name, 120)
        || !(is_copilot_access(&alias)
            || alias
                .strip_prefix("factory-openai-")
                .is_some_and(|id| id.parse::<factory_core::RequestId>().is_ok()))
    {
        return error(
            StatusCode::BAD_REQUEST,
            "Bitte einen gültigen Zugangsnamen angeben.",
        );
    }
    begin_attempt(gateway, store, alias, Some(name.into())).await
}

async fn begin_attempt(
    gateway: Gateway,
    store: Store,
    alias: String,
    name: Option<String>,
) -> Response {
    if factory_protocol::models::KeyModelProvider::from_access_id(&alias).is_some() {
        return error(StatusCode::BAD_REQUEST, "Use an API key for this provider");
    }
    let catalog = store.clone();
    let Ok(Ok(settings)) = tokio::task::spawn_blocking(move || catalog.factory_models()).await
    else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Factory model catalog unavailable",
        );
    };
    if let Some(name) = &name {
        if settings.accesses.len() >= 64
            || settings
                .accesses
                .iter()
                .any(|a| a.id == alias || a.name.trim().to_lowercase() == name.to_lowercase())
        {
            return error(
                StatusCode::CONFLICT,
                "Der Name ist bereits vergeben oder das Zugangslimit ist erreicht.",
            );
        }
    } else if !settings.accesses.iter().any(|a| a.id == alias) {
        return error(
            StatusCode::NOT_FOUND,
            "Create the named Factory model access first",
        );
    }
    let previous = if let Some(id) = gateway.binding(store.clone(), alias.clone()).await {
        let account = match gateway.entries().await.and_then(|entries| {
            entries
                .into_iter()
                .find(|e| e.id == id && e.integration_id == oauth_integration(&alias))
        }) {
            Some(entry) => oauth_account(&gateway, &entry).await,
            None => None,
        };
        let Some(account) = account else {
            return error(StatusCode::CONFLICT, "Der bisherige Kontoinhaber lässt sich nicht prüfen. Einen neuen benannten Zugang anlegen.");
        };
        Some((id, account))
    } else {
        None
    };
    let mut attempts = gateway.0.pending.lock().await;
    attempts.retain(|_, pending| pending.completing || pending.expires > crate::unix_ms());
    // The upstream model catalog is scoped to the active account. Serialize
    // OAuth, but never switch accounts for inference.
    if !attempts.is_empty() {
        return error(
            StatusCode::CONFLICT,
            "An OAuth attempt for this access is already in progress",
        );
    }
    let copilot = is_copilot_access(&alias);
    let method = if copilot {
        "device"
    } else {
        "chatgpt-headless"
    };
    if !wait_for_oauth_method(&gateway, oauth_integration(&alias), method).await {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "OpenCode bietet diese Anmeldung noch nicht an. Bitte erneut versuchen.",
        );
    }
    let label = format!("{alias}-{}", factory_core::RequestId::new());
    let mut input = json!({"methodID":method,"label":label});
    if copilot {
        input["answer"] = json!({"deploymentType":"github.com"});
    }
    let response = gateway
        .oauth(&alias, "")
        .timeout(Duration::from_secs(10))
        .json(&input)
        .send()
        .await;
    let Ok(response) = response.and_then(reqwest::Response::error_for_status) else {
        return error(
            StatusCode::BAD_GATEWAY,
            if copilot {
                "Die GitHub-Anmeldung konnte nicht gestartet werden. Bitte erneut versuchen."
            } else {
                "Die ChatGPT-Anmeldung konnte nicht gestartet werden. Bitte erneut versuchen."
            },
        );
    };
    #[derive(Deserialize)]
    struct ResultPrompt {
        data: OAuthPrompt,
    }
    let Ok(ResultPrompt { data: prompt }) = response.json().await else {
        return error(
            StatusCode::BAD_GATEWAY,
            "Unexpected OpenCode OAuth response",
        );
    };
    if !prompt
        .attempt_id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || prompt.attempt_id.is_empty()
        || !matches!(prompt.mode.as_str(), "auto" | "code")
        || !Url::parse(&prompt.url).is_ok_and(|url| {
            url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.host_str()
                    == Some(if copilot {
                        "github.com"
                    } else {
                        "auth.openai.com"
                    })
                && (!copilot || url.path() == "/login/device")
        })
    {
        return error(StatusCode::BAD_GATEWAY, "Unexpected OpenCode OAuth prompt");
    }
    attempts.insert(
        alias,
        PendingAuth {
            prompt: prompt.clone(),
            attempt: prompt.attempt_id.clone(),
            label,
            expires: crate::unix_ms().saturating_add(15 * 60 * 1000),
            completing: false,
            previous,
            name,
            cancel: Arc::new(tokio::sync::Notify::new()),
            auto: prompt.mode == "auto",
        },
    );
    private_json(json!(prompt))
}

async fn wait_for_oauth_method(gateway: &Gateway, integration: &str, method: &str) -> bool {
    #[derive(Deserialize)]
    struct Method {
        id: Option<String>,
        #[serde(rename = "type")]
        kind: String,
    }
    #[derive(Deserialize)]
    struct Integration {
        methods: Vec<Method>,
    }
    #[derive(Deserialize)]
    struct Reply {
        data: Integration,
    }
    let url = format!(
        "{}/api/integration/{integration}",
        gateway.0.central.url.trim_end_matches('/')
    );
    let wait = async {
        loop {
            let response = gateway
                .0
                .client
                .get(&url)
                .basic_auth("opencode", Some(&gateway.0.central.password))
                .timeout(Duration::from_secs(2))
                .send()
                .await;
            if let Ok(response) = response.and_then(reqwest::Response::error_for_status) {
                if response.json::<Reply>().await.is_ok_and(|r| {
                    r.data
                        .methods
                        .iter()
                        .any(|m| m.kind == "oauth" && m.id.as_deref() == Some(method))
                }) {
                    return true;
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(8), wait)
        .await
        .unwrap_or(false)
}

async fn discovered_models(gateway: &Gateway, credential: &str) -> Option<Vec<String>> {
    let active = |entries: Vec<Entry>| {
        entries
            .into_iter()
            .any(|e| e.id == credential && e.integration_id == "openai" && e.active)
    };
    for _ in 0..8 {
        if active(gateway.entries().await?) {
            let response = gateway
                .0
                .client
                .get(format!(
                    "{}/api/model",
                    gateway.0.central.url.trim_end_matches('/')
                ))
                .basic_auth("opencode", Some(&gateway.0.central.password))
                .timeout(Duration::from_secs(4))
                .send()
                .await
                .ok()?;
            let value: Value = response.error_for_status().ok()?.json().await.ok()?;
            let models: Vec<_> = catalog::entries(&value, "openai")?.into_keys().collect();
            if !models.is_empty() && active(gateway.entries().await?) {
                return Some(models);
            }
        }
        tokio::time::sleep(Duration::from_millis(350)).await;
    }
    None
}

pub(super) async fn status(
    gateway: Option<axum::Extension<Gateway>>,
    Path(alias): Path<String>,
) -> Response {
    let Some(axum::Extension(gateway)) = gateway else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Factory model gateway not configured",
        );
    };
    private_json(gateway.observed_access_status(alias).await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CancelAuth {
    attempt_id: String,
}

pub(super) async fn completion_status(
    State(app): State<super::App>,
    axum::Extension(principal): axum::Extension<super::Principal>,
    gateway: Option<axum::Extension<Gateway>>,
    Path((alias, provider, attempt)): Path<(String, String, String)>,
) -> Response {
    if provider != oauth_integration(&alias) {
        return error(StatusCode::NOT_FOUND, "Unknown OAuth provider");
    }
    if principal.role != factory_core::DeviceRole::Admin {
        return error(
            StatusCode::FORBIDDEN,
            "Nur Factory-Admins können Modellzugänge verbinden",
        );
    }
    // A committed receipt remains readable even when the model gateway is down.
    let pending = match &gateway {
        Some(axum::Extension(gateway)) => Some(gateway.0.pending.lock().await),
        None => None,
    };
    let live = pending
        .as_ref()
        .and_then(|p| p.get(&alias))
        .filter(|p| p.attempt == attempt);
    let a = alias.clone();
    let id = attempt.clone();
    let store = app.store;
    let status = match tokio::task::spawn_blocking(move || store.oauth_completion(&a, &id)).await {
        Ok(Ok(Some(Some(receipt)))) => receipt,
        Ok(Ok(Some(None))) if live.is_some_and(|p| p.completing) => json!({"state":"completing"}),
        Ok(Ok(Some(None))) => json!({"state":"interrupted"}),
        Ok(Ok(None)) if live.is_some_and(|p| p.expires > crate::unix_ms()) => {
            json!({"state":"not_started"})
        }
        Ok(Ok(None)) => json!({"state":"expired"}),
        _ => {
            return error(
                StatusCode::SERVICE_UNAVAILABLE,
                "OAuth completion status unavailable",
            )
        }
    };
    private_json(json!({"attempt_id":attempt,"access_id":alias,"outcome":status}))
}

pub(super) async fn cancel(
    State(app): State<super::App>,
    axum::Extension(principal): axum::Extension<super::Principal>,
    gateway: Option<axum::Extension<Gateway>>,
    Path((alias, provider)): Path<(String, String)>,
    Json(body): Json<CancelAuth>,
) -> Response {
    if provider != oauth_integration(&alias) {
        return error(StatusCode::NOT_FOUND, "Unknown OAuth provider");
    }
    let (gateway, store) = match login_context(app, principal, gateway) {
        Ok(ctx) => ctx,
        Err(e) => return e,
    };
    let mut pending = gateway.0.pending.lock().await;
    let Some(attempt) = pending.get(&alias).filter(|p| p.attempt == body.attempt_id) else {
        return private_json(json!({"cancelled":true}));
    };
    let a = alias.clone();
    let id = body.attempt_id.clone();
    let _ = tokio::task::spawn_blocking(move || {
        store.record_oauth_outcome(&a, &id, &json!({"cancelled":true}))
    })
    .await;
    attempt.cancel.notify_one();
    let attempt = pending.remove(&alias).expect("validated attempt").attempt;
    drop(pending);
    let _ = gateway
        .0
        .client
        .delete(format!(
            "{}/api/integration/{}/connect/oauth/{attempt}",
            gateway.0.central.url.trim_end_matches('/'),
            oauth_integration(&alias)
        ))
        .basic_auth("opencode", Some(&gateway.0.central.password))
        .timeout(Duration::from_secs(5))
        .send()
        .await;
    private_json(json!({"cancelled":true}))
}

pub(super) async fn finish(
    State(app): State<super::App>,
    axum::Extension(principal): axum::Extension<super::Principal>,
    gateway: Option<axum::Extension<Gateway>>,
    Path((alias, provider)): Path<(String, String)>,
    Json(body): Json<FinishAuth>,
) -> Response {
    if provider != oauth_integration(&alias) {
        return error(StatusCode::NOT_FOUND, "Unknown OAuth provider");
    }
    let (gateway, store) = match login_context(app, principal, gateway) {
        Ok(ctx) => ctx,
        Err(e) => return e,
    };
    if body.code.as_ref().is_some_and(|code| code.len() > 4096) {
        return error(StatusCode::BAD_REQUEST, "Invalid OAuth code");
    }
    let (label, previous, name, cancel, auto) = {
        let mut attempts = gateway.0.pending.lock().await;
        let Some(found) = attempts
            .get_mut(&alias)
            .filter(|p| p.attempt == body.attempt_id && p.expires > crate::unix_ms())
        else {
            return error(
                StatusCode::NOT_FOUND,
                "OAuth attempt unavailable or expired",
            );
        };
        if found.completing {
            return error(StatusCode::CONFLICT, "OAuth completion already in progress");
        }
        let db = store.clone();
        let a = alias.clone();
        let id = body.attempt_id.clone();
        match tokio::task::spawn_blocking(move || db.begin_oauth_completion(&a, &id)).await {
            Ok(Ok(true)) => {}
            Ok(Ok(false)) => {
                return error(
                    StatusCode::CONFLICT,
                    "OAuth completion was already submitted",
                )
            }
            _ => {
                return error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "OAuth completion could not be recorded",
                )
            }
        }
        found.completing = true;
        (
            found.label.clone(),
            found.previous.clone(),
            found.name.clone(),
            found.cancel.clone(),
            found.auto,
        )
    };
    // Keep the centrally started completion alive even if the desktop request disconnects.
    let copilot = is_copilot_access(&alias);
    let completion = tokio::spawn(async move {
        let receipts = store.clone();
        let wait = async {
            if auto {
                wait_for_oauth_result(&gateway, &alias, &body.attempt_id).await
            } else {
                gateway
                    .oauth(&alias, &format!("/{}/complete", body.attempt_id))
                    .timeout(Duration::from_secs(285))
                    .json(&json!({"code":body.code}))
                    .send()
                    .await
                    .is_ok_and(|r| r.status().is_success())
            }
        };
        let completed = tokio::select! {
            biased;
            _ = cancel.notified() => return None,
            completed = wait => completed,
        };
        let entry = if completed {
            gateway.entries().await.and_then(|entries| {
                entries.into_iter().find(|e| {
                    e.integration_id == oauth_integration(&alias)
                        && e.label == label
                        && e.value["type"] == "oauth"
                })
            })
        } else {
            None
        };
        let mut wrong_account = false;
        let result = if let Some(entry) = entry {
            let id = alias.clone();
            let account = oauth_account(&gateway, &entry).await;
            wrong_account = previous.as_ref().is_some_and(|(_, previous_account)| {
                account.as_deref() != Some(previous_account.as_str())
            });
            if !wrong_account && account.is_some() && name.is_some() {
                let models = tokio::select! {
                    biased;
                    _ = cancel.notified() => return None,
                    models = async {
                        if copilot {
                            copilot::models(&gateway, &entry).await
                        } else {
                            discovered_models(&gateway, &entry.id).await.map(|m| (m, Default::default()))
                        }
                    } => models,
                };
                if let Some((models, transports)) = models {
                    let access = factory_protocol::models::ModelAccess {
                        id,
                        name: name.expect("validated new access"),
                        models,
                        transports,
                        details: Default::default(),
                    };
                    let pending = gateway.0.pending.lock().await;
                    if !pending
                        .get(&alias)
                        .is_some_and(|p| p.attempt == body.attempt_id)
                    {
                        return None;
                    }
                    let attempt = body.attempt_id.clone();
                    let result = tokio::task::spawn_blocking(move || {
                        store.add_oauth_access(access, &entry.id, &attempt)
                    })
                    .await
                    .ok()
                    .and_then(Result::ok);
                    drop(pending);
                    result
                } else {
                    None
                }
            } else if !wrong_account && account.is_some() {
                let pending = gateway.0.pending.lock().await;
                if !pending
                    .get(&alias)
                    .is_some_and(|p| p.attempt == body.attempt_id)
                {
                    return None;
                }
                let attempt = body.attempt_id.clone();
                let result = tokio::task::spawn_blocking(move || {
                    store.bind_model_access(
                        &id,
                        &entry.id,
                        previous.as_ref().map(|(id, _)| id.as_str()),
                        &attempt,
                    )
                })
                .await
                .ok()
                .and_then(Result::ok)
                .map(|()| None);
                drop(pending);
                result
            } else {
                None
            }
        } else {
            None
        };
        let mut pending = gateway.0.pending.lock().await;
        if pending
            .get(&alias)
            .is_some_and(|p| p.attempt == body.attempt_id)
        {
            if result.is_none() {
                let a = alias.clone();
                let id = body.attempt_id.clone();
                let state = if wrong_account {
                    "wrong_account"
                } else if completed {
                    "not_imported"
                } else {
                    "provider_unresolved"
                };
                let _ = tokio::task::spawn_blocking(move || {
                    receipts.record_oauth_outcome(&a, &id, &json!({"state":state}))
                })
                .await;
            }
            pending.remove(&alias);
        }
        Some((result, wrong_account, completed))
    });
    match completion.await {
        Ok(None) => private_json(json!({"cancelled":true})),
        Ok(Some((Some(Some(default)), _, _))) => private_json(json!({"connected":true,"automatic_default":default})),
        Ok(Some((Some(None), _, _))) => private_json(json!({"connected":true})),
        Ok(Some((None, true, _))) => error(StatusCode::CONFLICT, "Das angemeldete Konto passt nicht zu diesem Zugang. Die bisherige Zuordnung bleibt erhalten."),
        Ok(Some((None, false, true))) => error(StatusCode::BAD_GATEWAY, "Die Anmeldung war erfolgreich, aber die Factory konnte den Zugang oder seine Modelle nicht übernehmen."),
        _ => error(
            StatusCode::BAD_GATEWAY,
            if copilot { "GitHub hat die Anmeldung nicht bestätigt. Prüfe, ob dein Konto Zugriff auf Copilot hat." }
            else { "ChatGPT hat die Anmeldung nicht bestätigt. Bitte versuche es erneut." },
        ),
    }
}

async fn oauth_account(gateway: &Gateway, entry: &Entry) -> Option<String> {
    if entry.integration_id == COPILOT_INTEGRATION {
        copilot::account(gateway, entry).await
    } else {
        entry.value["metadata"]["accountID"]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    }
}

async fn wait_for_oauth_result(gateway: &Gateway, alias: &str, attempt: &str) -> bool {
    // OpenCode starts its callback as soon as it creates an auto attempt.
    // POST /complete would start a second callback on OpenCode 2.4.1.
    let url = format!(
        "{}/api/integration/{}/connect/oauth/{attempt}",
        gateway.0.central.url.trim_end_matches('/'),
        oauth_integration(alias)
    );
    let wait = async {
        loop {
            let response = gateway
                .0
                .client
                .get(&url)
                .basic_auth("opencode", Some(&gateway.0.central.password))
                .timeout(Duration::from_secs(4))
                .send()
                .await;
            if let Ok(response) = response.and_then(reqwest::Response::error_for_status) {
                if let Ok(value) = response.json::<Value>().await {
                    match value["data"]["status"].as_str() {
                        Some("complete") => return true,
                        Some("pending") => {}
                        _ => return false,
                    }
                } else {
                    return false;
                }
            } else {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(750)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(285), wait)
        .await
        .unwrap_or(false)
}
