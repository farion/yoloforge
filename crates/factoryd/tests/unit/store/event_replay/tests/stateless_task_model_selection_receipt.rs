#[test]
fn stateless_task_model_selection_response_is_saved_and_replayed_without_another_change() {
    use factory_protocol::models::{SetTaskModel, TaskModels};
    let _: fn(&Store, TicketId, SetTaskModel) -> Result<TaskModels> = Store::set_task_model;
    let response: TaskModels = serde_json::from_value(serde_json::json!({
        "implementer_override":{"access_id":"openai","model_id":"gpt-6.2-sol"},
        "implementer":{"access_id":"openai","model_id":"gpt-6.2-sol"},
        "orchestrator":{"access_id":"openai","model_id":"original-routing"},
        "reviewer":{"access_id":"openai","model_id":"original-reviewer"},
        "supervisor":null, "memorizer":null,
        "reasoning":{"override":{"mode":"inherit"},"implementer":{"mode":"model_default"}}
    }))
    .unwrap();
    let expected = serde_json::to_value(&response).unwrap();
    let hint = std::any::type_name::<TaskModels>();
    let stored = std::cell::RefCell::new(None);
    let returned = super::super::super::mutation::apply(
        || Ok(()),
        || Ok(None),
        || Ok(response.clone()),
        |response| {
            let value = serde_json::to_value(response)?;
            let schema = request_schema("models.task/intent", &value, Some(hint))?;
            assert_eq!(schema.name, "TaskModels");
            let restored = reassemble(schema, prepare(schema, &value)?)?
                .remove(&0)
                .unwrap();
            assert!(native_value_exact_eq(&value, &restored));
            *stored.borrow_mut() = Some(restored);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(returned, response);
    let replay: TaskModels = super::super::super::mutation::apply(
        || Ok(()),
        || Ok(stored.into_inner()),
        || panic!("A repeated request must not change the Intent again"),
        |_| panic!("A repeated request must not write another receipt"),
    )
    .unwrap();
    assert_eq!(serde_json::to_value(replay).unwrap(), expected);
}
