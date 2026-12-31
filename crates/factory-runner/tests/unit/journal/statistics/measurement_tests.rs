use super::*;
#[test]
fn statistics_local_state_survives_restart_reordering_and_repeated_delivery_without_history_copies()
{
    let directory = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let path = directory.path().join("journal");
    let command = command(runner);
    let edit = event(1, b"user\n", b"user\nagent\n");
    let mut compact_edit = edit.clone();
    compact_edit.files[0].states = Some((
        FileState::from_bytes(b"user\n"),
        FileState::from_bytes(b"user\nagent\n"),
    ));
    compact_edit.files[0].before.clear();
    compact_edit.files[0].after.clear();
    let revert = event(2, b"user\nagent\n", b"user\n");
    let journal = Journal::open(&path, "http://test", runner).unwrap();
    let (measured, _) = journal
        .measure_statistics(&command, &[revert.clone()])
        .unwrap();
    assert_eq!(
        (measured[0].files[0].added, measured[0].files[0].removed),
        (0, 1)
    );
    drop(journal);
    let journal = Journal::open(&path, "http://test", runner).unwrap();
    let (_, summaries) = journal
        .measure_statistics(&command, &[edit.clone()])
        .unwrap();
    assert_eq!((summaries[0].added, summaries[0].removed), (0, 0));
    let (_, replayed) = journal
        .measure_statistics(&command, &[edit, revert])
        .unwrap();
    assert_eq!(summaries, replayed);
    let (_, compact_replay) = journal
        .measure_statistics(&command, &[compact_edit])
        .unwrap();
    assert_eq!(summaries, compact_replay);
    let states: u64 = journal
        .db
        .query_row("SELECT COUNT(*) FROM statistics_local_states", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(
        states, 1,
        "Only live baseline/endpoints remain; reverted intermediate states are not backups"
    );
    let text = serde_json::to_string(&measured).unwrap();
    for forbidden in [
        "\"before\"",
        "\"after\"",
        "\"states\"",
        "\"lines\"",
        "user\\n",
        "agent\\n",
    ] {
        assert!(!text.contains(forbidden));
    }
    let repeated = FileState::from_bytes("same\n".repeat(1000).as_bytes());
    let bytes = packed(&repeated).unwrap();
    assert!(bytes.len() < 5000);
    assert_eq!(
        unpacked(repeated.hash.clone(), repeated.binary, bytes).unwrap(),
        repeated
    );
}

pub(super) fn command(runner: RunnerId) -> RunnerCommand {
    serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1
    }))
    .unwrap()
}

pub(super) fn event(sequence: u64, before: &[u8], after: &[u8]) -> NativeStatisticEvent {
    NativeStatisticEvent {
        sequence,
        at_ms: sequence,
        kind: "session.file.boundary".into(),
        origin: String::new(),
        tool_id: Some(format!("tool-{sequence}")),
        wait_id: None,
        file_order: sequence * 1000,
        message_id: None,
        missing_files: false,
        files: vec![factory_core::statistics_native::NativeStatisticFile {
            path: "a.rs".into(),
            before: before.into(),
            after: after.into(),
            states: None,
            before_exists: true,
            after_exists: true,
            complete: true,
        }],
    }
}
