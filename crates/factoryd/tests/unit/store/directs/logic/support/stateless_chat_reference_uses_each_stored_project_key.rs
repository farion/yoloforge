#[test]
fn stateless_chat_reference_uses_each_stored_project_key() {
    let id = "12345678-1234-4234-8234-123456789abc".parse().unwrap();
    for key in ["DEMO", "OTHER2"] {
        let reference = chat_reference(key, id, std::iter::empty(), |_| Ok::<_, ()>(true)).unwrap();
        assert_eq!(reference, Some(format!("{key}-123456")));
    }
}
