use super::*;

#[test]
fn terminal_and_deleted_streams_retire_but_live_work_and_chats_never_do() {
    assert!(
        Lifecycle::default().can_retire(),
        "Historical orphan without a stream"
    );
    assert!(!Lifecycle {
        stream_exists: true,
        ..Default::default()
    }
    .can_retire());
    assert!(Lifecycle {
        stream_exists: true,
        terminal_stream: true,
        ..Default::default()
    }
    .can_retire());
    for field in 0..6 {
        let mut state = Lifecycle {
            stream_exists: true,
            terminal_stream: true,
            ..Default::default()
        };
        match field {
            0 => state.wrong_project = true,
            1 => state.chat = true,
            2 => state.active_command = true,
            3 => state.unfinished_intent = true,
            4 => state.unfinished_runtime = true,
            _ => state.pending_publication = true,
        }
        assert!(!state.can_retire(), "blocker {field}");
    }
}
