use super::*;
use serde_json::json;

#[test]
fn quotas_preserve_zero_and_model_scopes_and_ignore_invalid_buckets() {
    let sample = parse(
        &json!({
            "five_hour":{"utilization":100,"resets_at":"2030-01-01T00:00:00Z"},
            "seven_day":{"utilization":30,"resets_at":"2030-01-02T00:00:00+00:00"},
            "seven_day_opus":{"utilization":99,"resets_at":"2030-01-03T00:00:00Z"},
            "seven_day_sonnet":{"utilization":-1,"resets_at":"invalid"}
        }),
        100,
    );
    assert_eq!(sample.windows.len(), 3);
    assert_eq!(sample.remaining_percent(100), Some(0.0));
    assert_eq!(sample.windows[1].remaining_percent, 70.0);
    assert_eq!(sample.windows[2].scope.as_deref(), Some("Opus"));
    assert_eq!(sample.windows[0].resets_unix_ms, Some(1_893_456_000_000));
    assert_eq!(parse(&json!({}), 100).issue, Some(UsageIssue::NotReported));
    assert!(parse(&json!({"five_hour":{"utilization":3}}), 100)
        .windows
        .is_empty());
}

#[test]
fn named_limits_are_supported_without_duplicating_flat_windows() {
    let sample = parse(
        &json!({"five_hour":{"utilization":10,"resets_at":"2030-01-01T00:00:00Z"},
        "limits":[
            {"kind":"session","percent":99,"resets_at":"2030-01-01T00:00:00Z"},
            {"kind":"weekly_all","percent":60,"resets_at":"2030-01-02T00:00:00Z"},
            {"kind":"weekly_scoped","percent":100,"resets_at":"2030-01-02T00:00:00Z",
                "scope":{"model":{"display_name":"Opus"}}}
        ]}),
        100,
    );
    assert_eq!(sample.windows.len(), 3);
    assert_eq!(sample.remaining_percent(100), Some(40.0));
}

#[tokio::test]
async fn request_uses_oauth_and_exports_neither_tokens_nor_provider_errors() {
    use axum::{
        http::{HeaderMap, StatusCode},
        routing::get,
        Json, Router,
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new()
        .route(
            "/usage",
            get(|headers: HeaderMap| async move {
                assert_eq!(headers["authorization"], "Bearer private-token");
                assert_eq!(headers["anthropic-beta"], "oauth-2025-04-20");
                Json(json!({"five_hour":{"utilization":25,"resets_at":"2030-01-01T00:00:00Z"}}))
            }),
        )
        .route(
            "/denied",
            get(|| async { (StatusCode::UNAUTHORIZED, "private diagnostic") }),
        );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let sample = fetch(&client, &format!("{endpoint}/usage"), "private-token").await;
    assert_eq!(sample.remaining_percent(100), Some(75.0));
    assert!(!serde_json::to_string(&sample).unwrap().contains("private"));
    let denied = fetch(&client, &format!("{endpoint}/denied"), "private-token").await;
    assert_eq!(denied.issue, Some(UsageIssue::AuthenticationRequired));
    assert!(!serde_json::to_string(&denied).unwrap().contains("private"));
    server.abort();
}

#[test]
fn login_parser_rejects_missing_and_expired_tokens() {
    assert_eq!(
        token(br#"{"claudeAiOauth":{"accessToken":"secret","expiresAt":1}}"#),
        None
    );
    assert_eq!(token(br#"{}"#), None);
    assert_eq!(
        token(br#"{"claudeAiOauth":{"accessToken":"secret","refreshToken":"never-export"}}"#),
        Some("secret".into())
    );
}

#[test]
fn keychain_lookup_never_falls_back_to_another_profile() {
    let default = Path::new("/users/me/.claude");
    let custom = keychain_services(Path::new("/users/me/work"), Some(default));
    assert_eq!(custom.len(), 1);
    assert!(custom[0].starts_with("Claude Code-credentials-"));
    let standard = keychain_services(default, Some(default));
    assert_eq!(standard.len(), 2);
    assert_eq!(standard[1], "Claude Code-credentials");
    assert_ne!(custom[0], standard[0]);
}

#[tokio::test]
async fn quota_requires_explicit_runner_consent() {
    let root = tempfile::tempdir().unwrap();
    let settings = root.path().join("settings.json");
    tokio::fs::write(&settings, b"{}").await.unwrap();
    let sample = sample(&settings, &reqwest::Client::new()).await;
    assert_eq!(sample.issue, Some(UsageIssue::AuthenticationRequired));
    assert!(sample.windows.is_empty());
}
