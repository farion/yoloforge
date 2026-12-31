#[test]
fn stateless_release_pins_only_verified_objects() {
    let head = "b".repeat(40);
    let later = "c".repeat(40);
    let pin = pinned_commit(&head, Some(&head)).unwrap();
    assert_eq!(pin, head);
    assert_eq!(pinned_commit(&head, None), None);
    assert_eq!(pinned_commit(&head, Some(&later)), None);
    assert_eq!(pinned_commit("main", None), None);
    assert_eq!(pinned_commit("", None), None);
    assert_eq!(
        pin, head,
        "a later confirmed head cannot mutate an admitted pin"
    );
}
