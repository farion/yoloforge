use super::*;
use serde_json::json;
#[test]
fn stateless_chat_admin_wire_is_typed_scoped_and_excludes_deployment() {
    let resource = TicketId::new();
    let request = RequestId::new();
    let manage: Manage =
        serde_json::from_value(json!({"reason":"Resume normal routing","operation":{
            "action":"intent_action","resource":resource,
            "body":{"request_id":request,"expected_revision":3,"action":"requeue"}
        }}))
        .unwrap();
    assert_eq!(manage.operation.request_id(), request);
    assert_eq!(
        manage.operation.permission(),
        Permission {
            capability: Capability::Intents,
            resource: resource.to_string()
        }
    );
    for operation in [
        json!({"action":"start_release","resource":resource,"body":{}}),
        json!({"action":"deploy","body":{}}),
        json!({"action":"cancel_intent","project":ProjectId::new(),"resource":resource,
            "body":{"request_id":request,"expected_revision":3}}),
        json!({"action":"cancel_intent","resource":resource,"body":{"request_id":request}}),
    ] {
        assert!(serde_json::from_value::<Operation>(operation).is_err());
    }
}
