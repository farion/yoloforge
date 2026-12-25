use super::*;
use axum::body::to_bytes;

#[test]
fn dynamic_registration_requires_a_public_client_and_the_factory_callback() {
    let redirect = Url::parse("https://factory.example/mcp-oauth/callback").unwrap();
    let mut response = client_document(None, &redirect);
    response["client_id"] = serde_json::json!("registered-id");
    let parse = |response| {
        serde_json::from_value::<RegisteredClient>(response)
            .unwrap()
            .public_id(&redirect)
    };
    assert_eq!(parse(response.clone()).as_deref(), Some("registered-id"));
    response["client_secret"] = serde_json::json!("unexpected-secret");
    assert!(parse(response.clone()).is_none());
    response["client_secret"] = serde_json::Value::Null;
    response["redirect_uris"] = serde_json::json!(["https://other.example/callback"]);
    assert!(parse(response).is_none());
}

#[test]
fn bearer_parameters_are_read_without_mistaking_a_bare_challenge_for_oauth() {
    let mut headers = HeaderMap::new();
    headers.append(header::WWW_AUTHENTICATE, "Bearer".parse().unwrap());
    assert!(challenge(&headers).metadata.is_none());
    headers.append(
        header::WWW_AUTHENTICATE,
        r#"Basic realm="other, realm", Bearer resource_metadata = "https://mcp.example/meta", scope="read write""#
            .parse()
            .unwrap(),
    );
    let parsed = challenge(&headers);
    assert_eq!(parsed.metadata.as_deref(), Some("https://mcp.example/meta"));
    assert_eq!(parsed.scope.as_deref(), Some("read write"));
}

#[tokio::test]
async fn client_metadata_uses_the_configured_public_origin() {
    let dir = tempfile::tempdir().unwrap();
    let gateway = Gateway::open(&dir.path().join("mcp.key"), false)
        .unwrap()
        .with_oauth_origin("https://factory.example")
        .unwrap();
    let response = client_metadata(Some(Extension(gateway))).await;
    assert_eq!(response.status(), StatusCode::OK);
    let data: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(
        data["client_id"],
        "https://factory.example/mcp-oauth/client.json"
    );
    assert_eq!(
        data["redirect_uris"][0],
        "https://factory.example/mcp-oauth/callback"
    );
    assert_eq!(data["token_endpoint_auth_method"], "none");
}
