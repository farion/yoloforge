use super::*;

// Generated solely for offline JWT interoperability tests. Not an account credential.
const TEST_KEY: &str = r#"-----BEGIN PRIVATE KEY-----
MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC/ZWEWzmnoN4lY
D5F61ZSZmKUC8qbB8RvWCJuUWXsiZPRfcFSLQohqm3PChb/GrXxihU5SOtr/+PHv
LZhb4u/5hJCqPUll873MSfyXeFQY4oJbjrCNGT4uRj1OrJBcWoL7jjKkBZpf5/rz
+r1zuFiMh55aBSWyGxHUZ4+SqkSCS3P5/FA/me2sj8K6UT80EmiS5idh24jtJ9/E
fNB0dv5v1p+Hv4OMCSg6FwBSmWOL22i4J5rUUBQ9yOEKv9Wjs4gAmn0Qrp9mkk+T
ITnynQbSrW8lkL/N64WLYIxln3xoN8m/PbsyFoV46lK6sGTlVPw45IuaQ+Qpxmtf
M81dzArhAgMBAAECggEABDsI0XzcSy9gFC/a6L7MFzWQLy+fJ0INuhZMXxP3xG+8
FZh5a+8bbhTT0xjK/4ih61kUPT3TDa2qZl2pBJ3wbUDkhDjQ1KW1vCxl/pCgtkCa
fkzaAvJsBRCVJhYrJjlzc/1FigncKtLJQaeZFLPeVDPiuI1s0wIla58i5axpEYKw
1I3cuYHFIwvM+GavOv3g9/xT8Nmrf/8B98yG3CRsC7t6SfuCkUrzNKGV2Vafrtpm
/jR4I3Ya6gPjFZXcGWfl7v4OFnAg1RyngiTMTidWaceg0IToqYrbR6RVHHoIkJtL
09CXFlwXxJc04L8s3ymNx+CR8kEt75w1+gtpHBtV+QKBgQD9RcWntdkIneXpQE8i
hm9oYXoeVEWJvDFHHooD9CTLg+2QWxNrlzh8UnGspP2Pc0wJcmAqif6lH9jL6VvF
6bFwk8z7gxKQlYpZut4SD6Wt1/pU4lxBbxqvNOVQmbMlZ7cqUeiLBpGPMXXsGIOY
sKwIAlRrUfaCvv2KdeOCgwrzWQKBgQDBdQZBF5JZFXpraTya3m+mEW12TOXsKiLZ
Rff75f7MX/0c9zS7oht9hhbqrRr/EJ1cNIiTiTWOdp6p44bi/eQT3aPaOSp3yh6J
fDnMdwgfxIzIMc2LbyMLC2wOqAuzPyyJwmS8EwMM/9JVMNJ+yYPUs/jAxkfpqSQB
lNbyg42KyQKBgQCoaQ6nGBo6ypOoZ+S29mF6LOcA59RdY8/4lGv9eQhGc3EyPf1J
24Hp2QBRZlxcWLREy9L6NkwnDGgiHwexMFWWoBD7ZQqhLW6Tf9hOdi0azbRdYS8r
K2+49RlOYQVoZ/C5qUFRwIplhuP8m8hVbZTWtoXf3t5lzg3VVdJ0ZCKR8QKBgDxs
BYENEKt8NtkXbFNeh/aRWOPrDqDdZDcCUHq/kf5ZOJ/0Yeb8saNZ3wx69oSVtuBW
lBWodC7Dw7iCFN4OuE6wGf4NfsMdQL5mK1M+Fi594A6i53TWSFapwZ0uRUE9yPZZ
3caUFY7Y0+PBtOzemas0bswe4dUL++/2gdAK4IlpAoGAAerJ6fJp8R+2PO2u6UEm
XW2XGWYfraYZNfFxKygCuNGOZjdgqcNgNXZz8u5LSJvbl3vVjwz1ABxMvfGyDw+a
o7N4PJUwsGmINcGk3JDb2Or6wzJEGDuHehnu2veytSEB6gHZCO8zN3EMLkuMceQ+
CS2Zi3eek5PuXfLugk7Cgno=
-----END PRIVATE KEY-----"#;

fn account_json() -> Value {
    json!({"type":"service_account","client_email":"quota@test-project.iam.gserviceaccount.com",
        "private_key_id":"testkey","private_key":TEST_KEY,"token_uri":"http://169.254.169.254/not-trusted"})
}

fn point(end: u64, value: i64, seconds: u64) -> Value {
    json!({"interval":{"startTime":timestamp(end-seconds),"endTime":timestamp(end)},
        "value":{"int64Value":value.to_string()}})
}

