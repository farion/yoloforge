use super::*;

#[test]
fn settings_write_preserves_the_io_error() {
    let (tx, rx) = mpsc::channel();
    let io_error = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    tx.send(Err(anyhow::Error::new(io_error).context("desktop.json"))).unwrap();
    let error = wait_for_settings_write(rx, Duration::ZERO).unwrap_err();
    assert_eq!(error.downcast_ref::<std::io::Error>().unwrap().kind(), std::io::ErrorKind::PermissionDenied);
    assert!(format!("{error:#}").starts_with("desktop.json: "));
}

#[test]
fn settings_write_distinguishes_timeout_from_writer_exit() {
    crate::i18n::set_language(crate::i18n::Language::English);
    let (tx, rx) = mpsc::channel();
    assert_eq!(wait_for_settings_write(rx, Duration::ZERO).unwrap_err().to_string(),
        "The desktop.json writer did not respond within 0 seconds");
    drop(tx);

    let (tx, rx) = mpsc::channel();
    drop(tx);
    assert_eq!(wait_for_settings_write(rx, Duration::ZERO).unwrap_err().to_string(),
        "The desktop.json writer stopped");
}
