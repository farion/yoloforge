#[test]
fn rpc_loading_is_transient_but_invalid_input_is_a_permanent_contract_error() {
    let path = "/api/rpc/yoloforge.native-auth/bind?location[directory]=private";
    let unavailable = RequestFailure::new(
        StatusCode::BAD_REQUEST,
        Method::POST,
        path,
        br#"{"type":"rpc.unavailable","message":"secret","data":{"token":"secret"}}"#,
    );
    assert!(!unavailable.permanent());
    assert!(unavailable.to_string().contains("[rpc.unavailable]"));
    let invalid=RequestFailure::new(StatusCode::BAD_REQUEST,Method::POST,path,
        br#"{"type":"rpc.invalid_input","message":"secret","data":{"issues":[{"path":["connection"],"code":"invalid_type"}]}}"#);
    assert!(invalid.permanent());
    assert!(invalid.to_string().contains("connection: invalid_type"));
    assert!(!invalid.to_string().contains("secret") && !invalid.to_string().contains("private"));
}
