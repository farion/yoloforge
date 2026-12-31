use super::*;

#[tokio::test]
pub(super) async fn client_observations_are_authenticated_distinct_and_ephemeral() {
    let srv = server().await;
    let http = Client::new();
    let id = RequestId::new().to_string();
    let path = "/v1/desktop/clients";
    // The observer itself has no client header and must not become a client node.
    let read = || request(&http, &srv, reqwest::Method::GET, path);
    assert!(read()
        .send()
        .await
        .unwrap()
        .json::<Vec<ClientPresence>>()
        .await
        .unwrap()
        .is_empty());
    let unauth = http
        .get(format!("{}{path}", srv.url))
        .header(
            VERSION_HEADER,
            factory_protocol::PROTOCOL_VERSION.to_string(),
        )
        .header("x-factory-client-id", &id)
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
    assert!(read()
        .send()
        .await
        .unwrap()
        .json::<Vec<ClientPresence>>()
        .await
        .unwrap()
        .is_empty());
    for (id, kind) in [(&id, "desktop"), (&RequestId::new().to_string(), "cli")] {
        assert!(read()
            .header("x-factory-client-id", id)
            .header("x-factory-client-kind", kind)
            .header("x-factory-client-os", "Windows")
            .send()
            .await
            .unwrap()
            .status()
            .is_success());
    }
    let observed = read()
        .send()
        .await
        .unwrap()
        .json::<Vec<ClientPresence>>()
        .await
        .unwrap();
    assert_eq!(observed.len(), 2);
    assert!(observed
        .iter()
        .any(|c| c.name == "Desktop" && c.operating_system.as_deref() == Some("Windows")));
    assert!(observed.iter().any(|c| c.name == "CLI"));
    assert!(observed.iter().all(|c| c.observed_unix_ms > 0));
    // Repeated calls from the same instance update rather than duplicate it.
    let body = read()
        .header("x-factory-client-id", &id)
        .header("x-factory-client-kind", "desktop")
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!body.contains(TOKEN));
    assert_eq!(
        serde_json::from_str::<Vec<ClientPresence>>(&body)
            .unwrap()
            .len(),
        2
    );
    let other = server().await;
    assert!(request(&http, &other, reqwest::Method::GET, path)
        .send()
        .await
        .unwrap()
        .json::<Vec<ClientPresence>>()
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
pub(super) async fn android_presence_reports_internet_without_a_public_source_address() {
    let srv = server().await;
    let http = Client::new();
    let id = RequestId::new().to_string();
    let android = || {
        request(&http, &srv, reqwest::Method::GET, "/v1/desktop/clients")
            .header("x-factory-client-id", &id)
            .header("x-factory-client-kind", "android")
    };
    for (header, expected) in [
        (Some("true"), true),
        (None, false),
        (Some("invalid"), false),
    ] {
        let mut request = android();
        if let Some(value) = header {
            request = request.header("x-factory-client-internet", value);
        }
        let clients = request
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Vec<ClientPresence>>()
            .await
            .unwrap();
        assert_eq!(clients.len(), 1);
        assert_eq!(clients[0].name, "Android");
        assert_eq!(clients[0].ip, "127.0.0.1".parse().ok());
        assert_eq!(clients[0].reported_internet, expected);
    }
}

#[tokio::test]
pub(super) async fn overview_uses_trusted_client_addresses_except_for_server_runners() {
    let srv = server_with_proxy(Some(factoryd::TrustedClientProxy(
        "127.0.0.1".parse().unwrap(),
    )))
    .await;
    let http = Client::new();
    let clients_path = "/v1/desktop/clients";
    let client_id = RequestId::new().to_string();
    let desktop = || {
        request(&http, &srv, reqwest::Method::GET, clients_path)
            .header("x-factory-client-id", &client_id)
            .header("x-factory-client-kind", "desktop")
    };
    let clients = desktop()
        .header("x-real-ip", "::ffff:8.8.8.8")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Vec<ClientPresence>>()
        .await
        .unwrap();
    assert_eq!(clients.len(), 1);
    assert_eq!(clients[0].ip, "8.8.8.8".parse().ok());
    for (headers, expected) in [
        (&[][..], "127.0.0.1"),
        (&["invalid"][..], "127.0.0.1"),
        (&["10.0.0.1"][..], "10.0.0.1"),
        (&["8.8.8.8", "1.1.1.1"][..], "127.0.0.1"),
    ] {
        let mut request = desktop().header("x-forwarded-for", "8.8.4.4");
        for &value in headers {
            request = request.header("x-real-ip", value);
        }
        let clients = request
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Vec<ClientPresence>>()
            .await
            .unwrap();
        assert_eq!(clients[0].ip, expected.parse().ok());
    }

    let mut server_runner = runner();
    server_runner.location = RunnerLocation::Server;
    for (runner, before, after) in [
        (runner(), "1.1.1.1", "2606:4700::42"),
        (server_runner, "127.0.0.1", "127.0.0.1"),
    ] {
        let registration = request(&http, &srv, reqwest::Method::POST, "/v1/runners/register")
            .header("x-real-ip", "1.1.1.1")
            .json(&runner)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Registration>()
            .await
            .unwrap();
        let read_ip = || async {
            request(&http, &srv, reqwest::Method::GET, "/v1/desktop/presence")
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json::<DesktopPresence>()
                .await
                .unwrap()
                .runners
                .into_iter()
                .find(|r| r.id == runner.id)
                .unwrap()
                .ip
        };
        assert_eq!(read_ip().await, before.parse().ok());
        request(
            &http,
            &srv,
            reqwest::Method::POST,
            &format!("/v1/runners/{}/heartbeat", runner.id),
        )
        .header("x-real-ip", "2606:4700::42")
        .json(&Heartbeat {
            issues: None,
            claude_catalog: None,
            claude_usage: None,
            resources: None,
            registration_id: registration.registration_id,
            opencode: runner.opencode.clone(),
        })
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
        assert_eq!(read_ip().await, after.parse().ok());
    }
}
