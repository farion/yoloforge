//! Run explicitly against a disposable migrated copy, never the live database.
use factoryd::store::Store;

#[test]
#[ignore = "requires an isolated migrated copy and explicit FACTORY_VERIFY_IMPORTED_STORE=1"]
fn migrated_store_opens_and_serves_snapshot_and_history() {
    assert_eq!(std::env::var("FACTORY_VERIFY_IMPORTED_STORE").as_deref(), Ok("1"));
    let state = tempfile::tempdir().unwrap();
    let store = Store::open(&state.path().join("factory")).unwrap();
    let snapshot = store.snapshot().unwrap();
    assert!(!snapshot.projects.is_empty());
    assert!(!snapshot.tickets.is_empty());
    let events = store.events(0, 200).unwrap();
    assert!(!events.events.is_empty());
    assert!(events.events.windows(2).all(|pair| pair[0].sequence < pair[1].sequence));
    assert!(snapshot.cursor >= events.events.last().unwrap().sequence);
    for project in &snapshot.projects {
        store.project_models(project.id).unwrap();
        store.knowledge(project.id).unwrap();
    }
}
