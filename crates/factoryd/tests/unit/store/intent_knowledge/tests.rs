use super::*;

#[test]
fn stateless_knowledge_default_only_applies_to_new_submissions() {
    assert_eq!(submission_setting(true, None), Some(true));
    assert_eq!(submission_setting(true, Some(false)), Some(false));
    assert_eq!(submission_setting(false, None), None);
    assert_eq!(submission_setting(false, Some(false)), Some(false));
}

#[test]
fn stateless_knowledge_scope_rejects_disabled_foreign_and_shared_intents() {
    let scope = || Scope {
        project: "p".into(),
        ticket: Some("i".into()),
        branch: Some("exact".into()),
    };
    assert_eq!(
        authorized_scope(vec![(scope(), true, true, true)]),
        Some(scope())
    );
    assert_eq!(authorized_scope(vec![(scope(), false, true, true)]), None);
    assert_eq!(authorized_scope(vec![(scope(), true, false, true)]), None);
    assert_eq!(authorized_scope(vec![(scope(), true, true, false)]), None);
    assert_eq!(
        authorized_scope(vec![
            (scope(), true, true, true),
            (scope(), true, true, true)
        ]),
        None
    );
    let direct = Scope {
        ticket: None,
        ..scope()
    };
    assert_eq!(
        authorized_scope(vec![(direct, false, true, true)]),
        Some(Scope {
            ticket: None,
            ..scope()
        })
    );
}

#[test]
fn stateless_knowledge_budget_counts_escaped_and_multibyte_json() {
    let notes = |content: String| {
        (0..20)
            .map(|_| KnowledgeNote {
                id: KnowledgeId::new(),
                project_id: ProjectId::new(),
                ticket_id: None,
                branch: None,
                title: "title".into(),
                content: content.clone(),
                source: "source".into(),
                source_command: None,
                revision: Revision(1),
                priority: 1,
                retired: false,
                supersedes: None,
                superseded_by: None,
                created_unix_ms: 0,
            })
            .collect()
    };
    assert_eq!(budget(notes("short".into())).len(), MAX_RESULTS);
    let result = budget(notes("🌿\n\"\\".repeat(2000)));
    assert!(serde_json::to_vec(&result).unwrap().len() <= MAX_BYTES);
    assert!(result[0].truncated);
    assert_eq!(result[0].source, "source");
}
