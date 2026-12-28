#[test]
fn stateless_interrupt_session_response_uses_the_production_receipt_contract() {
    // Keep the operation's concrete response coupled to mutate's type hint.
    let _: fn(&Store, CommandId, InterruptSession) -> Result<InterruptSession> = Store::interrupt_session;
    let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/store/session_prompt_queue.rs"));
    let operation = source.split_once("pub fn interrupt_session(").unwrap().1
        .split_once("pub(super) fn interrupt_session_in(").unwrap().0;
    assert!(operation.contains("self.mutate(body.request_id,"));
    assert!(operation.contains("Self::interrupt_session_in(tx,root,&body)"));

    let response = InterruptSession { request_id: RequestId::new(), command_id: CommandId::new() };
    let value = serde_json::to_value(&response).unwrap();
    let hint = std::any::type_name::<InterruptSession>();
    let stored = std::cell::RefCell::new(None);
    let returned = super::super::super::mutation::apply(
        || Ok(()), || Ok(None), || Ok(response.clone()),
        |response| {
            let value = serde_json::to_value(response)?;
            // Same selection and preparation as insert_request_receipt/save_request.
            let name = request_variant(&response.request_id.to_string(), &value, Some(hint))?;
            assert_eq!(name, "InterruptSession");
            let schema = request_schema(&response.request_id.to_string(), &value, Some(hint))?;
            let rows = prepare(schema, &value)?;
            let restored = reassemble(schema, rows)?.remove(&0).unwrap();
            assert!(native_value_exact_eq(&value, &restored));
            *stored.borrow_mut() = Some(restored);
            Ok(())
        },
    ).unwrap();
    assert_eq!(serde_json::to_value(returned).unwrap(), value);
    let replay: InterruptSession = super::super::super::mutation::apply(
        || Ok(()), || Ok(stored.into_inner()),
        || panic!("A replay must never enqueue another interrupt"),
        |_| panic!("A replay must never write another receipt"),
    ).unwrap();
    assert_eq!(serde_json::to_value(replay).unwrap(), value);
    assert_eq!(request_variant("legacy", &value, None).unwrap(), "InterruptSession");
    assert_eq!(receipt_scopes("InterruptSession", &value).unwrap(),
        [response.command_id.to_string()].into_iter().collect());
    for bad in [
        serde_json::json!({"request_id":response.request_id}),
        serde_json::json!({"request_id":response.request_id,"command_id":"invalid"}),
        serde_json::json!({"request_id":response.request_id,"command_id":response.command_id,"extra":true}),
    ] {
        assert!(request_variant("invalid", &bad, Some(hint)).is_err());
    }
}