fn metric(quota: &str, suffix: &str, model: &str, limit: &str, points: Vec<Value>) -> Value {
    json!({"resource":{"type":format!("{SERVICE}/Location"),"labels":{"project_id":"test-project","location":"global"}},
        "metricKind":if suffix=="limit" {"GAUGE"} else {"DELTA"},
        "metric":{"type":format!("{PREFIX}{quota}/{suffix}"),"labels":{"model":model,"limit_name":limit}},
        "points":points})
}

#[test]
fn stateless_google_import_and_jwt_use_fixed_audience_and_read_only_scope() {
    let account = parse_account(&account_json().to_string()).unwrap();
    let jwt = assertion(&account, 1000).unwrap();
    let parts = jwt.split('.').collect::<Vec<_>>();
    let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
    assert_eq!(claims["aud"], TOKEN_URL);
    assert_eq!(
        claims["scope"],
        "https://www.googleapis.com/auth/monitoring.read"
    );
    assert_eq!(claims["iat"], 1000);
    assert_eq!(claims["exp"], 4600);
    let key = rsa_key(TEST_KEY).unwrap();
    ring::signature::UnparsedPublicKey::new(
        &ring::signature::RSA_PKCS1_2048_8192_SHA256,
        key.public().as_ref(),
    )
    .verify(
        format!("{}.{}", parts[0], parts[1]).as_bytes(),
        &URL_SAFE_NO_PAD.decode(parts[2]).unwrap(),
    )
    .unwrap();
    for (field, value) in [
        ("type", "authorized_user"),
        ("private_key", "invalid"),
        ("client_email", "bad@example.org"),
    ] {
        let mut input = account_json();
        input[field] = json!(value);
        assert!(parse_account(&input.to_string()).is_none());
    }
    assert!(parse_account(&" ".repeat(32769)).is_none());
    for project in ["my-gemini-project", "abc123"] {
        assert!(valid_project(project));
    }
    for project in [
        "ABC123",
        "short",
        "bad/project",
        "good-project?x=1",
        "-project",
        "project-",
    ] {
        assert!(!valid_project(project));
    }
}

#[test]
fn stateless_google_pairs_only_identical_model_limit_and_location_and_preserves_zero() {
    let quota = QUOTAS[0];
    let now = 1_800_000_000;
    let name = "GenerateContentRequestsPerMinutePerProjectPerModel-FreeTier";
    let l = metric(
        quota,
        "limit",
        "gemini-flash",
        name,
        vec![point(now - 120, 10, 0)],
    );
    let mut u = metric(
        quota,
        "usage",
        "gemini-pro",
        name,
        vec![point(now - 120, 10, 60)],
    );
    assert_eq!(
        parse_series(&[l.clone()], &[u.clone()], now * 1000).issue,
        Some(UsageIssue::CloudMetricsUnavailable)
    );
    u["metric"]["labels"]["model"] = json!("gemini-flash");
    let sample = parse_series(&[l.clone()], &[u.clone()], now * 1000);
    assert_eq!(sample.remaining_percent(now * 1000), Some(0.0));
    assert!(sample.windows[0]
        .scope
        .as_ref()
        .unwrap()
        .contains("gemini-flash"));
    assert_eq!(sample.resets_unix_ms(now * 1000), None);
    for field in ["location", "project_id"] {
        let mut wrong = u.clone();
        wrong["resource"]["labels"][field] = json!("other");
        assert!(parse_series(&[l.clone()], &[wrong], now * 1000)
            .windows
            .is_empty());
    }
    let stale = parse_series(&[l.clone()], &[u], (now + 400) * 1000);
    assert!(stale.windows.is_empty());
    assert!(
        parse_series(&[l], &[], now * 1000).windows.is_empty(),
        "Missing is not zero usage"
    );
}

#[test]
fn stateless_google_daily_usage_sums_provider_deltas_since_pacific_midnight() {
    let now = 1_800_036_000;
    let start = day_start(now).unwrap();
    let name = "GenerateContentRequestsPerDayPerProjectPerModel-FreeTier";
    let l = metric(
        QUOTAS[0],
        "limit",
        "gemini-flash",
        name,
        vec![point(now - 120, 100, 0)],
    );
    let u = metric(
        QUOTAS[0],
        "usage",
        "gemini-flash",
        name,
        vec![
            point(start, 999, 60),
            point(start + 60, 10, 60),
            point(now - 120, 30, 60),
        ],
    );
    let sample = parse_series(&[l], &[u], now * 1000);
    assert_eq!(sample.remaining_percent(now * 1000), Some(60.0));
    assert_eq!(sample.windows[0].duration_seconds, 86400);
    // Pacific midnight is UTC-8 in winter and UTC-7 in summer.
    for (date, expected) in [
        ("2026-01-15T12:00:00Z", "2026-01-15T08:00:00Z"),
        ("2026-07-15T12:00:00Z", "2026-07-15T07:00:00Z"),
    ] {
        let seconds = |value: &str| {
            chrono::DateTime::parse_from_rfc3339(value)
                .unwrap()
                .timestamp() as u64
        };
        assert_eq!(day_start(seconds(date)), Some(seconds(expected)));
    }
}

