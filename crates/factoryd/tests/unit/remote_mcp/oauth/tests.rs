use super::*;

fn entry() -> RemoteMcp {
    RemoteMcp {
        reference: RemoteMcpRef {
            id: "docs".into(),
            name: "Docs".into(),
            revision: Revision(0),
        },
        url: "https://docs.example.invalid/mcp".into(),
        auth: RemoteMcpAuth::OAuth {
            client_id: "public-client".into(),
            authorization_url: "https://login.example.invalid/authorize".into(),
            token_url: "https://login.example.invalid/token".into(),
            redirect_uri: "https://factory.example.invalid/mcp-oauth/callback".into(),
            scope: "docs.read".into(),
        },
        has_key: false,
    }
}

#[test]
fn loopback_requires_the_authenticated_operator_and_matching_mcp() {
    let mut entry = entry();
    if let RemoteMcpAuth::OAuth { redirect_uri, .. } = &mut entry.auth {
        *redirect_uri = MCP_OAUTH_LOOPBACK_REDIRECT.into();
    }
    assert!(valid_settings(&entry.auth));
    let operator = DeviceId::new();
    let attempt = Attempt {
        entry,
        operator: Some(operator),
        verifier: "verifier".into(),
        expires: u64::MAX,
        staged: true,
    };
    assert!(accepts_callback(&attempt, Some(("docs", Some(operator)))));
    assert!(!accepts_callback(&attempt, None));
    assert!(!accepts_callback(&attempt, Some(("other", Some(operator)))));
    assert!(!accepts_callback(
        &attempt,
        Some(("docs", Some(DeviceId::new())))
    ));
}

