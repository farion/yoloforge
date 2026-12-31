#[test]
fn stateless_navigation_and_page_reuse_the_same_intent_counts() {
    let mut snapshot = crate::store::desktop_observations::Aggregates::default();
    let project = ProjectId::new();
    let other = ProjectId::new();
    let counts = IntentCounts {
        project_id: project,
        active: 5,
        draft: 3,
        archive: 18,
        version: 42,
    };
    snapshot.counts.insert(project, counts.clone());
    assert_eq!(snapshot.intent_counts(project), Some(counts.clone()));
    assert!(snapshot.intent_counts(other).is_none());
    snapshot.counts.insert(other, counts);
    assert!(snapshot.intent_counts(other).is_none());
}
