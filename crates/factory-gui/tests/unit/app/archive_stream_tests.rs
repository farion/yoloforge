use super::*;
use serde_json::json;

fn window(sequence: u64, text: &str) -> ArchiveWindow {
    ArchiveWindow {
        status: None,
        entries: vec![ArchivedMessage {
            sequence,
            sample_revision: sequence,
            captured_unix_ms: sequence,
            message: json!({"id":"answer","type":"assistant","content":[{"type":"text","text":text}]}),
        }],
        positions: BTreeMap::from([(sequence, 1)]),
        next_after: sequence,
        next_before: None,
        latest_sequence: sequence,
        more_newer: false,
    }
}

fn push(app: &mut App, id: CommandId, window: ArchiveWindow) {
    app.backend
        .emit_for_test(Event::SessionDataChanged(Some(FactoryEvent {
            sequence: window.latest_sequence,
            kind: "archive.updated".into(),
            aggregate_id: id.to_string(),
            created_unix_ms: 1,
            payload: json!({"archive":window}),
        })));
    app.receive();
}

#[test]
fn live_intent_survives_late_snapshots_through_review_and_rework() {
    use factory_core::TicketState::*;
    let mut app = crate::tests::fixture();
    let stale = app.snapshot.as_deref().unwrap().clone();
    let mut row = factory_protocol::desktop_reads::IntentRow::from_ticket(&stale.tickets[0]);
    for status in [
        InProgress,
        ImplementationSaving,
        HandoffPending,
        ValidationQueued,
        ValidationStarting,
        Validating,
        Validating,
        ValidationFinalizing,
        ReworkQueued,
        ImplementationStarting,
        InProgress,
    ] {
        row.revision.0 += 1;
        row.status = status;
        app.backend
            .emit_for_test(Event::SessionDataChanged(Some(FactoryEvent {
                sequence: row.revision.0,
                kind: "ticket.updated".into(),
                aggregate_id: row.id.to_string(),
                created_unix_ms: 1,
                payload: json!({"intent":row}),
            })));
        app.receive();
        assert_eq!(app.snapshot.as_ref().unwrap().tickets[0].status, status);
        app.receive_snapshot(stale.clone());
        assert_eq!(app.snapshot.as_ref().unwrap().tickets[0].status, status);
    }
}

#[test]
fn streamed_characters_update_every_open_tab_without_polling_or_selecting_it() {
    let mut app = crate::tests::fixture();
    let snapshot = app.snapshot.as_ref().unwrap();
    let command = snapshot.commands[0].clone();
    let project = snapshot.projects[0].id;
    for _ in 0..2 {
        let mut tab = App::new_session_tab(project, command.session_root(), "Stream".into(), None);
        tab.initialized.insert(command.id);
        tab.cursors.insert(command.id, 0);
        tab.follow = false;
        app.tabs.push(tab);
    }
    app.active_tab = 0; // The OpenCode view is not even being drawn.
    let requests = app.next_request;
    for (sequence, text) in [(1, "H"), (2, "Ha"), (3, "Hal"), (4, "Hall"), (5, "Hallo ✓")] {
        push(&mut app, command.id, window(sequence, text));
        app.poll_tabs();
        for tab in &app.tabs {
            assert_eq!(tab.archives[&command.id].len(), 1);
            assert_eq!(
                tab.archives[&command.id][0].message["content"][0]["text"],
                text
            );
            assert_eq!(tab.cursors[&command.id], sequence);
            assert!(
                !tab.follow,
                "Streaming must not take over a reader's scroll position"
            );
            assert!(tab.loading.is_empty());
        }
        assert_eq!(
            app.next_request, requests,
            "A stream frame must not cause a follow-up read"
        );
    }
    app.active_tab = 2;
    assert_eq!(
        app.tabs[1].archives[&command.id][0].message["content"][0]["text"],
        "Hallo ✓"
    );
}

