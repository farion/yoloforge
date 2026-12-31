use super::*;
use serde_json::json;

fn fixture() -> (Ticket, TaskModels, SetTaskModel) {
    let ticket = serde_json::from_value(json!({
        "id": TicketId::new(), "project_id": ProjectId::new(), "revision": 7,
        "key": "NOCA-55", "title": "Keep the original input", "description": "Original",
        "acceptance_criteria": "", "priority": 1, "status": "waiting_capacity",
        "created_unix_ms": 10, "updated_unix_ms": 20, "state_changed_unix_ms": 15,
        "depends_on": [], "draft": false, "routing_note": "Waiting for a free slot"
    }))
    .unwrap();
    let current = serde_json::from_value(json!({
        "implementer_override": null,
        "implementer": {"access_id":"openai","model_id":"original"},
        "orchestrator": {"access_id":"openai","model_id":"routing"},
        "reviewer": {"access_id":"openai","model_id":"review"},
        "supervisor": {"access_id":"openai","model_id":"supervise"},
        "memorizer": {"access_id":"openai","model_id":"remember"},
        "reasoning": {"reviewer":{"mode":"variant","id":"high"}}
    }))
    .unwrap();
    let body = SetTaskModel {
        request_id: RequestId::new(),
        expected_revision: Revision(7),
        implementer: ModelSelection {
            access_id: "openai".into(),
            model_id: "gpt-6.2-sol".into(),
        },
        reasoning: Reasoning::Inherit,
    };
    (ticket, current, body)
}

#[test]
fn stateless_waiting_intent_model_change_preserves_input_routing_and_other_role_pins() {
    let (ticket, current, body) = fixture();
    let before = serde_json::to_value(&ticket).unwrap();
    let next = revised_selection(&ticket, &current, &body, Reasoning::ModelDefault).unwrap();
    assert_eq!(next.implementer.as_ref(), Some(&body.implementer));
    assert_eq!(next.implementer_override.as_ref(), Some(&body.implementer));
    assert_eq!(next.orchestrator, current.orchestrator);
    assert_eq!(next.reviewer, current.reviewer);
    assert_eq!(next.supervisor, current.supervisor);
    assert_eq!(next.memorizer, current.memorizer);
    assert_eq!(next.reasoning["reviewer"], current.reasoning["reviewer"]);
    assert_eq!(next.reasoning["override"], Reasoning::Inherit);
    assert_eq!(next.reasoning["implementer"], Reasoning::ModelDefault);
    assert_eq!(serde_json::to_value(&ticket).unwrap(), before);
    assert_eq!(
        revised_selection(&ticket, &next, &body, Reasoning::ModelDefault).unwrap(),
        next
    );
}

#[test]
fn stateless_model_change_rejects_stale_revision_and_started_or_closed_intents() {
    let (mut ticket, current, mut body) = fixture();
    body.expected_revision = Revision(6);
    assert!(matches!(
        revised_selection(&ticket, &current, &body, Reasoning::ModelDefault),
        Err(StoreError::RevisionConflict(Revision(7)))
    ));
    body.expected_revision = ticket.revision;
    for state in [
        TicketState::Done,
        TicketState::Cancelled,
        TicketState::InProgress,
    ] {
        ticket.status = state;
        assert!(revised_selection(&ticket, &current, &body, Reasoning::ModelDefault).is_err());
    }
    ticket.status = TicketState::WaitingCapacity;
    ticket.execution_command = Some(CommandId::new());
    assert!(revised_selection(&ticket, &current, &body, Reasoning::ModelDefault).is_err());
    ticket.execution_command = None;
    ticket.requested_session = Some(CommandId::new());
    assert!(revised_selection(&ticket, &current, &body, Reasoning::ModelDefault).is_err());
    ticket.requested_session = None;
    ticket.status = TicketState::Draft;
    assert!(revised_selection(&ticket, &current, &body, Reasoning::ModelDefault).is_err());
    ticket.status = TicketState::WaitingCapacity;
    ticket.draft = true;
    assert!(revised_selection(&ticket, &current, &body, Reasoning::ModelDefault).is_err());
}
