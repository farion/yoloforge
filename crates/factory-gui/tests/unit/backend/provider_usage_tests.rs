use super::*;
#[tokio::test]
async fn quota_errors_and_invalid_responses_are_not_converted_to_empty_provider_lists() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        for (status, body) in [("404 Not Found", "{}"), ("200 OK", "{}"), ("200 OK", "[]")] {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut header = Vec::new();
            while !header.ends_with(b"\r\n\r\n") {
                header.push(stream.read_u8().await.unwrap());
                assert!(header.len() < 16384);
            }
            assert!(String::from_utf8_lossy(&header).starts_with("GET /v1/models/usage HTTP/1.1"));
            let response=format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    let client = FactoryClient::new(&endpoint, &"t".repeat(32)).unwrap();
    assert!(
        read_provider_usage(&client).await.is_err(),
        "A missing endpoint is not an empty catalog"
    );
    assert!(
        read_provider_usage(&client).await.is_err(),
        "A malformed response is not an empty catalog"
    );
    assert!(read_provider_usage(&client).await.unwrap().is_empty());
    server.await.unwrap();
}
