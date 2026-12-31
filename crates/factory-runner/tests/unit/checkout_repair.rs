use super::*;

#[test]
fn integrator_cannot_claim_success_while_head_objects_are_missing() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.to_str().unwrap();
    factory_platform::checkout::prepare(path, "main").unwrap();
    std::fs::write(root.join("local"), "preserve").unwrap();
    std::fs::write(
        root.join(".git/refs/heads/main"),
        format!("{}\n", "f".repeat(40)),
    )
    .unwrap();
    assert!(verify_result(path).is_err());
    assert_eq!(
        std::fs::read_to_string(root.join("local")).unwrap(),
        "preserve"
    );
    assert_eq!(
        std::fs::read_to_string(root.join(".git/refs/heads/main")).unwrap(),
        format!("{}\n", "f".repeat(40))
    );
}
