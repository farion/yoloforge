#[test]
fn queued_intent_model_dialog_updates_only_selection_using_the_loaded_revision() {
    let mut app = crate::tests::fixture();
    let mut ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
    ticket.status = TicketState::WaitingCapacity;
    ticket.execution_command = None;
    ticket.requested_session = None;
    let original = serde_json::to_value(&ticket).unwrap();
    let mut dialog = OptionsDialog::open_intent(&mut app, &ticket);
    assert!(!dialog.loaded);
    assert!(dialog.read.is_some());
    assert!(app.settings.pending.is_empty());
    let options = dialog
        .receive_options(json!({
            "revision": 42, "include_project_knowledge": true, "grill_me": false,
            "local_mcps":["retain-this-tool"], "models":{
                "implementer_override":null,
                "orchestrator":null,
                "implementer":{"access_id":"openai","model_id":"old"},
                "reasoning":{"override":{"mode":"inherit"}}
            }
        }))
        .unwrap();
    assert_eq!(options.model.model_id, "old");
    dialog.model = Some(ModelSelection {
        access_id: "openai".into(),
        model_id: "gpt-6.2-sol".into(),
    });
    dialog.reasoning = options.reasoning;
    let body = dialog.intent_body().unwrap();
    assert_eq!(dialog.path(), format!("/v1/tasks/{}/models", ticket.id));
    assert_eq!(body["expected_revision"], 42);
    assert_eq!(body["implementer"]["model_id"], "gpt-6.2-sol");
    assert_eq!(body["reasoning"]["mode"], "inherit");
    assert_eq!(body.as_object().unwrap().len(), 4);
    assert_eq!(serde_json::to_value(&ticket).unwrap(), original);
}
