use super::*;

/// Keep provider admission failures distinct from Factory attachment validation.
pub(super) async fn rejected(response: reqwest::Response, provider: &str) -> Response {
    let status = response.status();
    let detail = tokio::time::timeout(Duration::from_secs(5), key_provider::read_json(response))
        .await
        .ok()
        .flatten();
    let message = rejection_message(provider, status, detail.as_ref());
    error(StatusCode::BAD_GATEWAY, &message)
}

fn rejection_message(provider: &str, status: StatusCode, detail: Option<&Value>) -> String {
    let message = detail
        .and_then(|value| {
            value
                .pointer("/error/message")
                .or_else(|| value.get("message"))
        })
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .take(2000)
        .collect::<String>();
    let reason = if status == StatusCode::PAYLOAD_TOO_LARGE {
        "provider size limit exceeded; this is not the YoloForge 32 MiB image limit"
    } else {
        "request rejected by provider"
    };
    format!("{provider}: {reason} (HTTP {}): {message}", status.as_u16())
}

#[cfg(test)]
#[path = "../../tests/unit/model_gateway/provider_errors.rs"]
mod tests;
