/// PostgreSQL runs as a separate process, so Windows GNU builds use the same
/// upstream x64 Windows executables as MSVC builds, not a Rust-linkable library.
pub fn bundle_target(target: &str) -> &str {
    match target {
        "x86_64-pc-windows-gnu" => "x86_64-pc-windows-msvc",
        _ => target,
    }
}

#[test]
fn stateless_postgres_bundle_target_uses_the_pinned_windows_executables() {
    for target in ["x86_64-pc-windows-gnu", "x86_64-pc-windows-msvc"] {
        let filename = format!("postgresql-16.16.0-{}.tar.gz", bundle_target(target));
        assert!(include_str!("../../postgres/bundles.sha256")
            .lines()
            .filter_map(|line| line.split_once(' '))
            .any(|(_, name)| name == filename));
        assert_eq!(bundle_target(target), "x86_64-pc-windows-msvc");
    }
    for target in [
        "x86_64-unknown-linux-gnu",
        "aarch64-apple-darwin",
        "unsupported-target",
    ] {
        assert_eq!(
            bundle_target(target),
            target,
            "Never substitute a different OS or architecture"
        );
    }
}
