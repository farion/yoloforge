use super::*;

#[test]
fn relational_checkpoints_need_a_bundle_but_no_duplicate_manifest() {
    let mut checkpoint = GitCheckpoint {
        commit: "a".repeat(40),
        parent: "b".repeat(40),
        tree: "c".repeat(40),
        bundle_path: "/checkpoints/checkpoint.bundle".into(),
        bundle_sha256: "d".repeat(64),
        bundle_bytes: 123,
        manifest_path: String::new(),
    };
    assert!(validate(&checkpoint).is_ok());
    checkpoint.manifest_path = "/checkpoints/legacy-manifest.json".into();
    assert!(validate(&checkpoint).is_ok());
    checkpoint.manifest_path = "relative-manifest.json".into();
    assert!(validate(&checkpoint).is_err());
    checkpoint.manifest_path.clear();
    checkpoint.bundle_path.clear();
    assert!(validate(&checkpoint).is_err());
}
