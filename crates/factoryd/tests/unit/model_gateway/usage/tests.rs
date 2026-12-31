use super::*;

#[test]
fn stateless_provider_status_keeps_last_observation_on_transport_failure() {
    let mut observation = StatusObservation {
        state: "checking",
        checked: None,
        loading: true,
    };
    observation.finish("ready", 100);
    for now in [200, 300] {
        observation.loading = true;
        observation.finish("unavailable", now);
        assert_eq!(observation.state, "ready");
        assert_eq!(observation.checked, Some(100));
        assert!(!observation.loading);
    }
    observation.finish("not_connected", 400);
    assert_eq!(observation.state, "not_connected");
    assert_eq!(observation.checked, Some(400));
    observation.finish("ready", 500);
    assert_eq!(observation.state, "ready");
    assert_eq!(observation.checked, Some(500));
    let mut cold = StatusObservation {
        state: "checking",
        checked: None,
        loading: true,
    };
    cold.finish("unavailable", 600);
    assert_eq!(
        cold.state, "unavailable",
        "Never invent a successful first observation"
    );
}

#[tokio::test]
async fn stateless_usage_and_status_use_only_observations_for_the_current_binding() {
    let gateway =
        Gateway::managed("http://127.0.0.1:1".into(), "p".repeat(32), "k".repeat(32)).unwrap();
    let alias = "factory-test".to_owned();
    assert_eq!(
        gateway.observed_access_status(alias.clone()).await["state"],
        "checking"
    );
    assert!(gateway.provider_usage(None).await.unwrap().is_empty());
    let catalog:factory_protocol::models::FactoryModelSettings=serde_json::from_value(json!({
        "revision":1,"accesses":[{"id":"factory-test","name":"Work","models":[]}],"default_model":null,"roles":{}
    })).unwrap();
    {
        let mut view = gateway.0.usage_view.lock().await;
        assert!(view.begin(&(
            catalog.revision,
            BTreeMap::from([(alias.clone(), "current".into())])
        )));
        view.catalog = Some(catalog);
    }
    assert_eq!(
        gateway.observed_access_status("unknown".into()).await["state"],
        "not_connected"
    );
    for (id, expected) in [("old", "checking"), ("current", "ready")] {
        gateway.0.status_observations.lock().await.insert(
            (alias.clone(), Some(id.into())),
            StatusObservation {
                state: "ready",
                checked: Some(42),
                loading: false,
            },
        );
        assert_eq!(
            gateway.observed_access_status(alias.clone()).await["state"],
            expected
        );
    }
    let rows = gateway.provider_usage(None).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Work");
    assert!(gateway.0.usage_view.lock().await.loading);
    assert!(gateway.0.usage_cache.lock().await.is_empty());
}
#[test]
fn stateless_quota_read_uses_completed_sample_without_waiting_for_inventory_refresh() {
    let catalog: factory_protocol::models::FactoryModelSettings = serde_json::from_value(json!({
        "revision":1,"accesses":[{"id":"factory-test","name":"Work","models":[]}],
        "default_model":null,"roles":{}
    }))
    .unwrap();
    let bindings = BTreeMap::from([("factory-test".into(), "account".into())]);
    let mut view = UsageView::default();
    assert!(view.begin(&(catalog.revision, bindings.clone())));
    assert!(view.finish(
        &(catalog.revision, bindings.clone()),
        Some(vec![ProviderUsage {
            access_id: "factory-test".into(),
            issue: Some(UsageIssue::RequestFailed),
            ..Default::default()
        }])
    ));
    let cache = BTreeMap::from([(
        "account".into(),
        Cached {
            sampled: Some(Instant::now()),
            loading: false,
            value: parse(
                &json!({"rate_limit":{"primary_window":{
            "used_percent":23,"limit_window_seconds":18000,"reset_at":4_000_000_000u64}}}),
                100,
            ),
        },
    )]);
    let rows = usage_rows(catalog.clone(), bindings.clone(), &view, &cache, None);
    assert_eq!(rows[0].remaining_percent(100), Some(77.0));
    assert_eq!(rows[0].name, "Work");
    assert_eq!(rows[0].access_id, "factory-test");
    assert_eq!(rows[0].provider_id, "openai");
    assert!(
        !view.begin(&(catalog.revision, bindings)),
        "Inventory is still cached"
    );
    let rebound = BTreeMap::from([("factory-test".into(), "another-account".into())]);
    let rows = usage_rows(catalog, rebound, &view, &cache, None);
    assert_eq!(
        rows[0].checked_unix_ms, None,
        "A rebound access must not inherit the previous account's quota"
    );
    assert!(rows[0].windows.is_empty());
}

