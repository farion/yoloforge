use super::*;

pub(super) fn wait_for_settings_write(
    rx: mpsc::Receiver<anyhow::Result<()>>,
    timeout: Duration,
) -> anyhow::Result<()> {
    match rx.recv_timeout(timeout) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(anyhow::anyhow!(crate::tr!(
            "Schreibdienst für desktop.json wurde beendet"
        ))),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(anyhow::anyhow!(crate::tr!(
            "Schreibdienst für desktop.json antwortete nicht innerhalb von {} Sekunden",
            timeout.as_secs()
        ))),
    }
}

pub(super) async fn sync_local_copy(
    client: &FactoryClient,
    copy: &crate::persistence::LocalCopy,
    report: &mut project_sync::TargetReport,
    sender: &Sender,
    desktop: Option<RequestId>,
    quiet: &mut crate::personal_checkout::QuietPeriod,
    force: bool,
) -> anyhow::Result<bool> {
    let response = client
        .management_request(
            "GET",
            &format!("/v1/projects/{}/local-sync", copy.project),
            &Value::Null,
        )
        .await?;
    sync_checkout_with_quiet(
        client,
        copy,
        report,
        sender,
        serde_json::from_value::<project_sync::CheckoutView>(response)?,
        desktop,
        quiet,
        force,
    )
    .await
}

pub(super) async fn sync_checkout_with_quiet(
    client: &FactoryClient,
    copy: &crate::persistence::LocalCopy,
    report: &mut project_sync::TargetReport,
    sender: &Sender,
    state: impl Into<project_sync::CheckoutView>,
    desktop: Option<RequestId>,
    quiet: &mut crate::personal_checkout::QuietPeriod,
    force: bool,
) -> anyhow::Result<bool> {
    let state = state.into();
    client
        .synchronize_checkout_guarded(
            copy.project,
            &copy.path,
            copy.import_existing,
            state.state,
            desktop.map_or(
                project_sync::QuietOwner::UnidentifiedDesktop,
                project_sync::QuietOwner::Desktop,
            ),
            report,
            quiet,
            &state.local_sources,
            |_| Ok(Some(force || state.deliver_chat)),
            |report| sender.send(Event::LocalTarget(copy.project, report.clone())),
        )
        .await
}

pub(crate) fn oauth_completion_path(method: &str, path: &str) -> bool {
    method == "POST"
        && path.starts_with("/v1/model-settings/accesses/")
        && path.ends_with("/oauth/complete")
}

pub(crate) fn journal_reconcilable(method: &str, path: &str, body: &Value) -> bool {
    matches!(method, "LOCAL_SSH_SAVE" | "RUNNER_HELPER")
        || matches!(method, "POST" | "PATCH" | "PUT" | "DELETE")
            && (body["request_id"].is_string()
                || body["task"]["request_id"].is_string()
                || (method == "POST"
                    && path == "/v1/tasks/submit-with-model"
                    && body["submission"]["task"]["request_id"].is_string())
                || oauth_completion_path(method, path)
                || (method == "POST"
                    && path.starts_with("/v1/devices/")
                    && path.ends_with("/revoke"))
                || (method == "DELETE"
                    && path.starts_with("/v1/projects/")
                    && path.contains("/releases/")))
}

pub(super) async fn oauth_completion_status(
    client: &FactoryClient,
    path: &str,
    body: &Value,
) -> Result<Value, Failure> {
    let malformed = || Failure {
        message: "Invalid OAuth completion receipt".into(),
        uncertain: true,
    };
    let attempt = body["attempt_id"]
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
        .ok_or_else(malformed)?;
    let value = client
        .management_request_detailed("GET", &format!("{path}/{attempt}"), &Value::Null)
        .await
        .map_err(Failure::from)?;
    let access = path
        .strip_prefix("/v1/model-settings/accesses/")
        .and_then(|rest| rest.split('/').next())
        .ok_or_else(malformed)?;
    if value["attempt_id"] != attempt || value["access_id"] != access {
        return Err(malformed());
    }
    let outcome = &value["outcome"];
    if outcome["connected"] == true
        || outcome["cancelled"] == true
        || matches!(
            outcome["state"].as_str(),
            Some(
                "interrupted"
                    | "expired"
                    | "wrong_account"
                    | "not_imported"
                    | "provider_unresolved"
            )
        )
    {
        Ok(outcome.clone())
    } else if matches!(
        outcome["state"].as_str(),
        Some("completing" | "not_started")
    ) {
        Err(Failure {
            message: format!("OAuth completion status: {}", outcome["state"]),
            uncertain: true,
        })
    } else {
        Err(malformed())
    }
}

pub(super) fn decode_integration<T: serde::de::DeserializeOwned>(
    value: Value,
) -> Result<T, Failure> {
    serde_json::from_value(value).map_err(|error| Failure {
        message: error.to_string(),
        uncertain: true,
    })
}

pub(super) async fn read_provider_usage(
    client: &FactoryClient,
) -> Result<Vec<factory_protocol::provider_usage::ProviderUsage>, Failure> {
    let response = client
        .management_request_detailed("GET", "/v1/models/usage", &Value::Null)
        .await
        .map_err(Failure::from)?;
    serde_json::from_value(response).map_err(|_| {
        local_failure(crate::tr!(
            "Die Factory hat ungültige Kontingentdaten geliefert."
        ))
    })
}

pub(super) async fn perform_request(
    client: &FactoryClient,
    method: &str,
    path: &str,
    body: &Value,
) -> Result<Value, Failure> {
    if matches!(
        method,
        "LOCAL_SSH_READ" | "LOCAL_SSH_SAVE" | "RUNNER_HELPER"
    ) {
        crate::operations::execute(method, path, body).await
    } else {
        let result = client.management_request_detailed(method, path, body).await;
        let result = result.map_err(|error| {
            if path.starts_with("/v1/model-settings/accesses/") && path.contains("/oauth") {
                let message = error.message.unwrap_or_else(|| {
                    crate::tr!(
                        "Die Anfrage zur ChatGPT-Anmeldung konnte nicht abgeschlossen werden."
                    )
                    .into()
                });
                let mut failure = Failure::from(error.error);
                failure.message = message;
                return failure;
            }
            Failure::from(error)
        });
        if oauth_completion_path(method, path)
            && !result
                .as_ref()
                .is_ok_and(|v| v["connected"] == true || v["cancelled"] == true)
        {
            // A non-success response can have raced a completion that the
            // Factory already started. All further requests are reads.
            oauth_completion_status(client, path, body).await
        } else {
            result
        }
    }
}
