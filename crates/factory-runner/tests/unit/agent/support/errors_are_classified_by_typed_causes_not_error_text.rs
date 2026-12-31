#[test]
fn errors_are_classified_by_typed_causes_not_error_text() {
    use factory_protocol::AgentRecoveryAction::*;
    for (kind, expected) in [
        (std::io::ErrorKind::StorageFull, StorageFull),
        (std::io::ErrorKind::PermissionDenied, PermissionDenied),
        (std::io::ErrorKind::NotFound, InternalError),
        (std::io::ErrorKind::ConnectionReset, ReconnectOpenCode),
    ] {
        let error = anyhow::Error::new(std::io::Error::new(kind, "arbitrary text"))
            .context("workspace operation");
        assert_eq!(failure_action(&error), expected);
    }
    assert_eq!(
        failure_action(&anyhow::anyhow!("Storage full is only text")),
        InternalError
    );
}
