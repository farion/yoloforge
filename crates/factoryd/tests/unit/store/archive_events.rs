use super::*;

#[test]
fn stateless_runner_archive_batches_advance_without_skipping_large_messages() {
    let mib = 1024 * 1024;
    assert_eq!(archive_prefix(std::iter::empty()), 0);
    assert_eq!(archive_prefix(std::iter::repeat(100)), 128);
    let mut remaining = &[mib / 2, mib / 2, 1, 2 * mib, 20, 30][..];
    for expected in [2, 1, 1, 2] {
        let n = archive_prefix(remaining.iter().copied());
        assert_eq!(n, expected);
        remaining = &remaining[n..];
    }
    assert!(remaining.is_empty());
}

#[test]
fn stateless_subagent_completion_notifies_once_and_unchanged_replays_do_not() {
    for _ in 0..100 {
        assert!(visible_subagent_change(false, false, true));
    }
    assert!(
        visible_subagent_change(false, true, false),
        "An empty completed child is visible too"
    );
    for _ in 0..100 {
        assert!(!visible_subagent_change(true, true, false));
    }
    assert!(
        visible_subagent_change(true, true, true),
        "Revised completed history refreshes an open window"
    );
    assert!(
        visible_subagent_change(true, false, true),
        "Already-visible history remains visible while revised pages arrive"
    );
}

#[test]
fn stateless_archive_revision_publishes_changes_and_empty_final_scans() {
    let mut status = ArchiveStatus {
        session_id: "session".into(),
        revision: 7,
        captured_unix_ms: 10,
        final_scan_complete: false,
    };
    assert_eq!(archive_notification(&status, false), None);
    assert_eq!(archive_notification(&status, true), Some(Revision(7)));
    status.revision = 8;
    status.final_scan_complete = true;
    assert_eq!(archive_notification(&status, false), Some(Revision(8)));
}
#[test]
fn stateless_archive_outbox_resumes_after_receipt_loss_without_renumbering_history() {
    assert!(archive_revision_allowed(None, 906, Some(597)));
    assert!(archive_revision_allowed(None, 7041, Some(6820)));
    assert!(!archive_revision_allowed(None, 597, Some(597)));
    assert!(!archive_revision_allowed(None, 596, Some(597)));
    assert!(!archive_revision_allowed(None, 1, Some(597)));
    assert!(!archive_revision_allowed(None, 906, None));
    assert!(archive_revision_allowed(None, 1, None));

    let mut previous = ArchiveStatus {
        session_id: "session".into(),
        revision: 906,
        captured_unix_ms: 1,
        final_scan_complete: false,
    };
    assert!(archive_revision_allowed(Some(&previous), 907, None));
    assert!(!archive_revision_allowed(Some(&previous), 906, Some(597)));
    assert!(!archive_revision_allowed(Some(&previous), 908, Some(597)));
    previous.final_scan_complete = true;
    assert!(!archive_revision_allowed(Some(&previous), 907, Some(597)));
    previous.revision = u64::MAX;
    assert!(!archive_revision_allowed(Some(&previous), 0, None));
}
