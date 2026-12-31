#[test]
fn stateless_factory_mcp_tokens_survive_restart_but_remain_command_scoped() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("mcp-key");
    let first = Gateway::open(&path, false).unwrap();
    let second = Gateway::open(&path, true).unwrap();
    let actor = store::factory_merger::actor();
    let registration = RegistrationId(actor.0);
    let one = path_for(actor, CommandId::new(), "docs");
    let two = path_for(actor, CommandId::new(), "docs");
    assert_eq!(
        first.token(&one, registration),
        second.token(&one, registration)
    );
    assert_ne!(
        first.token(&one, registration),
        second.token(&two, registration)
    );
    let runner = RegistrationId::new();
    assert_ne!(first.token(&one, runner), second.token(&one, runner));
}

use super::*;

const KEY: &str = "test-secret-value-do-not-echo";

fn meta() -> RemoteMcp {
    RemoteMcp {
        reference: RemoteMcpRef {
            id: "docs".into(),
            name: "Docs".into(),
            revision: Revision(0),
        },
        url: "https://docs.example.invalid/mcp".into(),
        auth: RemoteMcpAuth::Header {
            name: "x-api-key".into(),
            bearer: false,
        },
        has_key: false,
    }
}

#[test]
fn vault_is_private_authenticated_and_persists_without_reusing_lease_keys() {
    let dir = tempfile::tempdir().unwrap();
    let key_file = dir.path().join("key");
    assert!(Gateway::open(&key_file, true).is_err());
    let gateway = Gateway::open(&key_file, false).unwrap();
    let sealed = gateway.seal("docs", KEY.as_bytes().to_vec()).unwrap();
    assert!(!sealed
        .windows(KEY.len())
        .any(|bytes| bytes == KEY.as_bytes()));
    let reopened = Gateway::open(&key_file, true).unwrap();
    assert!(reopened.open_secret("other", sealed.clone()).is_none());
    assert_eq!(
        reopened
            .open_secret("docs", sealed)
            .unwrap()
            .to_str()
            .unwrap(),
        KEY
    );
    let registration = RegistrationId::new();
    assert_ne!(
        gateway.token("/command/one", registration),
        reopened.token("/command/one", registration)
    );
    assert_ne!(
        gateway.token("/command/one", registration),
        gateway.token("/command/two", registration)
    );
    assert_ne!(
        gateway.token("/command/one", registration),
        gateway.token("/command/one", RegistrationId::new())
    );
    for url in [
        "http://example.com/mcp",
        "https://127.0.0.1/mcp",
        "https://169.254.169.254/mcp",
        "https://[::ffff:127.0.0.1]/mcp",
        "https://example.com/mcp?token=secret",
        "https://a:b@example.com/mcp",
    ] {
        assert!(valid_url(url).is_none(), "{url}");
    }
    assert!(valid_url("https://docs.example.com/mcp").is_some());
}

#[tokio::test]
async fn connection_test_lists_tools_without_calling_any() {
    let dir = tempfile::tempdir().unwrap();
    let gateway = Gateway::open(&dir.path().join("key"), false).unwrap();
    let endpoint = Router::new().route("/mcp", post(|headers: HeaderMap, Json(body): Json<serde_json::Value>| async move {
        if headers.get("x-api-key").is_none_or(|v| v != KEY) {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        match body["method"].as_str() {
            Some("initialize") => ([(SESSION, "test-session")], Json(serde_json::json!({
                "jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26"}
            }))).into_response(),
            Some("notifications/initialized") => {
                assert_eq!(headers[SESSION], "test-session");
                StatusCode::ACCEPTED.into_response()
            }
            Some("tools/list") => {
                assert_eq!(headers[PROTOCOL], "2025-03-26");
                ([(header::CONTENT_TYPE, "text/event-stream")],
                 "event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[]}}\r\n\r\n").into_response()
            }
            _ => panic!("Connection test attempted an unexpected MCP action"),
        }
    }).delete(|headers: HeaderMap| async move {
        assert_eq!(headers[SESSION], "test-session");
        assert_eq!(headers["x-api-key"], KEY);
        StatusCode::NO_CONTENT
    }));
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = url::Url::parse(&format!("http://{}/mcp", socket.local_addr().unwrap())).unwrap();
    let server = tokio::spawn(async move { axum::serve(socket, endpoint).await.unwrap() });
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    let sealed = gateway.seal("docs", KEY.as_bytes().to_vec());
    assert_eq!(
        probe_endpoint(&gateway, &meta(), sealed, url.clone(), client.clone()).await,
        "connected"
    );
    assert_eq!(
        probe_endpoint(&gateway, &meta(), None, url, client).await,
        "needs_auth"
    );
    server.abort();
}

