#[cfg(test)]
#[test]
fn project_windows_replay_common_data_and_keep_broadcasts_after_a_peer_closes() {
    let first = Backend::new(egui::Context::default());
    let second = first.project_window(egui::Context::default(), ProjectId::new());
    let common = CommonReads::default();
    common.cached.lock().unwrap().clients = Some(Ok(Vec::new()));
    let (dirty, _) = tokio::sync::watch::channel(0);
    let a = common.subscribe(ReadSubscriber {
        sender: first.sender(), scope: first.desktop_scope.subscribe(), dirty: dirty.clone(),
    });
    let _b = common.subscribe(ReadSubscriber {
        sender: second.sender(), scope: second.desktop_scope.subscribe(), dirty,
    });
    assert!(matches!(first.rx.try_recv().unwrap().event, Event::Clients(Ok(_))));
    assert!(matches!(second.rx.try_recv().unwrap().event, Event::Clients(Ok(_))));
    let mut publisher = first.sender();
    publisher.local_readers = Some(common.subscribers.clone());
    drop(a);
    drop(first);
    publisher.send(Event::LocalSyncFailure(ProjectId::new(), "test failure".into()));
    assert!(matches!(second.rx.try_recv().unwrap().event,
        Event::LocalSyncFailure(_, error) if error == "test failure"));
    assert_eq!(common.subscribers.lock().unwrap().len(), 1);
}
