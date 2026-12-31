//! Run explicitly against a disposable migrated copy, never the live database.
use factoryd::store::Store;

#[test]
#[ignore = "requires an isolated migrated copy and explicit FACTORY_VERIFY_IMPORTED_STORE=1"]
fn migrated_store_opens_and_serves_snapshot_and_history() {
    assert_eq!(
        std::env::var("FACTORY_VERIFY_IMPORTED_STORE").as_deref(),
        Ok("1")
    );
    let state = tempfile::tempdir().unwrap();
    let store = Store::open(&state.path().join("factory")).unwrap();
    let started = std::time::Instant::now();
    let snapshot = store.snapshot().unwrap();
    eprintln!("Imported full snapshot: {:?}", started.elapsed());
    let started = std::time::Instant::now();
    let desktop = store.desktop_snapshot().unwrap();
    eprintln!("Imported desktop snapshot: {:?}", started.elapsed());
    assert_eq!(snapshot.tickets, desktop.tickets);
    assert_eq!(snapshot.projects, desktop.projects);
    assert_eq!(snapshot.cursor, desktop.cursor);
    for runner in snapshot
        .commands
        .iter()
        .map(|c| c.runner_id)
        .collect::<std::collections::BTreeSet<_>>()
    {
        let started = std::time::Instant::now();
        let (projects, streams, commands) = store.runner_snapshot(runner).unwrap();
        eprintln!("Imported runner snapshot: {:?}", started.elapsed());
        let expected_streams: Vec<_> = snapshot
            .streams
            .iter()
            .filter(|s| s.runner_id == runner)
            .cloned()
            .collect();
        let expected_projects: Vec<_> = snapshot
            .projects
            .iter()
            .filter(|p| {
                expected_streams.iter().any(|s| s.project_id == p.id)
                    || p.runner_bindings.contains_key(&runner)
                    || p.setup.as_ref().is_some_and(|s| s.runner_id == runner)
            })
            .cloned()
            .collect();
        assert_eq!(projects, expected_projects);
        assert_eq!(streams, expected_streams);
        assert_eq!(
            commands,
            snapshot
                .commands
                .iter()
                .filter(|c| c.runner_id == runner)
                .cloned()
                .collect::<Vec<_>>()
        );
    }
    assert!(!snapshot.projects.is_empty());
    assert!(!snapshot.tickets.is_empty());
    let events = store.events(0, 200).unwrap();
    assert!(!events.events.is_empty());
    assert!(events
        .events
        .windows(2)
        .all(|pair| pair[0].sequence < pair[1].sequence));
    assert!(snapshot.cursor >= events.events.last().unwrap().sequence);
    for project in &snapshot.projects {
        store.project_models(project.id).unwrap();
        store.knowledge(project.id).unwrap();
    }
}