#[tokio::test]
async fn forwarding_replaces_proxy_authorization_and_filters_headers_and_redirects() {
    let dir = tempfile::tempdir().unwrap();
    let gateway = Gateway::open(&dir.path().join("key"), false).unwrap();
    let endpoint = Router::new()
        .route(
            "/mcp",
            post(|headers: HeaderMap, body: Bytes| async move {
                assert_eq!(headers["x-api-key"], KEY);
                assert_eq!(headers[SESSION], "session-a");
                assert!(!headers.contains_key(header::AUTHORIZATION));
                assert!(!headers.contains_key(header::COOKIE));
                if body == "forbidden" {
                    (StatusCode::FORBIDDEN, KEY).into_response()
                } else if body == "redirect" {
                    (
                        StatusCode::TEMPORARY_REDIRECT,
                        [(header::LOCATION, "/never")],
                    )
                        .into_response()
                } else {
                    (
                        [
                            (header::CONTENT_TYPE, "text/event-stream"),
                            (header::SET_COOKIE, "hidden=1"),
                            (header::HeaderName::from_static(SESSION), "session-a"),
                        ],
                        "data: test\n\n",
                    )
                        .into_response()
                }
            }),
        )
        .route("/never", post(|| async { StatusCode::OK }));
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = url::Url::parse(&format!("http://{}/mcp", socket.local_addr().unwrap())).unwrap();
    let server = tokio::spawn(async move { axum::serve(socket, endpoint).await.unwrap() });
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    let sealed = gateway.seal("docs", KEY.as_bytes().to_vec());
    let mut headers = HeaderMap::new();
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_static("Bearer transport-only"),
    );
    headers.insert(header::COOKIE, HeaderValue::from_static("never=send"));
    headers.insert(
        header::HeaderName::from_static(SESSION),
        HeaderValue::from_static("session-a"),
    );
    let response = forward(
        &gateway,
        &meta(),
        sealed.clone(),
        client.clone(),
        url.clone(),
        Method::POST,
        headers.clone(),
        Bytes::from_static(b"forbidden"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body = axum::body::to_bytes(response.into_body(), 256)
        .await
        .unwrap();
    assert_eq!(
        body,
        "Remote-MCP: Der externe MCP-Server hat den Zugriff verweigert."
    );
    let response = forward(
        &gateway,
        &meta(),
        sealed.clone(),
        client.clone(),
        url.clone(),
        Method::POST,
        headers.clone(),
        Bytes::from_static(b"normal"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[SESSION], "session-a");
    assert!(!response.headers().contains_key(header::SET_COOKIE));
    assert_eq!(
        axum::body::to_bytes(response.into_body(), 100)
            .await
            .unwrap(),
        "data: test\n\n"
    );
    let response = forward(
        &gateway,
        &meta(),
        sealed,
        client,
        url,
        Method::POST,
        headers,
        Bytes::from_static(b"redirect"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    assert!(!response.headers().contains_key(header::LOCATION));
    server.abort();
}

#[tokio::test]
async fn gui_key_save_does_not_return_the_key_and_rotation_requires_the_revision() {
    let dir = tempfile::tempdir().unwrap();
    let gateway = Gateway::open(&dir.path().join("key"), false).unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let app = router("fixture-admin-token", store.clone()).layer(Extension(gateway.clone()));
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", socket.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    let request = |method: Method, path: &str| {
        client
            .request(method, format!("{base}{path}"))
            .bearer_auth("fixture-admin-token")
            .header(
                VERSION_HEADER,
                factory_protocol::PROTOCOL_VERSION.to_string(),
            )
    };
    let path = "/v1/mcp/remote/docs";
    let body = |rev, url, key| {
        serde_json::json!({"expected_revision": rev, "name": "Docs",
        "url": url, "auth":{"type":"header","name":"X-API-Key","bearer":false}, "key":key})
    };
    let reply = request(Method::PUT, path)
        .json(&body(0, "https://docs.example.invalid/mcp", Some(KEY)))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!reply.contains(KEY));
    assert!(serde_json::from_str::<RemoteMcp>(&reply).unwrap().has_key);
    let (_, sealed) = store.remote_mcp_credentials("docs").unwrap();
    assert!(sealed.is_some());
    let choices = request(Method::GET, "/v1/mcp/local/choices")
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(
        choices.contains("Docs") && !choices.contains("example.invalid") && !choices.contains(KEY)
    );
    let response = request(Method::PUT, path)
        .json(&body(1, "https://other.example.invalid/mcp", None))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let response = request(Method::PUT, path)
        .json(&body(
            0,
            "https://docs.example.invalid/mcp",
            Some("replacement"),
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        request(
            Method::POST,
            &path_for(RunnerId::new(), CommandId::new(), "docs")
        )
        .send()
        .await
        .unwrap()
        .status(),
        StatusCode::FORBIDDEN
    );
    server.abort();
}