#[test]
fn initial_read_arriving_after_a_stream_frame_cannot_erase_or_duplicate_new_text() {
    let mut app = crate::tests::fixture();
    let snapshot = app.snapshot.as_ref().unwrap();
    let command = snapshot.commands[0].clone();
    app.tabs.push(App::new_session_tab(
        snapshot.projects[0].id,
        command.session_root(),
        "Stream".into(),
        None,
    ));
    app.poll_tabs();
    let (request, mode) = app.tabs[0].loading[&command.id];
    push(&mut app, command.id, window(5, "Hallo"));
    app.backend.emit_for_test(Event::Archive(
        command.id,
        request,
        mode,
        Ok(Box::new(window(1, "H"))),
    ));
    app.receive();
    assert_eq!(app.tabs[0].archives[&command.id].len(), 1);
    assert_eq!(
        app.tabs[0].archives[&command.id][0].message["content"][0]["text"],
        "Hallo"
    );
    assert_eq!(app.tabs[0].message_positions["answer"], 1);
    let requests = app.next_request;
    app.poll_tabs();
    assert_eq!(app.next_request, requests);
    app.archive_event(None);
    app.poll_tabs();
    assert_eq!(
        app.next_request,
        requests + 1,
        "Reconnect performs one cursor-based reconciliation"
    );
    app.poll_tabs();
    assert_eq!(
        app.next_request,
        requests + 1,
        "No duplicate request while reconciling"
    );
}

