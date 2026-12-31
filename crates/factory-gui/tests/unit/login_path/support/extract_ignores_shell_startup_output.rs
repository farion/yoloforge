#[test]
fn extract_ignores_shell_startup_output() {
    assert_eq!(
        extract(&format!("motd\n{MARKER}/a:/b{MARKER}\n")).as_deref(),
        Some("/a:/b")
    );
    assert_eq!(extract(&format!("{MARKER}{MARKER}")), None);
    assert_eq!(extract("no marker"), None);
}
