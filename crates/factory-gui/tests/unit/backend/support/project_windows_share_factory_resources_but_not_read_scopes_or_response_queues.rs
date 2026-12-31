#[cfg(test)]
#[test]
fn project_windows_share_factory_resources_but_not_read_scopes_or_response_queues() {
    let mut first = Backend::new(egui::Context::default());
    first.use_manual_snapshots_for_test();
    first
        .connect("http://127.0.0.1:1", &"t".repeat(32))
        .unwrap();
    let project = ProjectId::new();
    let mut second = first.project_window(egui::Context::default(), project);
    assert!(std::sync::Arc::ptr_eq(&first.runtime, &second.runtime));
    assert!(std::rc::Rc::ptr_eq(&first.shared, &second.shared));
    assert_eq!(first.desktop_id, second.desktop_id);
    assert!(first.storage_tx.same_channel(&second.storage_tx));
    assert_eq!(first.desktop_scope.borrow().project, None);
    assert_eq!(second.desktop_scope.borrow().project, Some(project));
    second.emit_for_test(Event::Saved(Ok("second".into())));
    assert!(first.rx.try_recv().is_err());
    assert!(matches!(
        second.rx.try_recv().unwrap().event,
        Event::Saved(Ok(_))
    ));
    drop(first);
    assert!(
        second.is_connected(),
        "closing the first window must not disconnect peers"
    );
    let mut third = second.project_window(egui::Context::default(), ProjectId::new());
    second.disconnect();
    let generation = third.generation;
    assert!(third.sync_connection());
    assert!(!third.is_connected());
    assert!(third.generation > generation);
    assert!(!third.sync_connection());
    let (tx, rx) = mpsc::channel();
    second.runtime.spawn(async move {
        tx.send(72).unwrap();
    });
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), 72);
}