#[test]
fn stateless_quota_inventory_is_single_flight_and_reconnect_fences_old_results() {
    let old = (
        factory_core::Revision(1),
        BTreeMap::from([("alias".into(), "binding-old".into())]),
    );
    let new = (
        factory_core::Revision(1),
        BTreeMap::from([("alias".into(), "binding-new".into())]),
    );
    let mut view = UsageView::default();
    assert!(view.begin(&old));
    assert!(
        !view.begin(&old),
        "Concurrent clients cannot repeat inventory work"
    );
    assert!(view.begin(&new));
    assert!(!view.finish(&old, Some(vec![ProviderUsage::default()])));
    assert!(view.loading);
    assert!(
        view.rows.is_empty(),
        "Never display another connection's quota"
    );
    assert!(view.finish(&new, None));
    assert!(!view.loading);
    assert!(view.failed);
    assert!(!view.begin(&new), "Failures use automatic retry backoff");
    view.sampled = Some(Instant::now() - Duration::from_secs(3));
    assert!(
        !view.begin(&new),
        "An unavailable inventory must not trigger rapid checks"
    );
    view.sampled = Some(Instant::now() - Duration::from_secs(301));
    assert!(view.begin(&new));
    assert!(view.finish(
        &new,
        Some(vec![ProviderUsage {
            checked_unix_ms: Some(1),
            ..Default::default()
        }])
    ));
    view.sampled = Some(Instant::now() - Duration::from_secs(3));
    assert!(
        !view.begin(&new),
        "The inventory shares the warm quota cache lifetime"
    );
}
#[test]
fn stateless_provider_catalog_is_hourly_and_all_usage_checks_are_five_minutes_apart() {
    assert_eq!(CATALOG_INTERVAL, Duration::from_secs(3600));
    assert_eq!(USAGE_INTERVAL, Duration::from_secs(300));
    let mut value = ProviderUsage::default();
    assert_eq!(refresh_interval(&value), Duration::from_secs(300));
    for issue in [
        UsageIssue::RequestFailed,
        UsageIssue::AuthenticationRequired,
    ] {
        value.issue = Some(issue);
        assert_eq!(refresh_interval(&value), Duration::from_secs(300));
    }
    value.issue = Some(UsageIssue::NotReported);
    assert_eq!(refresh_interval(&value), Duration::from_secs(300));
}
#[test]
fn stateless_provider_usage_accepts_the_same_legacy_openai_bindings_as_access_status() {
    let oauth: Entry = serde_json::from_value(json!({"id":"credential","integrationID":"openai",
        "label":"OpenAI","value":{"type":"oauth"}}))
    .unwrap();
    for alias in ["factory-openai-legacy", "factory-openai", "factory-test"] {
        assert_eq!(bound_provider(alias, &oauth), Some("openai"));
    }
    let key: Entry = serde_json::from_value(json!({"id":"credential","integrationID":"openai",
        "label":"Wrong credential kind","value":{"type":"key"}}))
    .unwrap();
    assert_eq!(bound_provider("factory-openai-legacy", &key), None);
    let google = KeyModelProvider::Gemini.new_access_id();
    assert_eq!(bound_provider(&google, &oauth), None);
}

#[test]
fn stateless_provider_usage_keeps_zero_remaining_and_ignores_invalid_or_absent_values() {
    let value = json!({"plan_type":"pro","rate_limit":{
        "primary_window":{"used_percent":100,"limit_window_seconds":18000,"reset_at":300},
        "secondary_window":{"used_percent":42,"limit_window_seconds":604800,"reset_at":500}},
        "additional_rate_limits":[{"limit_name":"special","rate_limit":{
            "primary_window":{"used_percent":99,"limit_window_seconds":60,"reset_at":600}}}]});
    let sample = parse(&value, 1000);
    assert_eq!(sample.remaining_percent(1000), Some(0.0));
    assert_eq!(sample.windows.len(), 3);
    assert_eq!(sample.windows[0].resets_unix_ms, Some(300000));
    assert_eq!(sample.plan.as_deref(), Some("pro"));
    assert_eq!(parse(&json!({}), 1000).issue, Some(UsageIssue::NotReported));
    assert!(parse(
        &json!({"rate_limit":{"primary_window":{
        "used_percent":-1,"limit_window_seconds":1}}}),
        1000
    )
    .windows
    .is_empty());
}

#[tokio::test]
async fn stateless_provider_usage_uses_bound_account_and_never_exports_auth_or_error_bodies() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = axum::Router::new()
        .route(
            "/usage",
            get(|headers: HeaderMap| async move {
                assert_eq!(headers[header::AUTHORIZATION], "Bearer bound-secret");
                assert_eq!(headers["chatgpt-account-id"], "bound-account");
                Json(json!({"plan_type":"pro","rate_limit":{"primary_window":{
                "used_percent":23,"limit_window_seconds":18000,"reset_at":4_000_000_000u64}}}))
            }),
        )
        .route(
            "/denied",
            get(|| async { (StatusCode::UNAUTHORIZED, "secret backend diagnostic") }),
        );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let sample = fetch_usage(
        &client,
        &format!("http://{address}/usage"),
        "bound-secret",
        "bound-account",
    )
    .await;
    assert_eq!(sample.remaining_percent(crate::unix_ms()), Some(77.0));
    let serialized = serde_json::to_string(&sample).unwrap();
    assert!(!serialized.contains("bound-secret"));
    assert!(!serialized.contains("bound-account"));
    let denied = fetch_usage(
        &client,
        &format!("http://{address}/denied"),
        "bound-secret",
        "bound-account",
    )
    .await;
    assert_eq!(denied.issue, Some(UsageIssue::AuthenticationRequired));
    assert!(!serde_json::to_string(&denied)
        .unwrap()
        .contains("diagnostic"));
    server.abort();
}
