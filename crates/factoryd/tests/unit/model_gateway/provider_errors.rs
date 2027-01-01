use super::*;

#[test]
fn stateless_provider_limits_remain_separate_and_keep_the_provider_explanation() {
    let details = json!({"error":{"message":"image exceeds 5 MiB maximum"}});
    let message = rejection_message("anthropic", StatusCode::BAD_REQUEST, Some(&details));
    assert_eq!(
        message,
        "anthropic: request rejected by provider (HTTP 400): image exceeds 5 MiB maximum"
    );
    let message = rejection_message("GitHub Copilot", StatusCode::PAYLOAD_TOO_LARGE, None);
    assert!(message.contains("GitHub Copilot: provider size limit exceeded"));
    assert!(message.contains("not the YoloForge 32 MiB image limit"));
}
