use factory_protocol::chat_admin::{Capability, ChatAdminGrant, Permission};

fn roundtrip(schema: &Schema, value: &V) {
    let rows = prepare(schema, value).unwrap();
    let restored = reassemble(schema, rows).unwrap().remove(&0).unwrap();
    assert!(
        native_value_exact_eq(value, &restored),
        "{value:?} vs {restored:?}"
    );
}

fn grant() -> ChatAdminGrant {
    ChatAdminGrant {
        revision: Revision(u64::MAX),
        permissions: vec![
            Permission {
                capability: Capability::Grants,
                resource: CommandId::new().to_string(),
            },
            Permission {
                capability: Capability::Intents,
                resource: "*".into(),
            },
        ],
    }
}

#[test]
fn stateless_chat_admin_grants_and_mutation_receipts_have_closed_lossless_contracts() {
    let request = RequestId::new();
    let grant = serde_json::to_value(grant()).unwrap();
    let audit = serde_json::json!({"root":CommandId::new(),"device":DeviceId::new(),
        "request_id":request,"reason":"Grant only explicitly selected actions","grant":grant});
    assert_eq!(
        event_variant("chat.admin.grant", &audit).unwrap(),
        "ChatAdminGrantEvent"
    );
    roundtrip(find("ChatAdminGrantEvent").unwrap(), &audit);
    for (hint, value) in [
        ("ChatAdminGrant", grant.clone()),
        (
            "ChatAdminMutationReceipt",
            serde_json::json!({"request_id":request,"result":grant}),
        ),
    ] {
        assert_eq!(
            request_variant("request", &value, Some(hint)).unwrap(),
            hint
        );
        roundtrip(find(hint).unwrap(), &value);
    }
    let mut invalid = audit.clone();
    invalid["grant"]["permissions"][0]["capability"] = V::String("deploy_everything".into());
    assert!(event_variant("chat.admin.grant", &invalid).is_err());
    let mut unknown = audit;
    unknown["unexpected"] = V::Bool(true);
    assert!(event_variant("chat.admin.grant", &unknown).is_err());
}

