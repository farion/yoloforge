use super::*;

#[test]
fn removes_only_typed_bytes_and_keeps_audit_and_plain_text() {
    let payload = STANDARD.encode(b"private original");
    let mut value = json!({
        "text": format!("ordinary text with {payload}"),
        "files":[{"name":"clip.mkv","mime":"video/x-matroska","data":payload}],
        "images":[{"name":"shot.png","mime":"image/png","data":payload}],
        "parts":[{"uri":format!("data:application/pdf;base64,{payload}"),"name":"doc.pdf"}],
        "__yoloforge_files_v1":[{"name":"saved","mime":"application/octet-stream","data":payload,"status":"captured"}],
    });
    assert_eq!(redact_input_attachments(&mut value), 4);
    assert_eq!(value["files"], json!([]));
    assert_eq!(value[DELETED_INPUTS_KEY].as_array().unwrap().len(), 2);
    assert!(value["text"].as_str().unwrap().contains(&payload));
    assert_eq!(value["__yoloforge_files_v1"][0]["data"], Value::Null);
    assert!(value["parts"][0]["uri"]
        .as_str()
        .unwrap()
        .starts_with("factory-deleted:"));
    let once = value.clone();
    assert_eq!(redact_input_attachments(&mut value), 0);
    assert_eq!(value, once);
}
