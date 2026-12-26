use super::*;
#[test]
fn stateless_root_question_refresh_never_settles_a_waiting_child() {
    assert!(snapshot_covers_session(false,"ses_main","ses_main"));
    assert!(!snapshot_covers_session(false,"ses_main","ses_child"));
    assert!(snapshot_covers_session(true,"ses_main","ses_child"));
}
