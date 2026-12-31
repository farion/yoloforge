#[cfg(target_os = "linux")]
#[test]
fn adopted_process_identity_uses_start_time_not_pid_or_name() {
    let tail = (5..=21)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    let stat = format!("123 (opencode (worker)) S 1 {tail} 987654 0");
    assert_eq!(process_start_identity(&stat), Some("987654"));
    assert_eq!(process_start_identity("invalid"), None);
    assert_eq!(process_start_identity("123 (opencode) S 1"), None);
}