#[test]
fn stateless_chat_admin_audit_keeps_each_operation_body_in_typed_relations() {
    let id = CommandId::new();
    let request = RequestId::new();
    for operation in [
        serde_json::json!({"action":"message_intent","resource":TicketId::new(),"body":{
            "request_id":request,"command_id":id,"prompt":"Grundriss auf 120 m² vergrößern"}}),
        serde_json::json!({"action":"control_intent","resource":TicketId::new(),"body":{
            "request_id":request,"command_id":id,"expected_revision":7,"action":"pause"}}),
        serde_json::json!({"action":"set_grant","resource":id,"body":{
            "request_id":request,"expected_revision":0,"reason":"delegation",
            "permissions":[{"capability":"intents","resource":"*"}]}}),
        serde_json::json!({"action":"pause_project","body":{
            "request_id":request,"expected_revision":1,"paused":true}}),
        serde_json::json!({"action":"factory_models","body":{
            "request_id":request,"settings":{"revision":3,"default_model":null,"roles":{},"accesses":[]}}}),
        serde_json::json!({"action":"cancel_intent","resource":TicketId::new(),"body":{
            "request_id":request,"expected_revision":u64::MAX}}),
        serde_json::json!({"action":"delete_intent","resource":TicketId::new(),"body":{
            "request_id":request}}),
        serde_json::json!({"action":"intent_action","resource":TicketId::new(),"body":{
            "request_id":request,"expected_revision":1,"action":"requeue"}}),
        serde_json::json!({"action":"edit_intent","resource":TicketId::new(),"body":{
            "task":{"request_id":request,"id":TicketId::new(),"expected_revision":2,
                "project_id":ProjectId::new(),"prompt":"keep full input","images":[]},
            "draft":true,"files":[]}}),
        serde_json::json!({"action":"retry_intent","resource":TicketId::new(),"body":{
            "request_id":request,"expected_revision":3,"previous_command":id}}),
        serde_json::json!({"action":"release_orphan","resource":TicketId::new(),"body":{
            "request_id":request,"expected_revision":4,"stream":StreamId::new(),"expected_stream_revision":5}}),
        serde_json::json!({"action":"retry_transition","resource":StreamId::new(),"body":{
            "request_id":request,"expected_revision":6,"previous_request":RequestId::new(),"reason":"retry",
            "expected_proof":{"container_id":"container","started_at":"boot","frozen":true,"observed_unix_ms":1}}}),
        serde_json::json!({"action":"control_stream","resource":StreamId::new(),"body":{
            "request_id":request,"expected_revision":7,"action":"pause"}}),
        serde_json::json!({"action":"interrupt_session","resource":id,"body":{
            "request_id":request,"command_id":id}}),
        serde_json::json!({"action":"terminate_command","resource":id,"body":{
            "request_id":request,"expected_stream_revision":8,"runtime":{
                "container_id":"container","started_at":"boot"},"previous_request":null,"reason":"stop"}}),
        serde_json::json!({"action":"prompt_session","resource":id,"body":{
            "request_id":request,"prompt":"full continuation","images":[],"files":[]}}),
        serde_json::json!({"action":"session_limit","body":{
            "request_id":request,"expected_revision":9,"max_sessions":3}}),
        serde_json::json!({"action":"configure_scheduler","body":{
            "request_id":request,"expected_revision":10,"enabled":true,"runner_ids":[RunnerId::new()],"max_parallel":2}}),
    ] {
        let audit = serde_json::json!({"chat_root":id,"command":CommandId::new(),
            "runner":RunnerId::new(),"registration":RegistrationId::new(),
            "request_id":request,"reason":"authorized administration","operation":operation});
        assert_eq!(
            event_variant("chat.admin.mutated", &audit).unwrap(),
            "ChatAdminMutationEvent"
        );
        roundtrip(find("ChatAdminMutationEvent").unwrap(), &audit);
        let mut invalid = audit;
        invalid["operation"]["body"]["not_an_operation_field"] = V::Bool(true);
        assert!(event_variant("chat.admin.mutated", &invalid).is_err());
    }
}

#[test]
fn stateless_chat_admin_response_preserves_the_unwrapped_wire_result() {
    roundtrip(
        find("ChatAdminMutationReceipt").unwrap(),
        &serde_json::json!({
        "request_id":RequestId::new(),"result":{"command_id":CommandId::new(),"state":"queued"}}),
    );
    let receipt = serde_json::json!({"request_id":RequestId::new(),
        "result":InterruptSession {request_id:RequestId::new(),command_id:CommandId::new()}});
    assert_eq!(
        request_variant("request", &receipt, Some("ChatAdminMutationReceipt")).unwrap(),
        "ChatAdminMutationReceipt"
    );
    roundtrip(find("ChatAdminMutationReceipt").unwrap(), &receipt);
    let mut unknown = receipt;
    unknown["result"]["unknown_attribute"] = V::Bool(true);
    assert!(request_variant("request", &unknown, Some("ChatAdminMutationReceipt")).is_err());
    let mut cancelled = ticket();
    cancelled["status"] = V::String("cancelled".into());
    let id = cancelled["id"].as_str().unwrap();
    assert_eq!(
        event_variant("intent.cancelled", &cancelled).unwrap(),
        "Ticket"
    );
    validate_event_identity("intent.cancelled", id, &cancelled).unwrap();
    assert!(
        validate_event_identity("intent.cancelled", &TicketId::new().to_string(), &cancelled)
            .is_err()
    );
    roundtrip(find("Ticket").unwrap(), &cancelled);
    let receipt = serde_json::json!({"request_id":RequestId::new(),"result":cancelled});
    roundtrip(find("ChatAdminMutationReceipt").unwrap(), &receipt);
}
