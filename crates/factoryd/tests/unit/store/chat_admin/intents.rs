use super::*;
use crate::store::mutation;

fn creation(project: ProjectId, runner: RunnerId, ids: &[TicketId], draft: bool) -> IntentWrite {
    serde_json::from_value(json!({"reason":"Alle fünf Intents anlegen","operation":{
    "action":"create_intent","body":{"title":"Backend","description":"API implementieren",
    "acceptance_criteria":"Anfragen werden validiert","settings":{
        "depends_on":ids,"implementer":{"access_id":"provider","model_id":"x"},
        "reasoning":{"mode":"variant","id":"high"},"local_mcps":["tools"],
        "submission":{"draft":draft,"runner_selection":{"runner_id":runner},
            "include_project_knowledge":true,"grill_me":true,
            "task":{"project_id":project,"request_id":RequestId::new(),"expected_revision":0,
                "id":null,"prompt":"","images":[]}}
    }}}}))
    .unwrap()
}

#[test]
fn stateless_five_configured_creations_replay_once_with_linked_ids() {
    let project = ProjectId::new();
    let runner = RunnerId::new();
    let mut ids = Vec::new();
    let mut writes = 0;
    for (index, edges) in [vec![], vec![0], vec![1], vec![1], vec![2, 3]]
        .into_iter()
        .enumerate()
    {
        let prerequisites = edges.into_iter().map(|i: usize| ids[i]).collect::<Vec<_>>();
        let request = creation(project, runner, &prerequisites, index == 4);
        let Write::CreateIntent { body } = &request.operation else {
            panic!()
        };
        assert!(body.prepare(ProjectId::new()).is_err());
        let configured = body.prepare(project).unwrap();
        assert_eq!(configured.depends_on.as_ref(), Some(&prerequisites));
        assert_eq!(configured.submission.draft, index == 4);
        assert_eq!(
            configured.submission.runner_selection.unwrap().runner_id,
            Some(runner)
        );
        assert_eq!(configured.submission.grill_me, Some(true));
        assert_eq!(configured.implementer.unwrap().model_id, "x");
        assert_eq!(configured.reasoning.unwrap().variant(), Some("high"));
        assert!(configured
            .submission
            .task
            .prompt
            .contains("Anfragen werden validiert"));
        let receipt = std::cell::RefCell::new(None);
        for _ in 0..2 {
            let id = mutation::apply(
                || Ok(()),
                || Ok(receipt.borrow().clone()),
                || {
                    writes += 1;
                    Ok(TicketId::new())
                },
                |id| {
                    receipt.replace(Some(json!(id)));
                    Ok(())
                },
            )
            .unwrap();
            if ids.len() == index {
                ids.push(id);
            } else {
                assert_eq!(ids[index], id);
            }
        }
    }
    assert_eq!(writes, 5);
}

#[test]
fn stateless_creation_needs_project_scope_and_specific_dependency_edits_respect_revocation() {
    let create = creation(ProjectId::new(), RunnerId::new(), &[], false);
    let id = TicketId::new();
    let edit:IntentWrite=serde_json::from_value(json!({"reason":"Entfernen","operation":{
        "action":"set_dependencies","resource":id,"body":{"request_id":RequestId::new(),"expected_revision":1,"depends_on":[]}
    }})).unwrap();
    let mut grant = ChatAdminGrant {
        revision: Revision(0),
        permissions: vec![],
    };
    assert!(create.authorized(&grant));
    grant.revision = Revision(1);
    assert!(!create.authorized(&grant));
    assert!(!edit.authorized(&grant));
    grant.permissions.push(Permission {
        capability: Capability::Intents,
        resource: id.to_string(),
    });
    assert!(!create.authorized(&grant));
    assert!(edit.authorized(&grant));
    grant.permissions[0].resource = "*".into();
    assert!(create.authorized(&grant));
}
