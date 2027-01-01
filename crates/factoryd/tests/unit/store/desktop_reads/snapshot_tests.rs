use super::*;

#[test]
fn stateless_execution_workspace_preserves_native_windows_paths_without_container_binding() {
    for path in [
        r"C:\Users\worker\AppData\Local\yf\r\runner\intent",
        "C:/Users/worker/AppData/Local/yf/r/runner/intent",
        r"\\?\C:\Users\worker\Arbeitsordner mit Leerzeichen ü",
        r"\\server\share\workspace",
        r"\\?\UNC\server\share\workspace",
    ] {
        assert_eq!(
            execution_workspace(None, None, Some(path.into())),
            Some(path.into())
        );
        assert_eq!(
            execution_workspace(Some(String::new()), Some(String::new()), Some(path.into())),
            Some(path.into())
        );
    }
    assert_eq!(execution_workspace(None, None, None), None);
    assert_eq!(execution_workspace(None, None, Some(String::new())), None);
    assert_eq!(
        execution_workspace(
            Some("/bound".into()),
            Some("/merger".into()),
            Some("/native".into())
        ),
        Some("/bound".into())
    );
    assert_eq!(
        execution_workspace(None, Some("/merger".into()), Some("/native".into())),
        Some("/merger".into())
    );
}

#[test]
fn stateless_intent_snapshot_invalidates_on_writer_commit_lease_and_projection_change() {
    let ticket = IntentRow {
        keep_active: false,
        depends_on: vec![],
        id: TicketId::new(),
        project_id: ProjectId::new(),
        revision: Revision(1),
        key: "T-1".into(),
        title: "Title".into(),
        intent_title: None,
        has_prompt: false,
        preview: String::new(),
        status: TicketState::Done,
        state_changed_unix_ms: 1,
        draft: false,
        execution_command: None,
        requested_session: None,
        requested_runner: None,
        routing_note: String::new(),
        priority: 1,
        created_unix_ms: 42,
        updated_unix_ms: 42,
        attachment_count: 0,
    };
    let mut head = ContextHead {
        ticket,
        integration: None,
        integration_pending: false,
        runner_offline: false,
    };
    let snapshot = "100:105:100,102";
    let key = head.snapshot_key(snapshot).unwrap();
    // Writer 102 committed an archive correction, without changing the ticket
    // revision or either bound of the snapshot.
    assert_ne!(key, head.snapshot_key("100:105:100").unwrap());
    head.runner_offline = true;
    assert_ne!(key, head.snapshot_key(snapshot).unwrap());
    head.runner_offline = false;
    head.integration_pending = true;
    assert_ne!(key, head.snapshot_key(snapshot).unwrap());
    head.integration_pending = false;
    assert_eq!(key, head.snapshot_key(snapshot).unwrap());
    head.ticket.id = TicketId::new();
    assert_ne!(key, head.snapshot_key(snapshot).unwrap());
}
