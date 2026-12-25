#[test]
fn stateless_runner_connection_has_a_closed_boolean_contract() {
    let runner=RunnerId::new().to_string();
    for online in [false,true] {
        let value=serde_json::json!(online);
        assert_eq!(event_variant("runner.connection",&value).unwrap(),"bool");
        validate_event_identity("runner.connection",&runner,&value).unwrap();
        let schema=find("bool").unwrap();
        let stored=prepare(schema,&value).unwrap();
        let restored=reassemble(schema,stored).unwrap().remove(&0).unwrap();
        assert!(native_value_exact_eq(&restored,&value));
    }
    for malformed in [serde_json::json!({"online":true}),serde_json::json!("online"),V::Null] {
        assert!(event_variant("runner.connection",&malformed).is_err());
    }
    let producer=include_str!("../../../../../src/store/scheduler/runner_recovery.rs");
    assert!(producer.contains("event(&db,\"runner.connection\",runner.to_string(),&online)"));
}
