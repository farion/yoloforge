use super::*;
use factory_core::{RequestId, Revision};
use factory_protocol::models::{FactoryModelSettings, ModelAccess, RoleModels, SetFactoryModels};

#[tokio::test]
async fn opencode_free_access_uses_the_native_catalog_without_a_credential() {
    let (central, central_task) = serve(Router::new().route("/api/model", get(|| async {
        Json(json!({"data":[{"id":"big-pickle","providerID":"opencode","type":"chat","enabled":true,
            "capabilities":{"tools":true},"cost":[{"input":0,"output":0}]}]}))
    }))).await;
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    store.enable_model_settings().unwrap();
    let key = "factory-model-gateway-test-key-only";
    let admin = "factory-admin-test-key-at-least-thirty-two";
    let gateway = Gateway::managed(
        central,
        "test-password-at-least-thirty-two".into(),
        key.into(),
    )
    .unwrap();
    let (base, factory_task) = serve(crate::router_with_model_gateway(
        admin,
        store.clone(),
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
        Some(gateway),
    ))
    .await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let add = |token| {
        client
            .post(format!("{base}/v1/model-settings/opencode-free"))
            .bearer_auth(token)
            .header(
                factory_protocol::VERSION_HEADER,
                factory_protocol::PROTOCOL_VERSION.to_string(),
            )
            .json(&json!({"name":"OpenCode Free"}))
            .send()
    };
    assert_eq!(add(key).await.unwrap().status(), StatusCode::UNAUTHORIZED);
    let added: Value = add(admin)
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        added["automatic_default"],
        json!({"access_id":"opencode","model_id":"big-pickle"})
    );
    assert!(store.model_binding(OPENCODE_FREE_ACCESS).unwrap().is_none());
    let accesses: Vec<ModelAccess> = client
        .get(format!("{base}/v1/model-gateway/catalog"))
        .bearer_auth(key)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(accesses[0].id, OPENCODE_FREE_ACCESS);
    assert_eq!(accesses[0].models, ["big-pickle"]);
    let status: Value = client
        .get(format!("{base}/v1/model-settings/accesses/opencode/status"))
        .bearer_auth(admin)
        .header(
            factory_protocol::VERSION_HEADER,
            factory_protocol::PROTOCOL_VERSION.to_string(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(status["state"], "ready");
    assert_eq!(
        store.remove_model_access(OPENCODE_FREE_ACCESS).unwrap().1,
        None
    );
    factory_task.abort();
    central_task.abort();
}

#[tokio::test]
async fn copilot_device_login_binds_the_account_and_relays_its_native_protocol() {
    use factory_protocol::models::{ModelTransport, COPILOT_ACCESS_PREFIX};
    let label = Arc::new(tokio::sync::Mutex::new(None::<String>));
    let set_label = label.clone();
    let (mock, upstream_task) = serve(Router::new()
        .route("/api/integration/github-copilot", get(|| async {
            Json(json!({"data":{"methods":[{"id":"device","type":"oauth"}]}}))
        }))
        .route("/api/integration/github-copilot/connect/oauth", post(move |Json(body): Json<Value>| async move {
            assert_eq!(body["methodID"], "device");
            assert_eq!(body["answer"], json!({"deploymentType":"github.com"}));
            *set_label.lock().await = body["label"].as_str().map(str::to_owned);
            Json(json!({"data":{"attemptID":"copilot-attempt","mode":"auto",
                "url":"https://github.com/login/device","instructions":"Enter code: TEST-0000"}}))
        }))
        .route("/api/integration/github-copilot/connect/oauth/copilot-attempt", get(|| async {
            Json(json!({"data":{"status":"complete"}}))
        }))
        .route("/api/credential", get(move || {
            let label = label.clone();
            async move {
                let label = label.lock().await;
                Json(json!({"data":label.iter().map(|label| json!({
                    "id":"copilot-credential","label":label,"integrationID":"github-copilot","active":true,
                    "value":{"type":"oauth","methodID":"device","refresh":"only-on-factory","expires":0}
                })).collect::<Vec<_>>()}))
            }
        }))
        .route("/user", get(|headers: HeaderMap| async move {
            assert_eq!(headers[header::AUTHORIZATION], "Bearer only-on-factory");
            Json(json!({"id":42}))
        }))
        .route("/models", get(|headers: HeaderMap| async move {
            assert_eq!(headers[header::AUTHORIZATION], "Bearer only-on-factory");
            Json(json!({"data":[{
                "id":"gpt-5","supported_endpoints":["/responses"],
                "capabilities":{"supports":{"tool_calls":true},"limits":{"max_prompt_tokens":8192,"max_output_tokens":4096}}
            }]}))
        }))
        .route("/responses", post(|headers: HeaderMap, Json(body): Json<Value>| async move {
            assert_eq!(headers[header::AUTHORIZATION], "Bearer only-on-factory");
            assert_eq!(body["store"], false);
            ([(header::CONTENT_TYPE, "text/event-stream")], "data: copilot\n\n")
        }))
        .route("/api/credential/copilot-credential", axum::routing::delete(|| async {
            StatusCode::NO_CONTENT
        }))
    ).await;
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    store.enable_model_settings().unwrap();
    let key = "factory-model-gateway-test-key-only";
    let admin = "factory-admin-test-key-at-least-thirty-two";
    let mut gateway = Gateway::managed(
        mock.clone(),
        "test-password-at-least-thirty-two".into(),
        key.into(),
    )
    .unwrap();
    Arc::get_mut(&mut gateway.0).unwrap().copilot_test_upstream = Some(mock);
    let (base, factory_task) = serve(crate::router_with_model_gateway(
        admin,
        store.clone(),
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
        Some(gateway),
    ))
    .await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let alias = format!("{COPILOT_ACCESS_PREFIX}{}", RequestId::new());
    let oauth = format!("{base}/v1/model-settings/accesses/{alias}/github-copilot/oauth");
    let start = client
        .post(format!("{oauth}/start"))
        .bearer_auth(admin)
        .header(
            factory_protocol::VERSION_HEADER,
            factory_protocol::PROTOCOL_VERSION.to_string(),
        )
        .json(&json!({"name":"Copilot test"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(start["url"], "https://github.com/login/device");
    let done = client
        .post(format!("{oauth}/complete"))
        .bearer_auth(admin)
        .header(
            factory_protocol::VERSION_HEADER,
            factory_protocol::PROTOCOL_VERSION.to_string(),
        )
        .json(&json!({"attempt_id":start["attemptID"]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(done["connected"], true);
    assert_eq!(
        store.factory_models().unwrap().accesses[0].transports["gpt-5"],
        ModelTransport::Responses
    );
    let infer = |path| {
        client
            .post(format!("{base}/v1/model-gateway/{alias}/{path}"))
            .bearer_auth(key)
            .json(&json!({"model":"gpt-5","input":[],"store":true}))
            .send()
    };
    assert_eq!(
        infer("chat/completions").await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        infer("responses").await.unwrap().text().await.unwrap(),
        "data: copilot\n\n"
    );
    let remove = |token| {
        client
            .delete(format!("{base}/v1/model-settings/accesses/{alias}"))
            .bearer_auth(token)
            .header(
                factory_protocol::VERSION_HEADER,
                factory_protocol::PROTOCOL_VERSION.to_string(),
            )
            .send()
    };
    assert_eq!(
        remove(key).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let removed = remove(admin)
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(removed["credential_removed"], true);
    assert!(store.model_binding(&alias).unwrap().is_none());
    let settings = store.factory_models().unwrap();
    assert!(settings.accesses.is_empty() && settings.default_model.is_none());
    assert_eq!(
        infer("responses").await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    factory_task.abort();
    upstream_task.abort();
}

#[tokio::test]
async fn runner_model_access_is_revocable_and_does_not_accept_control_credentials() {
    use factory_core::{DeviceRole, RunnerId};
    use factory_protocol::CreateDevice;
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let gateway =
        Gateway::managed("http://127.0.0.1:1".into(), "p".repeat(40), "k".repeat(40)).unwrap();
    let headers = |token: &str| {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );
        headers
    };
    assert!(
        gateway
            .allows_runner(&headers(&"k".repeat(40)), &store)
            .await
    );
    assert!(
        !gateway
            .allows_runner(&headers(&"x".repeat(40)), &store)
            .await
    );
    for role in [DeviceRole::Admin, DeviceRole::Operator, DeviceRole::Runner] {
        let credential = store
            .create_device(CreateDevice {
                name: "Test".into(),
                role,
                runner_id: (role == DeviceRole::Runner).then(RunnerId::new),
            })
            .unwrap();
        assert_eq!(
            gateway
                .allows_runner(&headers(&credential.token), &store)
                .await,
            role == DeviceRole::Runner
        );
        store.revoke_device(credential.device.id).unwrap();
        assert!(
            !gateway
                .allows_runner(&headers(&credential.token), &store)
                .await
        );
    }
}

async fn serve(router: Router) -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, task)
}

#[tokio::test]
async fn missing_content_type_only_allows_sse_and_preserves_the_stream() {
    assert_eq!(
        event_stream_prefix(b"event: response.created\ndata: {"),
        Some(true)
    );
    let mock = Router::new()
        .route(
            "/stream",
            get(|| async {
                let chunks = futures_util::stream::iter([
                    Ok::<_, std::io::Error>(": hello\n\nevent: response.created\n"),
                    Ok("da"),
                    Ok("ta: {\"type\":\"response.created\"}\n\n"),
                    Ok("data: [DONE]\n\n"),
                ]);
                Body::from_stream(chunks)
            }),
        )
        .route(
            "/json",
            get(|| async { Body::from("{\"error\":\"not a stream\"}\n") }),
        )
        .route("/empty", get(|| async { Body::empty() }));
    let (url, server) = serve(mock).await;
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    for suffix in ["/stream", "/json", "/empty"] {
        let response = http.get(format!("{url}{suffix}")).send().await.unwrap();
        assert!(!response.headers().contains_key(header::CONTENT_TYPE));
        let response = model_stream(response).await;
        if suffix == "/stream" {
            assert_eq!(
                response.headers()[header::CONTENT_TYPE],
                "text/event-stream"
            );
            let bytes = axum::body::to_bytes(response.into_body(), 1024)
                .await
                .unwrap();
            assert_eq!(bytes, ": hello\n\nevent: response.created\ndata: {\"type\":\"response.created\"}\n\ndata: [DONE]\n\n");
        } else {
            assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        }
    }
    server.abort();
}

#[derive(Default)]
struct LoginMock {
    labels: BTreeMap<String, String>,
    credentials: Vec<Value>,
    discovery_reads: usize,
    status_reads: usize,
}
type Login = Arc<tokio::sync::Mutex<LoginMock>>;

#[tokio::test]
async fn factory_auth_is_central_and_independent_accesses_stream_without_account_switching() {
    let abort_alias = format!("factory-openai-{}", RequestId::new());
    let abort_prefix = abort_alias.clone();
    let waiting = Arc::new(tokio::sync::Notify::new());
    let waiting_mock = waiting.clone();
    let fake = Router::new()
        .route("/api/integration/openai", get(|State(state): State<Login>| async move {
            let mut state = state.lock().await;
            state.discovery_reads += 1;
            let methods = if state.discovery_reads == 1 { json!([]) } else {
                json!([{"id":"chatgpt-headless","type":"oauth"}])
            };
            Json(json!({"data":{"methods":methods}}))
        }))
        .route("/api/integration/openai/connect/oauth", post(
            |State(state): State<Login>, Json(body): Json<Value>| async move {
                let mut state = state.lock().await;
                assert!(state.discovery_reads >= 2, "OAuth was attempted before plugin readiness");
                let label = body["label"].as_str().unwrap();
                assert_eq!(body["methodID"], "chatgpt-headless");
                let id = (state.labels.len() + 1).to_string();
                state.labels.insert(id.clone(), label.into());
                Json(json!({"data":{"attemptID":id,"url":"https://auth.openai.com/device","instructions":"Demo","mode":"auto"}}))
            }))
        .route("/api/integration/openai/connect/oauth/{attempt}", get(
            move |State(state): State<Login>, Path(id): Path<String>| {
                let waiting_mock = waiting_mock.clone();
                let abort_prefix = abort_prefix.clone();
                async move {
                let mut state = state.lock().await;
                let label = state.labels[&id].clone();
                if label.starts_with(&abort_prefix) {
                    drop(state);
                    waiting_mock.notify_one();
                    return Json(json!({"data":{"status":"pending"}}));
                }
                state.status_reads += 1;
                if state.status_reads == 1 {
                    return Json(json!({"data":{"status":"pending"}}));
                }
                for entry in &mut state.credentials { entry["active"] = json!(false); }
                let account = if id == "4" { "1" } else { id.as_str() };
                state.credentials.push(json!({"id":id,"label":label,"integrationID":"openai",
                    "active": true, "value":{"type":"oauth", "access":format!("oauth-{id}"),
                        "refresh":format!("refresh-secret-{id}"), "expires": crate::unix_ms() + 60_000,
                        "metadata":{"accountID":account}}}));
                Json(json!({"data":{"status":"complete"}}))
            }}))
        .route("/api/credential", get(|State(state): State<Login>| async move {
            Json(json!({"data":state.lock().await.credentials}))
        }))
        .route("/api/rpc/yoloforge.native-auth/resolve",post(|Json(body):Json<Value>|async move {
            let id=body["input"]["connection"]["id"].as_str().unwrap();
            Json(json!({"output":{"credential":{"access":format!("oauth-{id}"),
                "expires":crate::unix_ms()+3_600_000,"accountID":id},"models":[]}}))
        }))
        .route("/api/model", get(|| async {
            Json(json!({"data":[
                {"id":"example-alias","modelID":"example-model","providerID":"openai","type":"chat","enabled":true},
                {"id":"image","providerID":"openai","type":"image"},
                {"id":"no","providerID":"openai","type":"chat","enabled":false},
                {"id":"other","providerID":"another","type":"chat"},
            ]}))
        }))
        .route("/responses", post(|headers: HeaderMap, Json(body): Json<Value>| async move {
            let id = headers["chatgpt-account-id"].to_str().unwrap();
            assert_eq!(headers[header::AUTHORIZATION], format!("Bearer oauth-{id}"));
            assert_eq!(body["model"], "test-model");
            assert_eq!(body["store"], false);
            assert_eq!(body["stream"], true);
            assert!(!body.as_object().unwrap().contains_key("max_output_tokens"));
            ([(header::CONTENT_TYPE, "text/event-stream")], format!("data: account-{id}\n\n"))
        }))
        .with_state(Login::default());
    let (mock, mock_task) = serve(fake).await;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("factory.state")).unwrap();
    store
        .set_factory_models(SetFactoryModels {
            request_id: RequestId::new(),
            settings: FactoryModelSettings {
                reasoning: Default::default(),
                revision: Revision(0),
                default_model: None,
                roles: RoleModels::default(),
                accesses: ["factory-work", "factory-private"]
                    .into_iter()
                    .map(|name| ModelAccess {
                        details: Default::default(),
                        id: name.into(),
                        name: name.into(),
                        models: vec!["test-model".into()],
                        transports: Default::default(),
                    })
                    .collect(),
            },
        })
        .unwrap();
    let key1 = "model-key-one-at-least-thirty-two";
    let key2 = "model-key-two-at-least-thirty-two";
    let admin = "factory-admin-at-least-thirty-two";
    let gateway = Gateway(Arc::new(Inner {
        central: Registration {
            url: mock.clone(),
            password: "private".into(),
        },
        keys: [key1, key2]
            .into_iter()
            .map(|key| Sha256::digest(key).into())
            .collect(),
        client: reqwest::Client::builder().no_proxy().build().unwrap(),
        upstream: format!("{mock}/responses"),
        copilot_test_upstream: None,
        pending: Default::default(),
        resolving: Default::default(),
        usage_cache: Default::default(),
        usage_view: Default::default(),
        google_usage: Default::default(),
        google_usage_wake: Default::default(),
        status_observations: Default::default(),
    }));
    let (factory, server) = serve(crate::router_with_model_gateway(
        admin,
        store.clone(),
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
        Some(gateway),
    ))
    .await;
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let control = |path: &str, bearer: &str| {
        http.post(format!("{factory}{path}"))
            .bearer_auth(bearer)
            .header(
                factory_protocol::VERSION_HEADER,
                factory_protocol::PROTOCOL_VERSION.to_string(),
            )
    };
    for (alias, id) in [("factory-work", "1"), ("factory-private", "2")] {
        let oath = format!("/v1/model-settings/accesses/{alias}/openai/oauth");
        assert_eq!(
            control(&oath, key1).send().await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        let begun = control(&oath, admin).send().await.unwrap();
        assert_eq!(begun.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(begun.json::<Value>().await.unwrap()["attemptID"], id);
        let completed = control(&format!("{oath}/complete"), admin)
            .json(&json!({"attempt_id":id}))
            .send()
            .await
            .unwrap();
        assert_eq!(
            completed.json::<Value>().await.unwrap(),
            json!({"connected":true})
        );
        assert_eq!(store.model_binding(alias).unwrap().as_deref(), Some(id));
    }
    let infer = |alias: &str, token: &str, model: &str| {
        http.post(format!("{factory}/v1/model-gateway/{alias}/responses"))
            .bearer_auth(token)
            .header("ChatGPT-Account-Id", "ignored")
            .json(&json!({"model":model,"input":[],"max_output_tokens":10,"store":true}))
            .send()
    };
    let (a, b) = tokio::join!(
        infer("factory-work", key1, "test-model"),
        infer("factory-private", key2, "test-model")
    );
    assert_eq!(a.unwrap().text().await.unwrap(), "data: account-1\n\n");
    assert_eq!(b.unwrap().text().await.unwrap(), "data: account-2\n\n");
    assert_eq!(
        infer("factory-work", key2, "test-model")
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
        "data: account-1\n\n"
    );
    assert_eq!(
        infer("factory-work", admin, "test-model")
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        infer("factory-work", key1, "other").await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    let path = "/v1/model-settings/accesses/factory-work/openai/oauth";
    for (attempt, expected, binding) in
        [("3", StatusCode::CONFLICT, "1"), ("4", StatusCode::OK, "4")]
    {
        let begun: Value = control(path, admin)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(begun["attemptID"], attempt);
        let completed = control(&format!("{path}/complete"), admin)
            .json(&json!({"attempt_id":attempt}))
            .send()
            .await
            .unwrap();
        assert_eq!(completed.status(), expected);
        assert_eq!(
            store.model_binding("factory-work").unwrap().as_deref(),
            Some(binding)
        );
    }
    let begun: Value = control(path, admin)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let payload = json!({"attempt_id":begun["attemptID"]});
    let cancelled: Value = control(&format!("{path}/cancel"), admin)
        .json(&payload)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cancelled["cancelled"], true);
    assert_eq!(
        control(&format!("{path}/complete"), admin)
            .json(&payload)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    let alias = format!("factory-openai-{}", RequestId::new());
    let path = format!("/v1/model-settings/accesses/{alias}/openai/oauth");
    let begun: Value = control(&format!("{path}/start"), admin)
        .json(&json!({"name":"Neuer Zugang"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!store
        .factory_models()
        .unwrap()
        .accesses
        .iter()
        .any(|a| a.id == alias));
    control(&format!("{path}/complete"), admin)
        .json(&json!({"attempt_id":begun["attemptID"]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    // The original HTTP response body was not consumed. Read the exact
    // receipt without invoking the upstream completion again.
    let attempt = begun["attemptID"].as_str().unwrap();
    let receipt: Value = http
        .get(format!("{factory}{path}/complete/{attempt}"))
        .bearer_auth(admin)
        .header(
            factory_protocol::VERSION_HEADER,
            factory_protocol::PROTOCOL_VERSION.to_string(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(receipt["access_id"], alias);
    assert_eq!(receipt["attempt_id"], attempt);
    assert_eq!(receipt["outcome"]["connected"], true);
    let reopened = Store::open_test(&dir.path().join("factory.state")).unwrap();
    assert_eq!(
        reopened
            .oauth_completion(&alias, attempt)
            .unwrap()
            .flatten(),
        Some(receipt["outcome"].clone())
    );
    assert!(!reopened.begin_oauth_completion(&alias, attempt).unwrap());
    let saved = store
        .factory_models()
        .unwrap()
        .accesses
        .into_iter()
        .find(|a| a.id == alias)
        .unwrap();
    assert_eq!(saved.name, "Neuer Zugang");
    assert_eq!(saved.models, ["example-model"]);
    let path = format!("/v1/model-settings/accesses/{abort_alias}/openai/oauth");
    let begun: Value = control(&format!("{path}/start"), admin)
        .json(&json!({"name":"Wird abgebrochen"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let payload = json!({"attempt_id":begun["attemptID"]});
    let completion = tokio::spawn(
        control(&format!("{path}/complete"), admin)
            .json(&payload)
            .send(),
    );
    tokio::time::timeout(Duration::from_secs(2), waiting.notified())
        .await
        .unwrap();
    let cancelled: Value = control(&format!("{path}/cancel"), admin)
        .json(&payload)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cancelled["cancelled"], true);
    let completion: Value = tokio::time::timeout(Duration::from_secs(2), completion)
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(completion["cancelled"], true);
    assert!(store.model_binding(&abort_alias).unwrap().is_none());
    server.abort();
    mock_task.abort();
}
