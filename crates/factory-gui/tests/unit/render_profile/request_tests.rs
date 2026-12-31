use super::*;
use std::{
    fs,
    time::{Duration, Instant},
};

#[test]
fn native_request_monitor_consumes_an_existing_startup_request() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("render-profile.request"), []).unwrap();
    let path = directory.path().to_owned();
    let (wake, ready) = mpsc::channel();
    let requests = Requests::spawn(
        move || Ok(path),
        move || {
            let _ = wake.send(());
        },
    );
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    let mut profile = requests.ready.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(!directory.path().join("render-profile.request").exists());
    profile.finish(Instant::now());
}

#[test]
fn native_request_monitor_starts_new_captures_after_startup_without_gui_or_polling() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().to_owned();
    let (wake, ready) = mpsc::channel();
    let requests = Requests::spawn(
        move || Ok(path),
        move || {
            let _ = wake.send(());
        },
    );
    for _ in 0..2 {
        fs::write(directory.path().join("render-profile.request"), []).unwrap();
        ready
            .recv_timeout(Duration::from_secs(5))
            .expect("native request notification");
        let mut profile = requests.ready.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!directory.path().join("render-profile.request").exists());
        profile.activate(Instant::now());
        assert!(
            profile.begin().is_some(),
            "late and repeated requests must start a fresh capture"
        );
        profile.finish(Instant::now());
        assert!(profile.begin().is_none());
    }
}
