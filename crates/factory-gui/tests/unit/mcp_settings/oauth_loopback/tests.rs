use super::*;

#[tokio::test]
async fn local_listener_ignores_wrong_state_and_delivers_the_matching_callback() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let received = receive(listener, "expected".into()).unwrap();
    for (state, status) in [("wrong", "400"), ("expected", "200")] {
        let mut browser = TcpStream::connect(address).await.unwrap();
        browser
            .write_all(
                format!("GET /mcp-oauth/callback?state={state}&code=demo HTTP/1.1\r\nHost: {address}\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
        let mut reply = String::new();
        timeout(Duration::from_secs(3), browser.read_to_string(&mut reply))
            .await
            .unwrap()
            .unwrap();
        assert!(reply.starts_with(&format!("HTTP/1.1 {status}")));
        assert!(!reply.contains("code=demo"));
    }
    let callback = timeout(Duration::from_secs(3), received)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(callback.code.as_deref(), Some("demo"));
}

#[test]
fn only_the_expected_callback_path_and_state_are_accepted() {
    let request = |query: &str| format!("GET /mcp-oauth/callback?{query} HTTP/1.1\r\n");
    let callback = parse(&request("state=expected&code=hello%2Bworld"), "expected").unwrap();
    assert_eq!(callback.code.as_deref(), Some("hello+world"));
    assert!(parse(&request("state=wrong&code=hello"), "expected").is_none());
    assert!(parse(
        &request("state=expected&state=other&code=hello"),
        "expected"
    )
    .is_none());
    assert!(parse(
        "GET /wrong?state=expected&code=hello HTTP/1.1\r\n",
        "expected"
    )
    .is_none());
    assert!(parse(&request("state=expected&error=access_denied"), "expected").is_some());
}
