include!("tests/active_predecessor_is_not_failed_interrupted_or_given_another_prompt.rs");
include!("tests/slow_or_failed_mcp_registration_does_not_hold_continuation_delivery.rs");
include!("tests/reconcile_case_with_recovery.rs");
include!("tests/reject_old_opencode.rs");

#[test]
fn stateless_excerpt_only_advances_for_changed_native_content() {
    use super::capture::update_excerpt;
    use factory_core::{CommandId, ExcerptMessage, Revision, SessionExcerpt};
    let mut sample = SessionExcerpt {
        session_id: "session".into(),
        session_title: Some("title".into()),
        activity: None,
        revision: Revision(0),
        captured_unix_ms: 0,
        older_omitted: false,
        messages: vec![ExcerptMessage {
            id: "1".into(),
            kind: "assistant".into(),
            text: "partial".into(),
            truncated: false,
        }],
    };
    let mut state = None;
    update_excerpt(&mut state, sample.clone()).unwrap();
    let original = state.clone().unwrap();
    assert_eq!(original.revision, Revision(1));
    update_excerpt(&mut state, sample.clone()).unwrap();
    assert_eq!(state.as_ref(), Some(&original));
    let receipts = crate::archive::LiveReceipts::default();
    let id = CommandId::new();
    let digest = receipts.pending(id, 1, 1, &original).unwrap().unwrap();
    assert!(receipts.pending(id, 1, 1, &original).unwrap().is_some());
    receipts.confirm(id, 1, 1, digest);
    assert!(receipts.pending(id, 1, 1, &original).unwrap().is_none());
    sample.messages[0].text.push_str(" reply");
    update_excerpt(&mut state, sample.clone()).unwrap();
    assert_eq!(state.as_ref().unwrap().revision, Revision(2));
    sample.activity = Some("working".into());
    update_excerpt(&mut state, sample).unwrap();
    assert_eq!(state.unwrap().revision, Revision(3));
}
