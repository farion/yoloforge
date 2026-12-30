use super::*;

#[test]
fn stateless_empty_question_sync_uses_ownership_without_loading_attachments() {
    let source=include_str!("../../../src/store/questions.rs");
    let refresh=source.split_once("pub fn sync_runner_questions(").unwrap().1;
    let (before,after)=refresh.split_once("for external in &body.questions").unwrap();
    assert!(before.contains("work::command_access("));
    assert!(!before.contains("work::command("));
    assert!(!before.contains("command_storage::load("));
    assert!(after.contains("execution.insert(super::command_storage::load("));
    assert!(after.contains("snapshot_covers_session("));
}
#[test]
fn stateless_root_question_refresh_never_settles_a_waiting_child() {
    assert!(snapshot_covers_session(false,"ses_main","ses_main"));
    assert!(!snapshot_covers_session(false,"ses_main","ses_child"));
    assert!(snapshot_covers_session(true,"ses_main","ses_child"));
}
