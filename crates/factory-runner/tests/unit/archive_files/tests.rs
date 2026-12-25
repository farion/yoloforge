use super::*;
#[test]
fn file_snapshots_preserve_raw_messages_and_never_follow_outside_workspace() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let path = root.path().join("result.bin");
    std::fs::write(&path, b"\0\xffbinary").unwrap();
    let secret = outside.path().join("private");
    std::fs::write(&secret, b"private data").unwrap();
    let link = root.path().join("escape");
    crate::test_symlink_file(&secret, &link).unwrap();
    let uri = reqwest::Url::from_file_path(&path).unwrap().to_string();
    let escape = reqwest::Url::from_file_path(&link).unwrap().to_string();
    let raw = serde_json::json!({"id":"msg_binary","content":[{"type":"file","uri":uri,"mime":"application/octet-stream"},{"type":"file","uri":escape,"mime":"text/plain"},{"type":"file","uri":"http://127.0.0.1/private","mime":"text/plain"}]});
    let mut messages = vec![raw.clone()];
    capture(&mut messages, root.path().to_str().unwrap()).unwrap();
    let files: Vec<ArchiveFile> =
        serde_json::from_value(messages[0][ARCHIVE_FILES_KEY].clone()).unwrap();
    assert_eq!(files.len(), 3);
    assert_eq!(files[0].bytes().unwrap().unwrap(), b"\0\xffbinary");
    assert!(files[1].bytes().unwrap().is_none());
    assert!(files[2].bytes().unwrap().is_none());
    messages[0]
        .as_object_mut()
        .unwrap()
        .remove(ARCHIVE_FILES_KEY);
    assert_eq!(messages[0], raw);
    std::fs::remove_file(path).unwrap();
    assert_eq!(files[0].bytes().unwrap().unwrap(), b"\0\xffbinary");
}
