use super::*;

#[test]
fn attachment_limits_apply_independently_in_document_order() {
    let mut parts = vec![
        serde_json::json!({ARCHIVE_FILES_KEY:[{"uri":"ignored","data":"AA==","mime":"text/plain"}]}),
        serde_json::json!({"uri":"file:0","mime":"text/plain","name":"first"}),
        serde_json::json!({"uri":"file:0","mime":"text/plain","name":"duplicate"}),
        serde_json::json!({"mime":"image/png","data":"invalid"}),
    ];
    for i in 1..=17 {
        parts.push(serde_json::json!({"children":[
            {"uri":format!("file:{i}"),"mime":"text/plain"},
            {"uri":"data:image/png;base64,eA==","mime":"image/png","name":format!("{i}.png")}
        ]}));
    }
    let document = serde_json::Value::Array(parts);
    let references = archive_file_references(&document);
    assert_eq!(references.len(), 16);
    assert_eq!(references[0].1, "first");
    assert_eq!(references[15].0, "file:15");
    assert_eq!(references[15].1, "attachment.bin");
    let files = archive_inline_files(&document);
    assert_eq!(files.len(), 16);
    assert_eq!(files[0].status, "invalid_inline_data_or_over_limit");
    assert_eq!(files[15].name, "15.png");
    assert_eq!(files[15].bytes().unwrap().unwrap(), b"x");
}

#[test]
fn attachment_depth_includes_level_32_and_excludes_deeper_data() {
    let mut value = serde_json::json!({"uri":"file:proof","mime":"text/plain","data":"eA=="});
    for _ in 0..32 {
        value = serde_json::Value::Array(vec![value]);
    }
    assert!(has_archive_inline_files(&value));
    assert_eq!(archive_inline_files(&value).len(), 1);
    assert_eq!(archive_file_references(&value).len(), 1);
    let deeper = serde_json::Value::Array(vec![value]);
    assert!(!has_archive_inline_files(&deeper));
    assert!(archive_inline_files(&deeper).is_empty());
    assert!(archive_file_references(&deeper).is_empty());
}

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
