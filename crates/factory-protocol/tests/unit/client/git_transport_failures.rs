use super::*;

#[test]
fn tls_record_and_interrupted_pack_errors_are_recoverable_without_weakening_tls() {
    for diagnostic in [
        "gnutls_handshake() failed: cannot decrypt peer's message.",
        "recv failure: connection reset by peer",
        "fatal: early eof",
        "operation timed out",
    ] {
        assert!(transport_failure(diagnostic));
        let error = transfer_failure("fetch", 128, diagnostic.as_bytes());
        assert!(matches!(
            error.downcast_ref::<ClientError>(),
            Some(ClientError::Transport(_))
        ));
        assert!(!recovery::object_failure(&error));
    }
    for diagnostic in [
        "ssl certificate problem: certificate has expired",
        "authentication failed",
        "remote rejected",
    ] {
        assert!(!transport_failure(diagnostic));
    }
}
