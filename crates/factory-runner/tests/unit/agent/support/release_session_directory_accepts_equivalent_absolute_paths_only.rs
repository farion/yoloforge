#[test]
fn release_session_directory_accepts_equivalent_absolute_paths_only() {
    let checkout = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let path = checkout.path().to_str().unwrap();
    let alias = checkout.path().join(".");
    assert!(same_checkout_path(path, alias.to_str().unwrap()));
    assert!(!same_checkout_path(path, other.path().to_str().unwrap()));
    assert!(!same_checkout_path(path, "."));
    assert!(!same_checkout_path(
        path,
        checkout.path().join("missing").to_str().unwrap()
    ));
}