#[test]
fn stateless_google_quiet_daily_usage_does_not_disappear_after_six_minutes() {
    let now = 1_800_036_000;
    let name = "GenerateContentRequestsPerDayPerProjectPerModel-FreeTier";
    let l = metric(
        QUOTAS[0],
        "limit",
        "gemini-flash",
        name,
        vec![point(now - 120, 100, 0)],
    );
    let used = metric(
        QUOTAS[0],
        "usage",
        "gemini-flash",
        name,
        vec![point(now - 3600, 35, 60)],
    );
    let sample = parse_series(&[l.clone()], &[used], now * 1000);
    assert_eq!(sample.remaining_percent(now * 1000), Some(65.0));
    let previous_day = metric(
        QUOTAS[0],
        "usage",
        "gemini-flash",
        name,
        vec![point(day_start(now).unwrap() - 60, 35, 60)],
    );
    assert!(parse_series(&[l], &[previous_day], now * 1000)
        .windows
        .is_empty());
}

#[test]
fn stateless_google_monitoring_preserves_actionable_error_categories_without_upstream_messages() {
    for (status, body, expected) in [
        (
            StatusCode::FORBIDDEN,
            json!({"error":{"details":[{"reason":"SERVICE_DISABLED","metadata":{"secret":"not public"}}]}}),
            UsageIssue::CloudApiDisabled,
        ),
        (
            StatusCode::FORBIDDEN,
            Value::Null,
            UsageIssue::CloudPermissionDenied,
        ),
        (
            StatusCode::NOT_FOUND,
            json!({"error":{"message":"secret not public"}}),
            UsageIssue::CloudResourceNotFound,
        ),
        (
            StatusCode::BAD_REQUEST,
            Value::Null,
            UsageIssue::CloudInvalidRequest,
        ),
        (
            StatusCode::UNAUTHORIZED,
            Value::Null,
            UsageIssue::AuthenticationRequired,
        ),
        (
            StatusCode::TOO_MANY_REQUESTS,
            Value::Null,
            UsageIssue::RequestFailed,
        ),
        (
            StatusCode::FORBIDDEN,
            json!({"error":{"message":"This API method requires billing to be enabled. Please enable billing on project #not-public then retry."}}),
            UsageIssue::CloudBillingRequired,
        ),
        (
            StatusCode::FORBIDDEN,
            json!({"error":{"details":[{"reason":"BILLING_DISABLED"}]}}),
            UsageIssue::CloudBillingRequired,
        ),
    ] {
        let error = monitoring_error(status, &body);
        assert_eq!(error, expected);
        assert!(!serde_json::to_string(&error).unwrap().contains("secret"));
    }
}

