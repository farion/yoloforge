use super::*;
#[test]
fn inline_presence_matches_capture_including_invalid_payloads_and_depth_limit() {
    let file = serde_json::json!({"mime":"image/png","uri":"data:image/png;base64,eA=="});
    let mut deep = file.clone();
    for _ in 0..33 {
        deep = serde_json::json!([deep]);
    }
    for value in [
        file,
        serde_json::json!({"mime":"image/png","data":""}),
        serde_json::json!({"mime":"image/png","data":"invalid"}),
        serde_json::json!({"mime":"image/png","data":"x".repeat(ARCHIVE_FILE_LIMIT * 2)}),
        serde_json::json!({"mime":"image/png","uri":"https://example.test/image.png"}),
        serde_json::json!({"mime":"x".repeat(201),"data":"eA=="}),
        serde_json::json!({ARCHIVE_FILES_KEY:[{"mime":"image/png","data":"eA=="}]}),
        serde_json::json!({"content":[{"mime":"image/png","data":"eA=="}]}),
        serde_json::json!({"output":"![image](https://example.test/image.png)"}),
        deep,
    ] {
        assert_eq!(
            has_archive_inline_files(&value),
            !archive_inline_files(&value).is_empty()
        );
    }
}

#[test]
fn file_digest_is_required_and_corruption_never_exports() {
    let mut file = ArchiveFile::captured(
        "file:///work/a.pdf".into(),
        "a.pdf".into(),
        "application/pdf".into(),
        b"\0\xffPDF",
    )
    .unwrap();
    assert_eq!(file.bytes().unwrap().unwrap(), b"\0\xffPDF");
    file.sha256 = Some("a".repeat(64));
    assert!(file.bytes().is_err());
}
#[test]
fn inline_file_content_is_decoded_but_never_recurses_into_snapshot_metadata() {
    let value = serde_json::json!({"content":[{"type":"file","uri":"data:application/pdf;base64,AP9QREY=","mime":"application/pdf","name":"proof.pdf"}]});
    let files = archive_inline_files(&value);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].bytes().unwrap().unwrap(), b"\0\xffPDF");
    assert!(archive_file_references(&value).is_empty());
    let value = serde_json::json!({ARCHIVE_FILES_KEY:files});
    assert!(archive_inline_files(&value).is_empty());
}
