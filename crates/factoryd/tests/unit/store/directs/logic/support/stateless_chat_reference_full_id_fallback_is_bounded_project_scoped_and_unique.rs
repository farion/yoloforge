#[test]
fn stateless_chat_reference_full_id_fallback_is_bounded_project_scoped_and_unique() {
    let first = "12345678-1234-4234-8234-123456789abc".parse().unwrap();
    let second = "12345678-1234-4234-8234-123456789def".parse().unwrap();
    let mut reserved =
        std::collections::BTreeSet::from(["DEMO-123456".to_owned(), "OTHER2-123456".to_owned()]);
    for key in ["DEMO", "OTHER2"] {
        for id in [first, second] {
            let mut attempts = 0;
            let reference = chat_reference(key, id, std::iter::repeat(id), |reference| {
                attempts += 1;
                Ok::<_, ()>(reserved.insert(reference.to_owned()))
            })
            .unwrap()
            .unwrap();
            assert_eq!(attempts, 9);
            assert_eq!(
                reference,
                format!("{key}-{}", id.to_string().replace('-', ""))
            );
        }
    }
    assert_eq!(reserved.len(), 6);
}
