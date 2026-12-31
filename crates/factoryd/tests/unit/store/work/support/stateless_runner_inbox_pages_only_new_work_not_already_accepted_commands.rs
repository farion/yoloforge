#[test]
fn stateless_runner_inbox_pages_only_new_work_not_already_accepted_commands() {
    // SQL defines the pagination boundary; accepted commands must remain outside it.
    let inbox = RUNNER_INBOX;
    assert!(inbox.contains("WHERE state='accepted' OR id IN ("));
    let pending = inbox
        .split("OR id IN (")
        .nth(1)
        .unwrap()
        .split("LIMIT 16)")
        .next()
        .unwrap();
    assert!(pending.contains("WHERE state='pending'"));
    assert_eq!(
        inbox.matches("LIMIT 16").count(),
        1,
        "Sixteen historical accepted turns must not hide a new Review or Implementer"
    );
    assert!(!inbox.contains("c.id LIMIT 16"));
}
