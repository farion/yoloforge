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
    let presence=producer.split("fn set_runner_presence(").nth(1).unwrap()
        .split("fn depart_runner(").next().unwrap();
    assert!(!presence.contains("event("),"Transport observations must not enqueue workflow events");
    let departure=producer.split("pub(crate) fn depart_runner(").nth(1).unwrap()
        .split("pub(crate) fn reconcile_project_runner(").next().unwrap()
        .split_whitespace().collect::<String>();
    let event=departure.find("event(&db,\"runner.connection\",runner.to_string(),&false)?").unwrap();
    assert!(departure.contains("WHERErunner_id=$1ANDpresence_generation<$2"));
    assert!(departure.find("returnOk(())").unwrap()<event,"stale generations must not publish a departure");
    let commit=departure.rfind("db.commit()?").unwrap();
    assert!(event<commit,"the Boolean departure event belongs to the transaction");
    assert!(commit<departure.find("self.wake_scheduler()").unwrap(),"wake only after committing the departure");
}
