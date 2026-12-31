#[test]
fn stateless_engineer_turn_prompt_has_no_factory_wrapper() {
    for prompt in [
        "Configure releases",
        "  Weiter\nmit Validate.  ",
        "Factory context is my own text",
    ] {
        assert_eq!(turn_prompt(prompt.to_owned()), (prompt.to_owned(), None));
    }
    assert_eq!(
        turn_prompt(String::new()),
        (
            factory_core::embedded_prompt!("shared/direct-attachments.md").into(),
            Some(String::new())
        )
    );
}
