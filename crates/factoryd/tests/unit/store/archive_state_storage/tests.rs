use super::*;

#[test]
fn stateless_archive_state_decoders_reject_unknown_fields_and_avoid_json_columns() {
    let status=ArchiveStatus {session_id:"session".into(),revision:u64::MAX,captured_unix_ms:u64::MAX,final_scan_complete:true};
    assert_eq!(legacy_status(&serde_json::to_string(&status).unwrap()).unwrap(),status);
    let mut bad=serde_json::to_value(&status).unwrap();
    bad["extra"]=serde_json::json!(1);
    assert!(legacy_status(&bad.to_string()).is_err());

    let blob=ArchiveBlob {sha256:"a".repeat(64),bytes:u64::MAX,uri:"file:///tmp/x".into(),
        name:"x.bin".into(),mime:"application/octet-stream".into(),message_id:"msg".into(),
        source_revision:u64::MAX,captured_unix_ms:u64::MAX};
    assert_eq!(legacy_blob(&serde_json::to_string(&blob).unwrap()).unwrap(),blob);
    let mut bad=serde_json::to_value(&blob).unwrap();
    bad["extra"]=serde_json::json!(1);
    assert!(legacy_blob(&bad.to_string()).is_err());
    assert!(!BLOB_COLUMNS.contains("json"));
}
