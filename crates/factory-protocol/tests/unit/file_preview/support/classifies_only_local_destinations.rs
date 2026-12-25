#[test]
fn classifies_only_local_destinations() {
    for target in [
        "docs/report.md#L1",
        "README.md",
        "./a:b",
        "/tmp/a",
        "file:///tmp/a",
        "C:\\work\\a.md",
    ] {
        assert!(is_local(target), "{target}");
    }
    for target in [
        "https://example.com/a",
        "mailto:a@b",
        "//host/share",
        "\\\\host\\share",
        "#overview",
        "javascript:alert(1)",
        "",
    ] {
        assert!(!is_local(target), "{target}");
    }
}