#[tokio::test]
async fn verified_draft_is_only_persisted_by_explicit_commit() {
    let dir = tempfile::tempdir().unwrap();
    let gateway = Gateway::open(&dir.path().join("key"), false).unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let state = "a".repeat(43);
    let sealed = gateway.seal("docs", b"fixture-token".to_vec()).unwrap();
    gateway.0.oauth_results.lock().await.insert(
        state.clone(),
        Outcome {
            id: "docs".into(),
            operator: None,
            expires: unix_ms() + ATTEMPT_MS,
            saved: Some(true),
            staged: Some((entry(), sealed)),
        },
    );
    assert!(store.remote_mcp_credentials("docs").is_err());
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", socket.local_addr().unwrap());
    let app = router("fixture-admin-token", store.clone()).layer(Extension(gateway));
    let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let post = |action: &str, body: serde_json::Value| {
        client
            .post(format!("{base}/v1/mcp/remote/docs/oauth/{action}"))
            .bearer_auth("fixture-admin-token")
            .header(
                VERSION_HEADER,
                factory_protocol::PROTOCOL_VERSION.to_string(),
            )
            .json(&body)
    };
    let result: serde_json::Value = post("status", serde_json::json!({"attempt":state}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(result["status"], "verified");
    assert!(result["entry"].is_null());
    assert!(store.remote_mcp_credentials("docs").is_err());
    let commit = || {
        post(
            "commit",
            serde_json::json!({"attempt":state,"name":"Renamed"}),
        )
    };
    assert!(commit().send().await.unwrap().status().is_success());
    assert!(!commit().send().await.unwrap().status().is_success());
    let (saved, secret) = store.remote_mcp_credentials("docs").unwrap();
    assert_eq!(saved.reference.name, "Renamed");
    assert!(saved.has_key && secret.is_some());
    server.abort();
}

#[tokio::test]
async fn start_generates_browser_pkce_url_and_callback_consumes_state_once() {
    let dir = tempfile::tempdir().unwrap();
    let gateway = Gateway::open(&dir.path().join("key"), false).unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let meta = store
        .save_remote_mcp(entry(), Revision(0), None, false)
        .unwrap();
    assert!(valid_settings(&meta.auth));
    let app = router("fixture-admin-token", store.clone()).layer(Extension(gateway.clone()));
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", socket.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    let result = client
        .post(format!("{base}/v1/mcp/remote/docs/oauth/start"))
        .bearer_auth("fixture-admin-token")
        .header(
            VERSION_HEADER,
            factory_protocol::PROTOCOL_VERSION.to_string(),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(result.headers()[header::CACHE_CONTROL], "no-store");
    let value = result.json::<serde_json::Value>().await.unwrap();
    let url = url::Url::parse(value["url"].as_str().unwrap()).unwrap();
    let pairs = url.query_pairs().into_owned().collect::<BTreeMap<_, _>>();
    let state = &pairs["state"];
    assert_eq!(value["attempt"], *state);
    assert_eq!(pairs["code_challenge_method"], "S256");
    assert_eq!(pairs["resource"], meta.url);
    {
        let pending = gateway.0.oauth_pending.lock().await;
        let secret = &pending[state].verifier;
        assert_eq!(
            pairs["code_challenge"],
            URL_SAFE_NO_PAD.encode(Sha256::digest(secret))
        );
        assert!(!value.to_string().contains(secret));
    }
    let status = || {
        client
            .post(format!("{base}/v1/mcp/remote/docs/oauth/status"))
            .bearer_auth("fixture-admin-token")
            .header(
                VERSION_HEADER,
                factory_protocol::PROTOCOL_VERSION.to_string(),
            )
            .json(&serde_json::json!({"attempt":state}))
    };
    assert_eq!(
        status()
            .send()
            .await
            .unwrap()
            .json::<serde_json::Value>()
            .await
            .unwrap()["status"],
        "pending"
    );
    let callback = format!("{base}{CALLBACK}?state={state}&error=access_denied");
    assert_eq!(
        client.get(&callback).send().await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    assert!(gateway.0.oauth_pending.lock().await.is_empty());
    assert_eq!(
        status()
            .send()
            .await
            .unwrap()
            .json::<serde_json::Value>()
            .await
            .unwrap()["status"],
        "failed"
    );
    assert_eq!(
        client.get(&callback).send().await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    assert!(!store.remote_mcp_credentials("docs").unwrap().0.has_key);
    server.abort();
}

#[tokio::test]
async fn token_exchange_takes_rotating_refresh_tokens_and_never_changes_profile_revision() {
    let endpoint = Router::new().route("/token", post(|body: String| async move {
        let pairs = url::form_urlencoded::parse(body.as_bytes()).into_owned().collect::<BTreeMap<_,_>>();
        assert_eq!(pairs["grant_type"], "refresh_token");
        assert_eq!(pairs["refresh_token"], "previous-refresh");
        Json(serde_json::json!({"access_token":"new-access","refresh_token":"new-refresh","token_type":"Bearer","expires_in":120}))
    }));
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = url::Url::parse(&format!("http://{}/token", socket.local_addr().unwrap())).unwrap();
    let server = tokio::spawn(async move { axum::serve(socket, endpoint).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let rotated = exchange_at(
        &client,
        url,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", "previous-refresh"),
        ],
        Some("previous-refresh"),
    )
    .await
    .unwrap();
    assert_eq!(rotated.refresh.as_deref(), Some("new-refresh"));
    let dir = tempfile::tempdir().unwrap();
    let gateway = Gateway::open(&dir.path().join("key"), false).unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let before = gateway.seal("docs", b"previous".to_vec()).unwrap();
    let meta = store
        .save_remote_mcp(entry(), Revision(0), Some(before.clone()), false)
        .unwrap();
    let after = encode(&gateway, "docs", &rotated).unwrap();
    assert!(store
        .refresh_remote_mcp_secret("docs", meta.reference.revision, &before, &after)
        .unwrap());
    assert!(!store
        .refresh_remote_mcp_secret("docs", meta.reference.revision, &before, &after)
        .unwrap());
    let (refreshed, bytes) = store.remote_mcp_credentials("docs").unwrap();
    assert_eq!(refreshed, meta);
    assert_eq!(
        header(&gateway, &store, &refreshed, bytes).await.as_deref(),
        Some(&b"Bearer new-access"[..])
    );
    server.abort();
}
