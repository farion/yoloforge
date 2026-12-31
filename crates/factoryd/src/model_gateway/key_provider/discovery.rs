use super::*;

pub(super) fn supports_tools(item: &Value) -> bool {
    item["supported_parameters"]
        .as_array()
        .is_some_and(|params| params.iter().any(|p| p == "tools"))
}

pub(super) fn model_ids(provider: Provider, payload: &Value) -> Vec<String> {
    if provider == Provider::OpenCodeConsole {
        return opencode_console_models(payload);
    }
    let entries = match provider {
        Provider::Gemini | Provider::Ollama => &payload["models"],
        _ => &payload["data"],
    };
    let mut ids: Vec<_> = entries
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| match provider {
            Provider::Gemini => {
                let id = item["name"].as_str()?.strip_prefix("models/gemini-")?;
                let generates = item["supportedGenerationMethods"]
                    .as_array()?
                    .iter()
                    .any(|method| method == "generateContent");
                let special = [
                    "image", "tts", "audio", "live", "embed", "robotics", "computer",
                ]
                .iter()
                .any(|part| id.split('-').any(|s| s == *part));
                (generates && id.starts_with(|c: char| c.is_ascii_digit()) && !special)
                    .then(|| format!("gemini-{id}"))
            }
            Provider::OpenRouter => {
                let text_output = item["architecture"]["output_modalities"]
                    .as_array()?
                    .iter()
                    .any(|p| p == "text");
                (supports_tools(item) && text_output).then_some(item["id"].as_str()?.to_owned())
            }
            Provider::Anthropic => item["id"]
                .as_str()
                .filter(|id| id.starts_with("claude-"))
                .map(str::to_owned),
            Provider::LiteLlm => item["id"].as_str().map(str::to_owned),
            Provider::Ollama => item["name"].as_str().map(str::to_owned),
            Provider::OpenCodeConsole => unreachable!("handled above"),
        })
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 200
                && (provider == Provider::LiteLlm && !id.chars().any(char::is_control)
                    || id
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"-_.:/".contains(&c)))
                && (provider != Provider::Gemini || !id.contains(['/', ':']))
        })
        .collect();
    ids.sort_unstable_by(|a, b| {
        let priority = |id: &str| match provider {
            Provider::Gemini if id == "gemini-4-hydrogen" => 0,
            Provider::Gemini if id.contains("flash") && !id.contains("preview") => 1,
            Provider::Anthropic if id.contains("sonnet") => 0,
            Provider::OpenRouter if id.ends_with(":free") => 0,
            _ => 2,
        };
        priority(a).cmp(&priority(b)).then_with(|| a.cmp(b))
    });
    ids.dedup();
    ids.truncate(256);
    ids
}

pub(super) fn opencode_console_models(payload: &Value) -> Vec<String> {
    let mut models: Vec<_> = payload["opencode"]["models"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(id, model)| {
            if model["type"] != "chat"
                || model["capabilities"]["tools"]["supported"] != true
                || model["id"] != id.as_str()
                || id.is_empty()
                || id.len() > 200
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            {
                return None;
            }
            let cost = &model["cost"]["text"];
            let input = cost["input"]["price"].as_f64()?;
            let output = cost["output"]["price"].as_f64()?;
            (input > 0.0 && output >= 0.0).then_some((id, input + output))
        })
        .collect();
    // When this is the first access, the first model becomes Factory's default.
    models.sort_unstable_by(|(a, price_a), (b, price_b)| price_a.total_cmp(price_b).then(a.cmp(b)));
    models
        .into_iter()
        .take(256)
        .map(|(id, _)| id.clone())
        .collect()
}

pub(super) async fn discover(
    gateway: &Gateway,
    provider: Provider,
    credential: &KeyCredential,
) -> Result<Vec<String>, Response> {
    let unavailable = || {
        error(
            StatusCode::BAD_GATEWAY,
            "Der Modell-Anbieter ist gerade nicht erreichbar.",
        )
    };
    let client = upstream_client(gateway, credential).await.ok_or_else(|| error(
        StatusCode::BAD_REQUEST, "Die Server-URL ist nicht erreichbar oder nicht zulässig. Öffentliche Server benötigen HTTPS."
    ))?;
    let request = |url: String| {
        authenticate(client.get(url), provider, &credential.key).timeout(Duration::from_secs(12))
    };
    let list = match provider {
        Provider::Gemini => format!("{GOOGLE}?pageSize=1000"),
        Provider::OpenRouter => {
            // The public model list alone does not validate an API key.
            let response = request(format!("{ROUTER}/key"))
                .send()
                .await
                .map_err(|_| unavailable())?;
            check_discovery_status(response.status())?;
            format!("{ROUTER}/models")
        }
        Provider::Anthropic => format!("{ANTHROPIC}/models?limit=100"),
        Provider::OpenCodeConsole => OPENCODE_CONSOLE_MODELS.into(),
        Provider::LiteLlm | Provider::Ollama => {
            let base = credential.endpoint.as_deref().ok_or_else(unavailable)?;
            let path = if provider == Provider::Ollama {
                "/api/tags"
            } else {
                "/v1/models"
            };
            format!("{base}{path}")
        }
    };
    let response = request(list).send().await.map_err(|_| unavailable())?;
    check_discovery_status(response.status())?;
    let payload = read_json(response).await.ok_or_else(unavailable)?;
    let mut models = model_ids(provider, &payload);
    if provider == Provider::Ollama {
        use futures_util::{stream, StreamExt};
        let base = credential.endpoint.as_deref().ok_or_else(unavailable)?;
        let checks = stream::iter(models.into_iter().map(|model| {
            let request = authenticate(
                client.post(format!("{base}/api/show")),
                provider,
                &credential.key,
            )
            .timeout(Duration::from_secs(5))
            .json(&json!({"model": model}));
            async move {
                let info = read_json(request.send().await.ok()?.error_for_status().ok()?).await?;
                info["capabilities"]
                    .as_array()?
                    .iter()
                    .any(|capability| capability == "tools")
                    .then_some(model)
            }
        }))
        .buffer_unordered(8)
        .filter_map(std::future::ready)
        .collect::<Vec<_>>();
        let mut supported = tokio::time::timeout(Duration::from_secs(18), checks)
            .await
            .map_err(|_| unavailable())?;
        supported.sort_unstable();
        models = supported;
    }
    if models.is_empty() {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Für diesen Zugang wurden keine passenden Modelle gefunden.",
        ));
    }
    Ok(models)
}

pub(in super::super) async fn read_json(mut response: reqwest::Response) -> Option<Value> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 8 * 1024 * 1024 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).ok()
}

pub(super) fn check_discovery_status(status: StatusCode) -> Result<(), Response> {
    match status {
        status if status.is_success() => Ok(()),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::BAD_REQUEST => Err(error(
            StatusCode::BAD_REQUEST,
            "Der Anbieter hat den API-Schlüssel abgelehnt. Prüfe den Schlüssel und seine Berechtigungen.",
        )),
        _ => Err(error(StatusCode::BAD_GATEWAY, "Die Modelle des Anbieters konnten nicht geladen werden.")),
    }
}
