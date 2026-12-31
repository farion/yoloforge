#[cfg(target_os = "linux")]
#[test]
fn adopted_process_replacement_requires_death_not_an_unreadable_identity() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("stat");
    let tail = (5..=21)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    let mut child = ManagedChild {
        child: None,
        adopted: Some((path.clone(), "987654".into())),
    };
    fs::write(&path, format!("123 (opencode) S 1 {tail} 987654 0")).unwrap();
    assert!(child.try_wait().unwrap().is_none());
    fs::write(&path, "invalid observation").unwrap();
    assert!(
        child.try_wait().is_err(),
        "An inspection failure does not authorize another process"
    );
    fs::write(&path, format!("123 (opencode) Z 1 {tail} 987654 0")).unwrap();
    assert!(
        child.try_wait().unwrap().is_some(),
        "An unreaped orphan is no longer alive"
    );
    fs::write(&path, format!("123 (opencode) S 1 {tail} 987655 0")).unwrap();
    assert!(
        child.try_wait().unwrap().is_some(),
        "PID reuse proves the original owner has ended"
    );
    fs::remove_file(&path).unwrap();
    assert!(child.try_wait().unwrap().is_some());
}
