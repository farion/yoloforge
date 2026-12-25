#[test]
fn stateless_runner_inbox_pages_only_new_work_not_already_accepted_commands() {
    let source=include_str!("../../../../../src/store/work.rs");
    let inbox=source.split("\n    pub(crate) fn pending_with_direct_support(").nth(1).unwrap()
        .split("pub fn acknowledge(").next().unwrap();
    assert!(inbox.contains("WHERE state='accepted' OR id IN ("));
    let pending=inbox.split("OR id IN (").nth(1).unwrap().split("LIMIT 16)").next().unwrap();
    assert!(pending.contains("WHERE state='pending'"));
    assert_eq!(inbox.matches("LIMIT 16").count(),1,
        "Sixteen historical accepted turns must not hide a new Review or Implementer");
    assert!(!inbox.contains("c.id LIMIT 16"));
    let validation=include_str!("../../../../../src/store/validation.rs");
    let controller=validation.split("fn controller(").nth(1).unwrap()
        .split("pub(super) fn retry(").next().unwrap();
    assert!(controller.contains("controller_lifecycle::runner_online(tx,source.runner_id)?"),
        "An offline implementation owner must not pin fresh Reviews to an unavailable Runner");
}