#[test]
fn completed_reply_survives_compact_snapshots_while_the_next_turn_runs() {
    let mut app = crate::tests::fixture();
    let mut snapshot = app.snapshot.as_ref().unwrap().as_ref().clone();
    snapshot
        .server_capabilities
        .push(factory_protocol::desktop_reads::CAPABILITY.into());
    snapshot.questions.clear();
    let root = snapshot.commands[0].session_root();
    let mut previous = snapshot.commands[0].clone();
    previous.id = CommandId::new();
    previous.state = CommandState::Succeeded;
    previous.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: root,
        previous_command_id: root,
    });
    let mut next = previous.clone();
    next.id = CommandId::new();
    next.state = CommandState::Accepted;
    next.created_unix_ms += 1;
    next.agent_spec
        .as_mut()
        .unwrap()
        .continuation
        .as_mut()
        .unwrap()
        .previous_command_id = previous.id;
    snapshot.commands = vec![previous.clone(), next.clone()];
    app.snapshot = Some(std::sync::Arc::new(snapshot.clone()));
    app.tabs.push(App::new_session_tab(
        snapshot.projects[0].id,
        root,
        "Chat".into(),
        None,
    ));
    app.tabs[0].initialized.extend([previous.id, next.id]);
    push(&mut app, previous.id, window(1, "Antwort unter dem Bild"));
    assert!(app.tabs[0].archive_in_phase(app.snapshot.as_deref(), previous.id));
    snapshot.commands = vec![next.clone()];
    snapshot.event_cursor += 1;
    app.active_tab = 0; // Compact updates must also preserve background conversations.
    app.backend
        .emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
    app.receive();
    let visible = |app: &App| {
        crate::conversation::ordered_messages(
            app.tabs[0]
                .archives
                .iter()
                .filter(|(id, _)| app.tabs[0].archive_in_phase(app.snapshot.as_deref(), **id))
                .flat_map(|(id, entries)| entries.iter().map(move |entry| (*id, entry.clone()))),
            false,
            Some(&app.tabs[0].message_positions),
        )
    };
    assert_eq!(
        visible(&app).len(),
        1,
        "The previous reply must remain visible during the next turn"
    );
    // A later stream frame contains only new content, not a restored full history.
    let mut latest = window(2, "Antwort auf ja");
    latest.entries[0].message["id"] = json!("next-answer");
    latest.positions = BTreeMap::from([(2, 2)]);
    push(&mut app, next.id, latest);
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.event_cursor += 1;
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.receive();
    assert_eq!(
        visible(&app)
            .iter()
            .map(|(_, entry)| entry.message["content"][0]["text"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["Antwort unter dem Bild", "Antwort auf ja"]
    );
}

#[test]
fn streamed_updates_in_a_long_history_use_identity_indices_and_keep_every_other_message() {
    let mut tab = App::new_session_tab(
        ProjectId::new(),
        CommandId::new(),
        "Large history".into(),
        None,
    );
    let id = CommandId::new();
    let mut initial = window(1, "initial");
    initial.entries = (1..=10_000)
        .map(|sequence| {
            let mut entry = window(sequence, "history").entries.remove(0);
            entry.message["id"] = json!(format!("message-{sequence}"));
            entry
        })
        .collect();
    initial.latest_sequence = 10_000;
    tab.merge_archive_window(id, &initial, true);
    let untouched = tab.archives[&id][0].clone();
    let started = std::time::Instant::now();
    for sequence in 10_001..=11_000 {
        let mut update = window(sequence, "streaming");
        update.entries[0].message["id"] = json!("message-5000");
        tab.merge_archive_window(id, &update, true);
    }
    eprintln!(
        "1000 streamed revisions in 10000 messages: {:?}",
        started.elapsed()
    );
    assert_eq!(tab.archives[&id].len(), 10_000);
    assert!(
        std::sync::Arc::ptr_eq(&untouched, &tab.archives[&id][0]),
        "Unchanged messages are not cloned or rebuilt"
    );
    let index = &tab.archive_indices[&id];
    assert_eq!(index.messages.len(), 10_000);
    assert_eq!(
        index.sequences.len(),
        10_000,
        "Replaced revisions must not accumulate"
    );
    assert_eq!(
        tab.archives[&id][index.messages["message-5000"]].sequence,
        11_000
    );
    tab.merge_archive_window(id, &initial, true);
    assert_eq!(tab.archives[&id].len(), 10_000);
    assert_eq!(
        tab.archives[&id][index_position(&tab, id, "message-5000")].sequence,
        11_000,
        "A delayed full-history read cannot revert a streamed message"
    );
}

fn index_position(tab: &SessionTab, id: CommandId, message: &str) -> usize {
    tab.archive_indices[&id].messages[message]
}

#[test]
fn unknown_message_ids_and_version_history_are_not_hidden_by_stream_deduplication() {
    let mut tab = App::new_session_tab(ProjectId::new(), CommandId::new(), "History".into(), None);
    let id = CommandId::new();
    let mut unknown = window(1, "unknown");
    unknown.entries[0]
        .message
        .as_object_mut()
        .unwrap()
        .remove("id");
    tab.merge_archive_window(id, &unknown, true);
    unknown.entries[0].sequence = 2;
    tab.merge_archive_window(id, &unknown, true);
    assert_eq!(
        tab.archives[&id].len(),
        2,
        "Unknown messages are distinct by archive sequence"
    );
    let versions = CommandId::new();
    tab.show_versions = true;
    for sequence in [3, 1, 2, 3, 1] {
        tab.merge_archive_window(versions, &window(sequence, "version"), true);
    }
    assert_eq!(
        tab.archives[&versions].len(),
        3,
        "All versions are kept, but repeated sequences are not"
    );
    tab.show_versions = false;
    tab.merge_archive_window(versions, &window(4, "latest"), true);
    assert_eq!(tab.archives[&versions].len(), 1);
    assert_eq!(tab.archives[&versions][0].sequence, 4);
}

#[test]
fn cleared_archives_rebuild_their_lookup_before_the_next_streamed_window() {
    let mut tab =
        App::new_session_tab(ProjectId::new(), CommandId::new(), "Reconnect".into(), None);
    let id = CommandId::new();
    tab.merge_archive_window(id, &window(10, "before reset"), true);
    tab.archives.clear();
    tab.merge_archive_window(id, &window(1, "after reset"), true);
    assert_eq!(tab.archives[&id].len(), 1);
    assert_eq!(tab.archives[&id][0].sequence, 1);
    assert_eq!(tab.archive_indices[&id].sequences.len(), 1);
}
