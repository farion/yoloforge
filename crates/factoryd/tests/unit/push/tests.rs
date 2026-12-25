use super::*;
#[tokio::test]
async fn push_has_no_factory_data_or_tokens_and_does_not_follow_redirects() {
    use axum::{
        http::{HeaderMap, StatusCode},
        response::IntoResponse,
        routing::post,
        Router,
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/topic", listener.local_addr().unwrap());
    let router = Router::new().route(
        "/topic",
        post(|headers: HeaderMap, body: String| async move {
            assert_eq!(headers["click"], "yoloforge://overview");
            assert!(!headers.contains_key("authorization"));
            assert!(!body.contains("question_id"));
            (
                StatusCode::TEMPORARY_REDIRECT,
                [("location", "http://127.0.0.1:1/secret")],
            )
                .into_response()
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let config = Config {
        endpoint,
        token_file: None,
    };
    config.validate().unwrap();
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    assert!(deliver(&client, &config).await.is_err());
    server.abort();
    for endpoint in [
        "http://remote.example/topic",
        "https://user:pass@host/topic",
        "https://host/topic?token=secret",
    ] {
        assert!(Config {
            endpoint: endpoint.into(),
            token_file: None
        }
        .validate()
        .is_err());
    }
}
