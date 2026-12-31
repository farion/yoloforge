#[test]
fn stateless_resume_does_not_inject_legacy_checkpoint_notes() {
    assert_eq!(
        prompt_metadata(r#"{"branch":"main","knowledge":"private note"}"#).unwrap(),
        r#"{"branch":"main"}"#
    );
}