#[tokio::test]
async fn stateless_google_only_queries_discovered_metric_pairs_not_absent_tiers() {
    use axum::extract::Query;
    let now = 1_800_036_000;
    let name = "GenerateContentRequestsPerMinutePerProjectPerModel-FreeTier";
    let limit = metric(
        QUOTAS[0],
        "limit",
        "gemini-flash",
        name,
        vec![point(now - 120, 10, 0)],
    );
    let usage = metric(
        QUOTAS[0],
        "usage",
        "gemini-flash",
        name,
        vec![point(now - 120, 8, 60)],
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let router=Router::new()
        .route("/v3/projects/test-project/metricDescriptors",
            get(|headers:HeaderMap,Query(query):Query<BTreeMap<String,String>>|async move {
                assert_eq!(headers[header::AUTHORIZATION],"Bearer test-token");
                assert_eq!(query["filter"],format!("metric.type = starts_with(\"{PREFIX}generate\")"));
                if query["pageToken"].is_empty() {
                    Json(json!({"metricDescriptors":[{"type":format!("{PREFIX}{}/limit",QUOTAS[0])}],
                        "nextPageToken":"next"}))
                } else {
                    Json(json!({"metricDescriptors":[
                        {"type":format!("{PREFIX}{}/usage",QUOTAS[0])},
                        // A metric without its matching usage series is not queried.
                        {"type":format!("{PREFIX}{}/limit",QUOTAS[1])}]}))
                }
            }))
        .route("/v3/projects/test-project/timeSeries",
            get(move |Query(query):Query<BTreeMap<String,String>>| {
                let (limit,usage)=(limit.clone(),usage.clone());
                async move {
                    let filter=&query["filter"];
                    assert!(filter.contains(&format!("{PREFIX}{}/",QUOTAS[0])),
                        "Unsupported tier queries must never block the available free-tier quota");
                    Json(json!({"timeSeries":[if filter.contains("/limit\"") {limit} else {usage}]}))
                }
            }));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let quotas = discover_quotas_at(&client, &base, "test-project", "test-token")
        .await
        .unwrap();
    assert_eq!(quotas, vec![QUOTAS[0].to_owned()]);
    let sample = load_quotas_at(&client, &base, "test-project", "test-token", &quotas, now)
        .await
        .unwrap();
    assert_eq!(sample.remaining_percent(now * 1000), Some(20.0));
    server.abort();
}

#[tokio::test]
async fn stateless_google_cache_is_optional_and_exports_neither_tokens_nor_keys() {
    let gateway =
        Gateway::managed("http://127.0.0.1:1".into(), "p".repeat(32), "k".repeat(32)).unwrap();
    let alias = KeyModelProvider::Gemini.new_access_id();
    let mut rows = vec![ProviderUsage {
        access_id: alias.clone(),
        name: "Gemini".into(),
        ..Default::default()
    }];
    gateway.overlay_google_usage(&mut rows).await;
    assert_eq!(
        rows[0].issue, None,
        "Initial local configuration inventory is loading"
    );
    gateway.0.google_usage.lock().await.loaded = true;
    gateway.overlay_google_usage(&mut rows).await;
    assert_eq!(rows[0].issue, Some(UsageIssue::CloudConfigurationRequired));
    gateway
        .0
        .google_usage
        .lock()
        .await
        .rows
        .insert(alias.clone(), ProviderUsage::default());
    gateway.overlay_google_usage(&mut rows).await;
    assert_eq!(
        rows[0].issue, None,
        "Configured integration is waiting for its background sample"
    );
    gateway
        .0
        .google_usage
        .lock()
        .await
        .rows
        .insert(alias, failed(UsageIssue::AuthenticationRequired));
    gateway.overlay_google_usage(&mut rows).await;
    assert_eq!(rows[0].name, "Gemini");
    assert_eq!(rows[0].issue, Some(UsageIssue::AuthenticationRequired));
    let public = serde_json::to_string(&rows).unwrap();
    assert!(
        !public.contains("private_key")
            && !public.contains("access_token")
            && !public.contains(TEST_KEY)
    );
    let settings = json!(CloudSettings {
        project_id: "test-project".into(),
        client_email: "quota@project".into()
    });
    assert_eq!(
        settings.as_object().unwrap().len(),
        2,
        "Settings reads cannot export a stored private key"
    );
}

#[tokio::test]
async fn stateless_google_monitoring_queries_one_metric_and_paginates_without_exporting_secrets() {
    use axum::extract::Query;
    let quota = format!("{PREFIX}{}/usage", QUOTAS[0]);
    let expected = quota.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new()
        .route(
            "/v3/projects/test-project/timeSeries",
            get(
                move |headers: HeaderMap, Query(query): Query<BTreeMap<String, String>>| {
                    let expected = expected.clone();
                    async move {
                        assert_eq!(
                            headers[header::AUTHORIZATION],
                            "Bearer test-monitoring-token"
                        );
                        assert!(query["filter"].contains(&format!("metric.type = \"{expected}\"")));
                        assert!(!query["filter"].contains(" OR "));
                        assert!(
                            query["filter"].contains("generativelanguage.googleapis.com/Location")
                        );
                        assert!(query["filter"]
                            .contains("resource.labels.project_id = \"test-project\""));
                        assert_eq!(query["view"], "FULL");
                        assert!(
                            chrono::DateTime::parse_from_rfc3339(&query["interval.startTime"])
                                .is_ok()
                        );
                        if query["pageToken"].is_empty() {
                            Json(json!({"timeSeries":[{"page":1}],"nextPageToken":"next"}))
                        } else {
                            assert_eq!(query["pageToken"], "next");
                            Json(json!({"timeSeries":[{"page":2}]}))
                        }
                    }
                },
            ),
        )
        .route(
            "/denied",
            get(|| async { (StatusCode::FORBIDDEN, "secret provider error") }),
        );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let result = series_at(
        &client,
        &base,
        "test-project",
        "test-monitoring-token",
        &quota,
        1000,
        2000,
    )
    .await
    .unwrap();
    assert_eq!(result, vec![json!({"page":1}), json!({"page":2})]);
    let issue = json_response(client.get(format!("{base}/denied")).send().await)
        .await
        .unwrap_err();
    assert_eq!(issue, UsageIssue::AuthenticationRequired);
    assert!(!serde_json::to_string(&issue).unwrap().contains("secret"));
    server.abort();
}
