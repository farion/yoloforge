#[test]
fn native_v2_versions_are_not_pinned_to_one_patch() {
    for version in ["2.0.27", "2.0.99", "2.4.1", "2.9.0+build"] {
        assert!(supported_version(version), "{version}");
    }
    for version in ["1.4.1", "2.0.26", "3.0.0", "2.1", "not-a-version"] {
        assert!(!supported_version(version), "{version}");
    }
}
