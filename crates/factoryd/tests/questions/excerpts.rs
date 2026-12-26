use super::*;

#[test]
pub(super) fn excerpts_survive_restart_and_reject_stale_foreign_and_oversized_samples() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("excerpt.state");
    let store = Store::open_test(&path).unwrap();
    let (runner, cmd) = setup(&store);
    let body = ReportExcerpt {
        ownership_epoch: 1,
        excerpt: SessionExcerpt {
            activity: Some("Compiling the project".into()),
            session_title: Some("OpenCode: Farben abstimmen".into()),
            session_id: agent_session_id(cmd.id),
            revision: Revision(1),
            captured_unix_ms: 1,
            older_omitted: false,
            messages: vec![ExcerptMessage {
                id: "msg_test".into(),
                kind: "assistant".into(),
                text: "tool output: U\u{0000}T\u{0000}F\u{0000} · literal \\\\u0000".into(),
                truncated: false,
            }],
        },
    };
    assert!(store
        .report_excerpt(RunnerId::new(), cmd.id, body.clone())
        .is_err());
    assert_eq!(
        store.report_excerpt(runner, cmd.id, body.clone()).unwrap(),
        body.excerpt
    );
    drop(store);
    let store = Store::open_test(&path).unwrap();
    assert_eq!(store.excerpt(cmd.id).unwrap(), Some(body.excerpt.clone()));
    assert_eq!(
        store
            .snapshot()
            .unwrap()
            .session_titles
            .get(&agent_session_id(cmd.id))
            .map(String::as_str),
        Some("OpenCode: Farben abstimmen")
    );
    assert_eq!(
        store.report_excerpt(runner, cmd.id, body.clone()).unwrap(),
        body.excerpt
    );
    let mut changed = body.clone();
    changed.excerpt.messages[0].text = "changed".into();
    assert!(store
        .report_excerpt(runner, cmd.id, changed.clone())
        .is_err());
    changed.excerpt.revision = Revision(2);
    store
        .report_excerpt(runner, cmd.id, changed.clone())
        .unwrap();
    assert!(store.report_excerpt(runner, cmd.id, body).is_err());
    let mut oversized = changed.clone();
    oversized.excerpt.revision = Revision(3);
    oversized.excerpt.messages[0].text = "x".repeat(8193);
    assert!(store.report_excerpt(runner, cmd.id, oversized).is_err());
    let mut wrong = changed.clone();
    wrong.excerpt.revision = Revision(3);
    wrong.excerpt.session_id = agent_session_id(CommandId::new());
    assert!(store.report_excerpt(runner, cmd.id, wrong).is_err());
    assert_eq!(store.excerpt(cmd.id).unwrap(), Some(changed.excerpt));
}
