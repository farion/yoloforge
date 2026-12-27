use super::*;
use serde_json::json;

#[test]
fn stateless_archive_stream_reuses_native_bodies_and_positions_without_follow_up_reads() {
    let native=json!({"id":"answer","type":"assistant","content":[
        {"type":"text","text":"H ✓"},{"type":"custom","original":{"preserve":true}}]});
    let status=ArchiveStatus {session_id:"session".into(),revision:2,captured_unix_ms:3,final_scan_complete:true};
    let page=stream_window(1,vec![(10,1,1,4,Some(7),Some(false),1,Some(12))],
        BTreeMap::from([(10,native.clone())]),Some(status.clone())).unwrap();
    assert_eq!(page.entries[0].message,native);
    assert_eq!(page.positions[&10],factory_core::conversation_order::position(1,7,false).unwrap());
    assert_eq!(page.next_after,12);
    assert!(page.status.is_none(),"A later final scan must not close an earlier replay frame");
    let final_page=stream_window(2,vec![],BTreeMap::new(),Some(status)).unwrap();
    assert!(final_page.status.unwrap().final_scan_complete);
    assert!(!final_page.more_newer);
    assert!(final_page.next_before.is_none());
}

#[test]
fn stateless_archive_stream_event_persists_only_the_existing_revision_reference() {
    let source=include_str!("../../../src/store/archive.rs");
    let save=source.find("save_status(&tx, id, &fingerprint, &status)").unwrap();
    let publish=source.find("event(&tx, \"archive.updated\"").unwrap();
    let commit=source[publish..].find("tx.commit()").unwrap()+publish;
    assert!(save<publish && publish<commit,"Content and its notification commit atomically");
}
