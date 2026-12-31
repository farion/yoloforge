#[test]
fn chat_creation_submits_a_saved_draft_or_enqueued_intent() {
    let project = ProjectId::new();
    for enqueue in [false, true] {
        let intent = DirectIntent {
            title: "Suche verbessern".into(),
            prompt: "Suche verbessern\n\nNach Datum sortieren.".into(),
            enqueue,
        };
        let request = RequestId::new();
        let submission = intent.submission(project, request);
        assert_eq!(submission.draft, !enqueue);
        assert_eq!(submission.task.prompt, intent.prompt);
        assert_eq!(submission.task.project_id, project);
        assert_eq!(submission.task.request_id, request);
        assert_eq!(submission.task.expected_revision, Revision(0));
        assert!(submission.task.id.is_none());
        assert!(
            submission.task.requested_session.is_none(),
            "the Direct must remain independent"
        );
    }
}
