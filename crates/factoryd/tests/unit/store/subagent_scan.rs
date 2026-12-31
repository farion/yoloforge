use super::*;

#[test]
fn stateless_completed_subagent_can_resume_without_losing_its_archived_prefix() {
    // YOLO-739: scans had completed at 93/275 messages before both agents resumed.
    for (prefix, total) in [(93, 152), (275, 283)] {
        let mut scan = Scan::new(true, false).unwrap();
        let mut archived = vec!["original"; prefix];
        for hash in &archived {
            assert_eq!(
                scan.message(Some(Some(hash)), hash).unwrap(),
                MessageWrite::Replay
            );
        }
        assert!(
            scan.verified,
            "An identical replay does not invalidate its receipt"
        );
        for _ in prefix..total {
            assert_eq!(
                scan.message(None, "additional").unwrap(),
                MessageWrite::Insert
            );
            assert!(
                !scan.verified,
                "A completed prefix is no longer a verified full scan"
            );
            archived.push("additional");
        }
        assert_eq!(&archived[..prefix], vec!["original"; prefix]);
        scan.finish(archived.len() as u64, total as u64, true)
            .unwrap();
        assert!(scan.verified);
        let mut verification = Scan::new(scan.verified, true).unwrap();
        for hash in &archived {
            assert_eq!(
                verification.message(Some(Some(hash)), hash).unwrap(),
                MessageWrite::Replay
            );
        }
        verification
            .finish(total as u64, total as u64, true)
            .unwrap();
    }
}

#[test]
fn stateless_partial_resumed_scan_survives_retry_and_requires_a_new_completion_receipt() {
    let mut first_page = Scan::new(true, false).unwrap();
    assert_eq!(
        first_page.message(None, "new").unwrap(),
        MessageWrite::Insert
    );
    // Persisted verified_scan=false is the only state needed after restart.
    assert!(Scan::new(first_page.verified, true).is_err());
    let mut retry = Scan::new(first_page.verified, false).unwrap();
    assert_eq!(
        retry.message(Some(Some("new")), "new").unwrap(),
        MessageWrite::Replay
    );
    assert!(!retry.verified);
    retry.finish(94, 94, false).unwrap();
    assert!(
        !retry.verified,
        "Pending attachments cannot authorize deletion"
    );
    retry.finish(94, 94, true).unwrap();
    assert!(Scan::new(retry.verified, true).is_ok());
}

#[test]
fn stateless_deletion_verification_never_accepts_new_changed_or_missing_messages() {
    let mut scan = Scan::new(true, true).unwrap();
    assert!(scan.message(None, "new").is_err());
    assert!(scan.message(Some(Some("old")), "changed").is_err());
    assert!(scan.message(Some(None), "unverified").is_err());
    assert!(scan.finish(94, 93, true).is_err());
    assert!(scan.finish(94, 94, false).is_err());
    assert_eq!(
        scan.message(Some(Some("old")), "old").unwrap(),
        MessageWrite::Replay
    );
    scan.finish(94, 94, true).unwrap();
}

#[test]
fn stateless_normal_scans_preserve_native_fingerprints_and_legacy_content_checks() {
    let mut scan = Scan::new(false, false).unwrap();
    assert_eq!(
        scan.message(Some(None), "original").unwrap(),
        MessageWrite::AttachNative
    );
    assert!(scan.message(Some(Some("original")), "different").is_err());
}

#[test]
fn stateless_empty_and_unchanged_completed_scans_are_idempotent() {
    let mut empty = Scan::new(false, false).unwrap();
    empty.finish(0, 0, true).unwrap();
    assert!(empty.verified);
    for _ in 0..3 {
        let mut replay = Scan::new(empty.verified, false).unwrap();
        replay.finish(0, 0, true).unwrap();
        assert!(replay.verified);
        Scan::new(replay.verified, true)
            .unwrap()
            .finish(0, 0, true)
            .unwrap();
    }
}

#[test]
fn stateless_scan_invalidates_only_stale_receipts_and_writes_final_state_once() {
    let mut scan = Scan::new(true, false).unwrap();
    assert_eq!(scan.receipt(true, false), Receipt::Keep);
    scan.message(None, "new").unwrap();
    assert_eq!(scan.receipt(true, false), Receipt::Invalidate);
    assert_eq!(scan.receipt(false, false), Receipt::Keep);
    scan.finish(2, 2, false).unwrap();
    assert_eq!(scan.receipt(true, true), Receipt::Complete(false));
    scan.finish(2, 2, true).unwrap();
    assert_eq!(scan.receipt(true, true), Receipt::Complete(true));
    let check = Scan::new(true, true).unwrap();
    assert_eq!(check.receipt(true, true), Receipt::Keep);
}
