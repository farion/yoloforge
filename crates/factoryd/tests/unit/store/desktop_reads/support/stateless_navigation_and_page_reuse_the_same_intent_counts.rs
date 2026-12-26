#[test]
fn stateless_navigation_and_page_reuse_the_same_intent_counts() {
    let source=concat!(
        include_str!("../../../../../src/store/desktop_reads.rs"),
        include_str!("../../../../../src/store/desktop_reads/contexts.rs"),
        include_str!("../../../../../src/store/desktop_reads/counts.rs"),
    ).split("fn intent_counts(").next().unwrap();
    assert!(source.contains("let counts=intent_counts(db,project)?"));
    assert!(source.contains("navigation_counts(db,&counts,"));
    assert!(source.contains("value.aggregates.counts.get(&project)"));
    assert_eq!(source.matches("value.project_id==project").count(),2,
        "Reuse counts only for their own project on both list and context paths");
    let navigation=include_str!("../../../../../src/store/desktop_reads/counts.rs").split("fn navigation_counts(").nth(1).unwrap()
        .split("fn working_directs").next().unwrap();
    assert!(!navigation.contains("BUCKET_SQL"));
    assert!(navigation.contains("intents:counts.active,drafts:counts.draft"));
}
