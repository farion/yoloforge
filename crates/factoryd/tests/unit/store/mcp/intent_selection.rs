use super::*;
use serde_json::json;

fn fixture() -> (Ticket, SetIntentMcps, ProjectLocalMcps) {
    let ticket = serde_json::from_value(json!({
        "id": TicketId::new(), "project_id": ProjectId::new(), "revision": 7,
        "key": "NOCA-77", "title": "Wait for NOCA-74", "description": "Original",
        "acceptance_criteria": "", "priority": 1, "status": "waiting_capacity",
        "created_unix_ms": 10, "updated_unix_ms": 20, "state_changed_unix_ms": 15,
        "depends_on": [TicketId::new()], "draft": false, "routing_note": "Waiting"
    }))
    .unwrap();
    let body = SetIntentMcps {
        request_id: RequestId::new(),
        expected_revision: Revision(7),
        optional_mcps: vec!["remote".into(), "local".into(), "remote".into()],
    };
    let grants = ProjectLocalMcps {
        revision: Revision(2),
        required: vec![],
        optional: vec!["local".into(), "remote".into()],
    };
    (ticket, body, grants)
}

#[test]
fn stateless_intent_mcp_selection_is_independent_of_state_sessions_and_runners() {
    let (mut ticket, mut body, grants) = fixture();
    for &state in TicketState::ALL {
        ticket.status = state;
        ticket.draft = state == TicketState::Draft;
        for started in [false, true] {
            ticket.execution_command = started.then(CommandId::new);
            ticket.requested_session = started.then(CommandId::new);
            ticket.requested_runner = started.then(RunnerId::new);
            let original = serde_json::to_value(&ticket).unwrap();
            assert_eq!(
                revised_selection(&ticket, &body, &grants).unwrap(),
                ["local", "remote"],
                "{state:?}, started={started}"
            );
            body.optional_mcps.clear();
            assert!(revised_selection(&ticket, &body, &grants)
                .unwrap()
                .is_empty());
            body.optional_mcps = vec!["local".into(), "remote".into()];
            assert_eq!(serde_json::to_value(&ticket).unwrap(), original);
        }
    }
}

#[test]
fn stateless_intent_mcp_selection_preserves_revision_fencing_and_project_grants() {
    let (ticket, mut body, mut grants) = fixture();
    body.expected_revision = Revision(6);
    assert!(matches!(
        revised_selection(&ticket, &body, &grants),
        Err(StoreError::RevisionConflict(Revision(7)))
    ));
    body.expected_revision = ticket.revision;
    body.optional_mcps.push("unauthorized".into());
    grants.optional.retain(|id| id != "remote");
    assert_eq!(
        revised_selection(&ticket, &body, &grants).unwrap(),
        ["local"]
    );
    grants.optional.clear();
    assert!(revised_selection(&ticket, &body, &grants)
        .unwrap()
        .is_empty());
}

#[test]
fn stateless_intent_mcp_change_builds_future_profiles_without_mutating_live_permissions() {
    let (ticket, mut body, grants) = fixture();
    let local = LocalMcp {
        id: "local".into(),
        name: "Local".into(),
        command: vec!["/missing/program".into()],
        all_runners: false,
        runners: vec![],
        excluded_runners: vec![],
    };
    let catalog = LocalMcpCatalog {
        revision: Revision(1),
        entries: vec![local],
    };
    let remote = RemoteMcp {
        reference: RemoteMcpRef {
            id: "remote".into(),
            name: "Remote".into(),
            revision: Revision(1),
        },
        url: "https://example.invalid/mcp".into(),
        auth: RemoteMcpAuth::None,
        has_key: false,
    };
    let remote = [remote];
    let resolve = |body: &SetIntentMcps| {
        let selection = revised_selection(&ticket, body, &grants).unwrap();
        profile_for_ids(
            &selected_ids(&grants, &selection).unwrap(),
            &catalog,
            &remote,
        )
    };
    let started = resolve(&body);
    assert_eq!(started.local.len(), 1);
    assert_eq!(started.remote, [remote[0].reference.clone()]);
    body.optional_mcps = vec!["remote".into()];
    let continued = resolve(&body);
    assert!(continued.local.is_empty());
    assert_eq!(continued.remote, [remote[0].reference.clone()]);
    assert_eq!(started.local.len(), 1, "accepted grants are immutable");
    body.optional_mcps.clear();
    assert!(resolve(&body).is_empty());
    // Missing or disabled tools remain optional at execution time.
    let runner = RunnerId::new();
    assert!(filter_runtime_profile(&started, &grants, &catalog, &[], runner).is_empty());
}
