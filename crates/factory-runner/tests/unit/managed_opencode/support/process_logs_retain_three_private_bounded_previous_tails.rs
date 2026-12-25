#[test]
fn process_logs_retain_three_private_bounded_previous_tails() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("opencode-startup.log");
    for index in 0..5u8 {
        let mut log = startup_log(&path).unwrap();
        log.write_all(&vec![index; 300 * 1024]).unwrap();
    }
    for index in 1..=3u8 {
        let previous = root.path().join(format!("opencode-startup.{index}.log"));
        let bytes = fs::read(&previous).unwrap();
        assert_eq!(bytes.len(), 256 * 1024);
        assert!(bytes.iter().all(|byte| *byte == 4 - index));
        factory_platform::ensure_private(&previous).unwrap();
    }
    assert!(!root.path().join("opencode-startup.4.log").exists());
    factory_platform::ensure_private(&path).unwrap();
}
