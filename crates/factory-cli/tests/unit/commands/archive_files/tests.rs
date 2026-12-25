use super::*;
#[test]
fn export_deduplicates_hashes_and_never_uses_untrusted_filenames() {
    let root = tempfile::tempdir().unwrap();
    let dest = root.path().join("files");
    let mut export = Export::new(&dest).unwrap();
    let file = ArchiveFile::captured(
        "file:///work/file".into(),
        "../../escape".into(),
        "application/octet-stream".into(),
        b"\0binary",
    )
    .unwrap();
    let message = serde_json::json!({"id":"msg_test",ARCHIVE_FILES_KEY:[file.clone()]});
    let entry = ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message,
    };
    export.entry(&entry).unwrap();
    export.entry(&entry).unwrap();
    export.finish().unwrap();
    assert_eq!(export.count, 1);
    assert_eq!(
        std::fs::read(dest.join(file.sha256.unwrap())).unwrap(),
        b"\0binary"
    );
    assert!(!root.path().join("escape").exists());
    assert!(Export::new(&dest).is_err());
}
