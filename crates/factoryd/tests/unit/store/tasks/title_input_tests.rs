use super::*;

#[test]
fn stateless_new_intent_submission_starts_in_draft_or_backlog() {
    assert_eq!(submission_state(true).0, TicketState::Draft);
    assert_eq!(submission_state(false).0, TicketState::Backlog);
}

#[test]
fn title_input_ignores_outer_whitespace_but_detects_attachment_and_text_changes() {
    let files = [PromptFile::from_bytes("notes.txt".into(), b"original").unwrap()];
    let changed = [PromptFile::from_bytes("notes.txt".into(), b"replacement").unwrap()];
    let original = (Some("Fix search\nMore details"), &[][..], &files[..]);
    assert!(same_title_input(
        original,
        (Some("\n Fix search\nMore details \t"), &[], &files)
    ));
    assert!(!same_title_input(original, (Some("Fix sync"), &[], &files)));
    assert!(!same_title_input(original, (original.0, &[], &changed)));
    assert!(!same_title_input(original, (original.0, &[], &[])));
}
