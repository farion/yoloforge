#[test]
fn session_deletion_is_a_typed_import_fence_not_a_generic_conflict() {
    for code in [
        ErrorCode::SessionPurging,
        ErrorCode::WorkBusy,
        ErrorCode::WorkConflict,
        ErrorCode::WorkOwnershipChanged,
        ErrorCode::WorkTransitionRejected,
        ErrorCode::RegistrationExpired,
    ] {
        let expected = code == ErrorCode::SessionPurging;
        let error = ClientError::Http {
            status: StatusCode::CONFLICT,
            code: Some(code),
            current_revision: None,
            detail: None,
        };
        assert_eq!(error.session_purging(), expected);
    }
    let response: ApiError = serde_json::from_value(serde_json::json!({
        "code":"session_purging","message":"Session deletion is prepared",
        "request_id":factory_core::RequestId::new()
    }))
    .unwrap();
    assert_eq!(response.code, ErrorCode::SessionPurging);
    assert!(!ClientError::RequestTimeout.session_purging());
}
