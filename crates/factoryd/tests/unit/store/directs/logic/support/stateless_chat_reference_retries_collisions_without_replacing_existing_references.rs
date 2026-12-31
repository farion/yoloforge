#[test]
fn stateless_chat_reference_retries_collisions_without_replacing_existing_references() {
    let id = "12345678-1234-4234-8234-123456789abc".parse().unwrap();
    let retry = "abcdef12-1234-4234-8234-123456789abc".parse().unwrap();
    let mut reserved =
        std::collections::BTreeSet::from(["DEMO-123456".to_owned(), "YOLO-123456".to_owned()]);
    let reference = chat_reference("DEMO", id, std::iter::once(retry), |reference| {
        Ok::<_, ()>(reserved.insert(reference.to_owned()))
    })
    .unwrap();
    assert_eq!(reference.as_deref(), Some("DEMO-abcdef"));
    assert_eq!(reserved.len(), 3);
    assert!(reserved.contains("DEMO-123456"));
    assert!(reserved.contains("YOLO-123456"));
}
