use super::*;
#[test]
fn query_limits_and_masking() {
    assert!(Query::default().valid());
    assert!(!Query {
        lines: Some(501),
        ..Query::default()
    }
    .valid());
    assert!(!Query {
        since_ms: Some(2),
        until_ms: Some(1),
        ..Query::default()
    }
    .valid());
    for secret in [
        "Authorization: Bearer abc",
        "password=x",
        "https://user:pass@host",
        "api_key=abc",
        "ghp_012345678901234567890123456789012345",
        "-----BEGIN PRIVATE KEY-----",
        "0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef01234567",
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz+/==",
    ] {
        assert!(redact(secret).starts_with("[REDACTED"));
    }
    assert_eq!(
        redact("Runner connection refused"),
        "Runner connection refused"
    );
    let id = RequestId::new().to_string();
    assert_eq!(
        redact(&format!("Command {id} failed")),
        format!("Command {id} failed")
    );
    assert!(!Page::error("password=secret").bounded());
}
