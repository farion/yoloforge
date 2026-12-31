use super::*;
use factory_protocol::mcp::{LocalMcpCatalog, SetLocalMcpCatalog};
use reqwest::Method;
use serde_json::{json, Value};

#[tokio::test]
async fn only_the_assigned_registration_can_take_and_finish_a_probe_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let runner = RunnerId::new();
    let other = RunnerId::new();
    let program = std::env::current_exe().unwrap();
    let program = program.to_str().unwrap();
    let catalog = store
        .save_local_mcp_catalog(SetLocalMcpCatalog {
            request_id: RequestId::new(),
            catalog: LocalMcpCatalog {
                revision: Revision(0),
                entries: vec![LocalMcp {
                    all_runners: false,
                    excluded_runners: vec![],
                    id: "blender".into(),
                    name: "Blender".into(),
                    runners: vec![runner],
                    command: vec![program.into()],
                }],
            },
        })
        .unwrap();
    let app = router("fixture-admin-token", store.clone());
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    let ask = |method, path: &str| {
        client
            .request(method, format!("{url}{path}"))
            .bearer_auth("fixture-admin-token")
            .header(
                VERSION_HEADER,
                factory_protocol::PROTOCOL_VERSION.to_string(),
            )
    };
    let register = |id| {
        ask(Method::POST, "/v1/runners/register").json(&RegisterRunner {
            id,
            instance_id: InstanceId::new(),
            name: "Runner".into(),
            location: RunnerLocation::Local,
            capabilities: vec![LOCAL_MCP_PROBE_CAPABILITY.into()],
            version: "fixture".into(),
            opencode: OpenCodeStatus::Ready {
                version: "2.4.1".into(),
            },
        })
    };
    let a = register(runner)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["registration_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let b = register(other)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["registration_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let start = || {
        ask(Method::POST, "/v1/mcp/local/blender/test")
            .json(&json!({"runner":runner,"expected_revision":catalog.revision}))
    };
    let created = start()
        .send()
        .await
        .unwrap()
        .json::<LocalMcpProbeView>()
        .await
        .unwrap();
    assert_eq!(created.status, ProbeStatus::Pending);
    assert_eq!(start().send().await.unwrap().status(), StatusCode::CONFLICT);
    let take = |id, registration: &str| {
        ask(Method::POST, &format!("/v1/runners/{id}/mcp-tests/take"))
            .header(RUNNER_HEADER, registration)
    };
    assert_eq!(
        take(other, &b)
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap(),
        Value::Null
    );
    let received = take(runner, &a)
        .send()
        .await
        .unwrap()
        .json::<LocalMcpProbe>()
        .await
        .unwrap();
    assert_eq!(received.id, created.id);
    assert_eq!(received.command, [program]);
    assert_eq!(
        take(runner, &a)
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap(),
        Value::Null
    );
    let finish = |id, registration: &str| {
        ask(Method::POST, &format!("/v1/runners/{id}/mcp-tests"))
            .header(RUNNER_HEADER, registration)
            .json(&LocalMcpProbeView {
                id: created.id,
                status: ProbeStatus::Connected,
            })
    };
    assert_eq!(
        finish(other, &b).send().await.unwrap().status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        finish(runner, &a).send().await.unwrap().status(),
        StatusCode::OK
    );
    let observed = ask(Method::GET, &format!("/v1/mcp/local-tests/{}", created.id))
        .send()
        .await
        .unwrap()
        .json::<LocalMcpProbeView>()
        .await
        .unwrap();
    assert_eq!(observed.status, ProbeStatus::Connected);
    let stale = start()
        .send()
        .await
        .unwrap()
        .json::<LocalMcpProbeView>()
        .await
        .unwrap();
    store
        .save_local_mcp_catalog(SetLocalMcpCatalog {
            request_id: RequestId::new(),
            catalog,
        })
        .unwrap();
    assert_eq!(
        take(runner, &a)
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap(),
        Value::Null
    );
    let observed = ask(Method::GET, &format!("/v1/mcp/local-tests/{}", stale.id))
        .send()
        .await
        .unwrap()
        .json::<LocalMcpProbeView>()
        .await
        .unwrap();
    assert_eq!(observed.status, ProbeStatus::Unavailable);
    server.abort();
}
