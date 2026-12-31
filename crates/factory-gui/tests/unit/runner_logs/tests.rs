use super::*;
use std::io::Write;

#[test]
fn stateless_large_process_log_opens_at_tail_and_pages_complete_messages() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("runner.log");
    let runner = RunnerId::new();
    let sources = vec![(runner, path.clone())];
    let mut file = fs::File::create(&path).unwrap();
    file.set_len(322_000_000).unwrap();
    file.seek(SeekFrom::End(0)).unwrap();
    writeln!(file, "\nold").unwrap();
    for i in 0..256 {
        writeln!(file, "Error: {i}\r\nCaused by:\r\n    café").unwrap();
    }
    let mut reader = Reader::default();
    let rows = reader.refresh(sources.clone()).unwrap();
    assert_eq!(rows.len(), 128);
    assert!(reader.files[&sources[0]].start > 322_000_000);
    assert_eq!(
        rows[127].message.as_str(),
        "Error: 128\nCaused by:\n    café"
    );
    write!(file, "live").unwrap();
    reader.older.push(runner);
    let rows = reader.refresh(sources.clone()).unwrap();
    assert_eq!(rows.len(), 257);
    assert_eq!(rows[0].message.as_str(), "live");
    for (i, row) in rows[1..].iter().rev().enumerate() {
        assert_eq!(
            row.message.as_str(),
            format!("Error: {i}\nCaused by:\n    café")
        );
    }
    fs::write(&path, "rotated\n").unwrap();
    assert_eq!(reader.refresh(sources.clone()).unwrap().len(), 1);
    assert_eq!(reader.files[&sources[0]].start, 0);
}

#[test]
fn process_log_append_finishes_partial_utf8_lines_without_repeating_the_tail() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("runner.log");
    fs::write(&path, b"Startup\nError: Failed\r\n    caf\xc3").unwrap();
    let sources = vec![(RunnerId::new(), path.clone())];
    let mut reader = Reader::default();
    let initial = reader.refresh(sources.clone()).unwrap();
    assert_eq!(initial.len(), 2);
    assert_eq!(initial[0].severity, Severity::Error);

    let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
    file.write_all(b"\xa9\r\nNext\n").unwrap();
    let updated = reader.refresh(sources.clone()).unwrap();
    assert_eq!(updated.len(), 3);
    assert_eq!(updated[1].message.as_str(), "Error: Failed\n    café");
    assert!(Arc::ptr_eq(&initial[1].message, &updated[2].message));
    assert!(reader.refresh(sources).is_none());
}

#[test]
fn process_logs_keep_crashes_causes_and_separate_runner_identities() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("factory-runner.log");
    fs::write(&path, "Runner connected\nthread 'main' (26616) has overflowed its stack\nError: Port belegt\n\nCaused by:\n    os error 10048\n").unwrap();
    let runner = RunnerId::new();
    let other = RunnerId::new();
    let other_path = dir.path().join("other.log");
    fs::write(&other_path, "Other runner connected\n").unwrap();
    let sources = vec![(runner, path.clone()), (other, other_path)];
    let mut reader = Reader::default();
    let rows = reader.refresh(sources.clone()).unwrap();
    assert_eq!(rows.iter().filter(|row| row.runner == runner).count(), 3);
    assert!(rows
        .iter()
        .any(|row| row.runner == other && row.message.as_str() == "Other runner connected"));
    assert!(
        rows.iter()
            .any(|row| row.severity == Severity::Error
                && row.message.contains("overflowed its stack"))
    );
    assert!(rows.iter().any(|row| row.severity == Severity::Error
        && row.message.contains("Caused by:\n    os error 10048")));
    assert!(
        reader.refresh(sources.clone()).is_none(),
        "Unchanged files must not rebuild output"
    );
    let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
    writeln!(file, "Runner reconnected").unwrap();
    assert_eq!(
        reader
            .refresh(sources.clone())
            .unwrap()
            .iter()
            .filter(|row| row.runner == runner)
            .count(),
        4
    );
    fs::write(&path, "New boot\n").unwrap();
    let rows = reader.refresh(sources).unwrap();
    assert_eq!(rows.iter().filter(|row| row.runner == runner).count(), 1);
    assert!(rows.iter().any(|row| row.message.as_str() == "New boot"));
}

#[test]
fn offline_runner_process_logs_are_selectable_in_the_component_dropdown() {
    use crate::views::LogSource;
    let mut app = crate::tests::fixture();
    app.set_page(crate::model::Page::Diagnostics);
    app.online = false;
    app.snapshot = None;
    app.events.clear();
    let first = RunnerId::new();
    let second = RunnerId::new();
    app.local_runners = vec![
        crate::local_runners::fixture(first, &app.server),
        crate::local_runners::fixture(second, &app.server),
    ];
    app.local_runners[0].name = "Offline Builder A".into();
    app.local_runners[1].name = "Offline Builder B".into();
    app.runner_process_logs = Monitor {
        server: app.server.clone(),
        next_poll: Some(Instant::now() + Duration::from_secs(3600)),
        rows: vec![
            Row {
                runner: first,
                severity: Severity::Error,
                message: "Error: Port belegt\nCaused by:\n    os error 10048"
                    .to_owned()
                    .into(),
            },
            Row {
                runner: second,
                severity: Severity::Error,
                message: "thread 'main' has overflowed its stack".to_owned().into(),
            },
        ],
        ..Default::default()
    };
    app.log_severity = Severity::Error;
    let ctx = app.backend.context().clone();
    let draw = |app: &mut crate::app::App, events| {
        crate::tests::shell_frame(app, egui::vec2(1100.0, 800.0), events)
    };
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let filter = ctx
        .data(|data| data.get_temp::<egui::Rect>(egui::Id::new("test-log-source-filter")))
        .unwrap();
    let _ = draw(&mut app, crate::tests::click_events(filter.center()));
    let menu = draw(&mut app, vec![]);
    let text = crate::tests::frame_text(&menu);
    assert!(text.iter().any(|line| line.contains("Offline Builder A")));
    assert!(text.iter().any(|line| line.contains("Offline Builder B")));
    let source = LogSource::Runner(first);
    let option = ctx
        .data(|data| data.get_temp::<egui::Rect>(egui::Id::new(("test-log-source-option", source))))
        .unwrap();
    let _ = draw(&mut app, crate::tests::click_events(option.center()));
    assert_eq!(app.log_source, Some(source));
    let frame = draw(&mut app, vec![]);
    let text = crate::tests::frame_text(&frame);
    assert!(text
        .iter()
        .any(|line| line.contains("os error 10048") && line.contains("[ERROR]")));
    assert!(!text
        .iter()
        .any(|line| line.contains("overflowed its stack")));
}
