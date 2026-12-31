#[test]
fn native_file_write_delivers_a_change_without_a_poll_tick() {
    let temp = tempfile::tempdir().unwrap();
    let (send, receive) = std::sync::mpsc::channel();
    let mut watcher = FileChanges::new(move || {
        let _ = send.send(());
    })
    .unwrap();
    watcher
        .update(vec![temp.path().canonicalize().unwrap()])
        .unwrap();
    std::fs::write(temp.path().join("changed"), "user edit").unwrap();
    receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
}

#[test]
fn existing_file_watch_survives_consumption_and_recreation_without_watching_siblings() {
    let temp = tempfile::tempdir().unwrap();
    let request = temp.path().join("render-profile.request");
    std::fs::write(&request, []).unwrap();
    let (send, receive) = std::sync::mpsc::channel();
    let mut watcher = FileChanges::new(move || {
        let _ = send.send(());
    })
    .unwrap();
    watcher.update(vec![request.clone()]).unwrap();
    assert_eq!(
        watcher.watched.get(temp.path()),
        Some(&RecursiveMode::NonRecursive)
    );
    std::fs::remove_file(&request).unwrap();
    receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    std::fs::write(&request, []).unwrap();
    receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    assert!(relevant(
        &notify::Event::new(notify::EventKind::Create(notify::event::CreateKind::File))
            .add_path(request),
        &watcher.requested.lock().unwrap()
    ));
    assert!(!relevant(
        &notify::Event::new(notify::EventKind::Create(notify::event::CreateKind::File))
            .add_path(temp.path().join("render-profile-result.jsonl")),
        &watcher.requested.lock().unwrap()
    ));
}
