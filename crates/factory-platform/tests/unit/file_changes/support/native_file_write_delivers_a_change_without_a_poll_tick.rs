#[test]
fn native_file_write_delivers_a_change_without_a_poll_tick() {
    let temp=tempfile::tempdir().unwrap();
    let (send,receive)=std::sync::mpsc::channel();
    let mut watcher=FileChanges::new(move || { let _=send.send(()); }).unwrap();
    watcher.update(vec![temp.path().canonicalize().unwrap()]).unwrap();
    std::fs::write(temp.path().join("changed"),"user edit").unwrap();
    receive.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
}
