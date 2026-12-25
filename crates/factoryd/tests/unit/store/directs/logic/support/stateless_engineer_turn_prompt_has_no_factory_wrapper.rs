#[test]
fn stateless_engineer_turn_prompt_has_no_factory_wrapper() {
    for prompt in ["Configure releases", "  Weiter\nmit Validate.  ", "Factory context is my own text"] {
        assert_eq!(turn_prompt(prompt),prompt);
    }
    assert_eq!(turn_prompt(""),factory_core::embedded_prompt!("shared/direct-attachments.md"));
    let source=include_str!("../../../../../../src/store/directs.rs");
    let enqueue=source.split("fn enqueue_turn(").nth(1).unwrap()
        .split("pub(super) fn advance_queued").next().unwrap();
    assert!(enqueue.contains("logic::turn_prompt(&user_prompt)"));
    for removed in ["AGENT_INSTRUCTIONS", "Factory context", "User request:", "select_tickets_without_blobs"] {
        assert!(!enqueue.contains(removed),"{removed} must not be sent on any turn");
    }
}
