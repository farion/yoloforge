use super::*;
#[test]
fn large_and_explicit_external_sources_are_spooled_without_following_escapes() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let destination = tempfile::tempdir().unwrap();
    let path = outside.path().join("large.bin");
    let bytes = vec![0x7f; 5 * 1024 * 1024 + 3];
    std::fs::write(&path, &bytes).unwrap();
    let link = root.path().join("escape");
    crate::test_symlink_file(&path, &link).unwrap();
    let uri = reqwest::Url::from_file_path(&link).unwrap().to_string();
    assert!(spool(
        &uri,
        &[root.path().into()],
        destination.path(),
        ARCHIVE_BLOB_LIMIT
    )
    .is_err());
    let (hash, size, stored) = spool(
        &uri,
        &[outside.path().canonicalize().unwrap()],
        destination.path(),
        ARCHIVE_BLOB_LIMIT,
    )
    .unwrap();
    assert_eq!(size, bytes.len() as u64);
    assert_eq!(hash, format!("{:x}", Sha256::digest(&bytes)));
    assert_eq!(std::fs::read(&stored).unwrap(), bytes);
    assert!(spool(
        &uri,
        &[outside.path().canonicalize().unwrap()],
        destination.path(),
        4 * 1024 * 1024
    )
    .is_err());
    assert!(spool(
        "http://127.0.0.1/private",
        &[root.path().into()],
        destination.path(),
        ARCHIVE_BLOB_LIMIT
    )
    .is_err());
    std::fs::remove_file(path).unwrap();
    assert_eq!(std::fs::read(stored).unwrap(), bytes);
}
