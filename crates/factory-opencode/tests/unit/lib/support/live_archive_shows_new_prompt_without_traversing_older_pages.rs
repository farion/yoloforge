#[tokio::test]
async fn live_archive_shows_new_prompt_without_traversing_older_pages() {
    use axum::{extract::Query, routing::get, Json, Router};
    use serde_json::json;
    use std::collections::BTreeMap;
    let server = Router::new().route("/api/session/ses_test/message", get(
        |Query(query): Query<BTreeMap<String, String>>| async move {
            assert_eq!(query.get("limit").map(String::as_str), Some("16"));
            assert_eq!(query.get("factory_archive").map(String::as_str), Some("1"));
            Json(match (query.get("order").map(String::as_str), query.get("cursor").map(String::as_str)) {
                (Some("desc"), None) => json!({"data":[{"id":"reply"},{"id":"current-prompt"}],"positions":{"reply":49,"current-prompt":47},"cursor":{"next":"older"}}),
                (Some("asc"), None) => json!({"data":[{"id":"old-prompt"}],"positions":{"old-prompt":0},"cursor":{"next":"newer"}}),
                (None, Some("newer")) => json!({"data":[{"id":"current-prompt"},{"id":"reply"}],"positions":{"reply":49,"current-prompt":47},"cursor":{"next":null}}),
                _ => panic!("unexpected archive request: {query:?}"),
            })
        },
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let client = OpenCodeClient::from_credentials(url, "test".into()).unwrap();
    let live = client.live_archive_page("ses_test").await.unwrap();
    let mut expected = vec![json!({"id":"current-prompt"}), json!({"id":"reply"})];
    for (message, position) in expected.iter_mut().zip([47, 49]) {
        factory_core::conversation_order::wrap(message, position);
    }
    assert_eq!(live, expected);
    let (old, next) = client.archive_page("ses_test", None).await.unwrap();
    let mut expected = json!({"id":"old-prompt"});
    factory_core::conversation_order::wrap(&mut expected, 0);
    assert_eq!(old, vec![expected]);
    assert_eq!(
        client
            .archive_page("ses_test", next.as_deref())
            .await
            .unwrap(),
        (live, None)
    );
    server.abort();
}
