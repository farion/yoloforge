#[test]
fn session_model_selection_updates_footer_without_a_new_execution() {
    let mut app = crate::tests::fixture();
    let execution = app.snapshot.as_ref().unwrap().commands[0].clone();
    let previous = execution
        .agent_spec
        .as_ref()
        .unwrap()
        .profile
        .model_id
        .clone();
    let project = app.snapshot.as_ref().unwrap().projects[0].id;
    let selected = factory_protocol::models::ModelSelection {
        access_id: "selected-provider".into(),
        model_id: "selected-model".into(),
    };
    app.settings.pending.push(serde_json::from_value(serde_json::json!({
        "id": 901, "server": app.server, "method": "PUT",
        "path": format!("/v1/commands/{}/session-options", execution.session_root()),
        "label": "Model", "body": {"request_id": factory_core::RequestId::new(), "change": {"model": selected}}
    })).unwrap());
    app.apply_session_model_receipt(901, &Ok(serde_json::json!({"saved": false})));
    assert!(app.snapshot.as_ref().unwrap().session_models.is_empty());
    app.apply_session_model_receipt(901, &Ok(serde_json::json!({"saved": true})));
    let details = app.session_execution_details(Some(&execution), None, project);
    assert!(details.contains("selected-model"), "{details}");
    assert_eq!(
        execution.agent_spec.as_ref().unwrap().profile.model_id,
        previous
    );
    // The durable projection survives closing/reopening a tab or serializing a page.
    let snapshot: factory_protocol::Snapshot =
        serde_json::from_value(serde_json::to_value(app.snapshot.as_deref().unwrap()).unwrap())
            .unwrap();
    assert_eq!(
        snapshot.session_models[&execution.session_root()].model_id,
        "selected-model"
    );
}

#[test]
fn session_reasoning_selection_updates_footer_and_preserves_execution_pin() {
    let mut app = crate::tests::fixture();
    let execution = app.snapshot.as_ref().unwrap().commands[0].clone();
    let original = execution.agent_spec.as_ref().unwrap().profile.clone();
    let project = app.snapshot.as_ref().unwrap().projects[0].id;
    app.models.factory.value = Some(
        serde_json::from_value(serde_json::json!({
            "revision":0,"default_model":null,"roles":{},"accesses":[{
                "id":"openai-test","name":"OpenAI","models":["gpt-6.1-sol-fast"],
                "details":{"gpt-6.1-sol-fast":{"name":"GPT 6.1 Sol Fast","variants":["low","high"]}}
            }]
        }))
        .unwrap(),
    );
    app.settings.pending.push(
        serde_json::from_value(serde_json::json!({
            "id":902,"server":app.server,"method":"PUT","label":"Reasoning",
            "path":format!("/v1/commands/{}/session-options",execution.session_root()),
            "body":{"request_id":factory_core::RequestId::new(),"change":{"selection":{
                "model":{"access_id":"openai-test","model_id":"gpt-6.1-sol-fast"},
                "reasoning":{"mode":"variant","id":"low"}
            }}}
        }))
        .unwrap(),
    );
    app.apply_session_model_receipt(902, &Ok(serde_json::json!({"saved":true})));
    let details = app.session_execution_details(Some(&execution), None, project);
    assert!(
        details.contains("gpt-6.1-sol-fast / low / OpenAI"),
        "{details}"
    );
    assert_eq!(execution.agent_spec.as_ref().unwrap().profile, original);
    let mut reasoning = factory_core::Reasoning::Variant {
        id: "unsupported".into(),
    };
    let model = factory_protocol::models::ModelSelection {
        access_id: "openai-test".into(),
        model_id: "gpt-6.1-sol-fast".into(),
    };
    crate::model_settings::normalize_reasoning(
        &app.models.factory.value.as_ref().unwrap().accesses,
        Some(&model),
        &mut reasoning,
    );
    assert_eq!(reasoning, factory_core::Reasoning::ModelDefault);
}

#[test]
fn native_model_switch_is_readable_without_changing_original_data() {
    let message = serde_json::json!({"id":"msg_switch","type":"model-switched","time":{"created":42},
        "previous":{"id":"old","providerID":"provider","variant":"default"},
        "model":{"id":"new","providerID":"provider"}});
    let original = message.clone();
    assert_eq!(
        native_blocks::model_switch(&message, &[]).as_deref(),
        Some("old / provider · default → new / provider")
    );
    assert_eq!(message, original);
    let mut extension = message.clone();
    extension["model"]["future"] = serde_json::json!("keep visible");
    assert!(native_blocks::model_switch(&extension, &[]).is_none());
    extension = message.clone();
    extension["metadata"] = serde_json::json!({"notice":"keep visible"});
    assert!(native_blocks::model_switch(&extension, &[]).is_none());
    extension = message;
    extension.as_object_mut().unwrap().remove("previous");
    assert_eq!(
        native_blocks::model_switch(&extension, &[]).as_deref(),
        Some("new / provider")
    );
}

#[test]
fn native_model_switch_uses_given_provider_names_for_both_models() {
    let message = serde_json::json!({"id":"switch","type":"model-switched","time":{"created":42},
        "previous":{"id":"old","providerID":"factory-openai-old","variant":"default"},
        "model":{"id":"new","providerID":"factory-openai-new"}});
    let original = message.clone();
    let mut catalog: Vec<factory_protocol::models::ModelAccess> =
        serde_json::from_value(serde_json::json!([
            {"id":"factory-openai-old","name":"My old provider","models":[]},
            {"id":"factory-openai-new","name":"My new provider","models":[]}
        ]))
        .unwrap();
    assert_eq!(
        native_blocks::model_switch(&message, &catalog).as_deref(),
        Some("old / My old provider · default → new / My new provider")
    );
    catalog[1].name = "Renamed provider".into();
    assert_eq!(
        native_blocks::model_switch(&message, &catalog).as_deref(),
        Some("old / My old provider · default → new / Renamed provider")
    );
    assert_eq!(
        native_blocks::model_switch(&message, &[]).as_deref(),
        Some("old · default → new")
    );
    assert_eq!(message, original);
}
