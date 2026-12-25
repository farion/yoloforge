#[test]
fn missing_runner_lease_is_distinct_from_missing_commands_and_routes() {
    let path = "/v1/runners/runner/commands/command/result";
    let error = |message: &str| ApiError {
        code: ErrorCode::NotFound, message: message.into(),
        request_id: RequestId::new(), current_revision: None,
    };
    assert_eq!(runner_error_code(path, error("Runner must register")), ErrorCode::RegistrationExpired);
    for message in ["Command not found", "Route not found"] {
        assert_eq!(runner_error_code(path, error(message)), ErrorCode::NotFound);
    }
    assert_eq!(runner_error_code("/v1/projects/project", error("Runner must register")), ErrorCode::NotFound);
}
