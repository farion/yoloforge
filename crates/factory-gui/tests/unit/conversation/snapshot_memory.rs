use super::*;
use serde_json::json;

#[test]
fn rendering_messages_does_not_copy_other_chats_snapshot_payloads() {
    let mut app = crate::tests::fixture();
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    let ctx = app.backend.context().clone();
    let entry = ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":"answer", "type":"assistant", "text":"Visible answer"}),
    };
    let render = |app: &mut App| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(900., 700.), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    message(ui, app, command, &entry, false);
                });
            },
        )
    };
    drop(render(&mut app));
    let (_, small) = crate::allocation::allocated(|| render(&mut app));
    let snapshot = app.fixture_snapshot_mut();
    let template = snapshot.commands[0].clone();
    for _ in 0..11 {
        let mut other = template.clone();
        other.id = CommandId::new();
        other.agent_spec.as_mut().unwrap().prompt = "History payload\n".repeat(131_072);
        snapshot.commands.push(other);
    }
    let (_, large) = crate::allocation::allocated(|| render(&mut app));
    eprintln!("message render allocated: small={small} large={large}");
    assert!(
        large < small + 1_048_576,
        "Rendering one message must not allocate the other chats' payloads: {small} -> {large}"
    );
    assert_eq!(app.snapshot.as_ref().unwrap().commands.len(), 12);
}

fn populated_chats() -> App {
    let mut app = crate::tests::fixture();
    let mut snapshot = app.snapshot.as_deref().unwrap().clone();
    snapshot.questions.clear();
    snapshot.tickets.clear();
    snapshot
        .server_capabilities
        .push(factory_protocol::desktop_reads::CAPABILITY.into());
    let template = snapshot.commands.remove(0);
    for chat in 0..11 {
        let mut command = template.clone();
        command.id = CommandId::new();
        command.agent_spec.as_mut().unwrap().prompt = format!(
            "Chat {chat}\n{}",
            "Original prompt context\n".repeat(65_536)
        );
        command.agent_progress = None;
        snapshot.directs.push(crate::tests::fixture_runner_chat(
            snapshot.projects[0].id,
            &command,
            Some(command.id),
        ));
        snapshot.commands.push(command);
    }
    let directs = snapshot.directs.clone();
    app.backend
        .emit_for_test(crate::backend::Event::Snapshot(Ok(snapshot)));
    app.receive();
    for (chat, direct) in directs.iter().enumerate() {
        app.open_direct(direct);
        let tab = app.tabs.last_mut().unwrap();
        let entries = (1..=192)
            .map(|sequence| {
                let id = format!("chat-{chat}-message-{sequence}");
                let message = if sequence % 3 == 0 {
                    json!({"id":id,"type":"assistant","content":[
                        {"type":"tool","name":"read","state":{"status":"completed",
                            "input":{"filePath":"original.txt"},
                            "output":format!("BEGIN-{id}\n{}END-{id}", "original output\n".repeat(256))}}
                    ]})
                } else {
                    json!({"id":id,"type":if sequence % 3 == 1 {"user"} else {"assistant"},
                        "text":format!("Original chat {chat}, message {sequence}")})
                };
                ArchivedMessage {
                    sequence,
                    sample_revision: 1,
                    captured_unix_ms: sequence,
                    message,
                }
            })
            .collect();
        tab.merge_archive_window(
            tab.root,
            &factory_protocol::ArchiveWindow {
                entries,
                positions: BTreeMap::new(),
                next_after: 192,
                latest_sequence: 192,
                next_before: None,
                more_newer: false,
                status: None,
            },
            true,
        );
        tab.initialized.insert(tab.root);
    }
    // Populate retained phase metadata once before measuring unchanged polls.
    let snapshot = app.snapshot.as_deref().unwrap().clone();
    app.backend
        .emit_for_test(crate::backend::Event::Snapshot(Ok(snapshot)));
    app.receive();
    app
}

#[test]
fn repeated_snapshots_and_tab_switches_preserve_large_chat_histories_without_payload_copies() {
    let mut app = populated_chats();
    let originals: Vec<_> = app
        .tabs
        .iter()
        .map(|tab| tab.archives[&tab.root].clone())
        .collect();
    let mut cache = TranscriptCache::default();
    for update in 1..=22 {
        let tab_index = (update - 1) % app.tabs.len();
        app.active_tab = tab_index + 1;
        let previous = Arc::downgrade(app.snapshot.as_ref().unwrap());
        let mut snapshot = app.snapshot.as_deref().unwrap().clone();
        snapshot.event_cursor = update as u64;
        app.backend
            .emit_for_test(crate::backend::Event::Snapshot(Ok(snapshot)));
        let (_, allocated) = crate::allocation::allocated(|| app.receive());
        assert!(
            allocated < 1_048_576,
            "An unchanged poll must not recopy retained chat payloads: {allocated} bytes"
        );
        assert!(
            previous.upgrade().is_none(),
            "Old snapshots must be released"
        );
        let tab = &app.tabs[tab_index];
        let sources: Vec<_> = tab.archives[&tab.root]
            .iter()
            .map(|entry| (tab.root, entry.clone()))
            .collect();
        let context = (tab.root, None, None, false);
        let rows = cache.prepare(
            app.snapshot.as_ref(),
            sources.clone(),
            &tab.message_positions,
            &tab.question_details,
            context,
            || {
                transcript_rows_with_history(
                    ordered_messages(sources.iter().cloned(), false, Some(&tab.message_positions)),
                    app.snapshot.as_deref(),
                    tab.root,
                    None,
                    &tab.question_details,
                )
            },
        );
        assert_eq!(rows.len(), 192);
        for (row, original) in rows.iter().zip(&originals[tab_index]) {
            let TranscriptRow::Message(_, message) = row else {
                panic!("Unexpected replacement for original native content");
            };
            assert!(Arc::ptr_eq(message, original));
        }
        let projection = cache.project(&rows, false, app.snapshot.as_deref());
        for _ in 0..3 {
            let reused = cache.prepare(
                app.snapshot.as_ref(),
                sources.clone(),
                &tab.message_positions,
                &tab.question_details,
                context,
                || panic!("Animation frames must not reprepare an unchanged history"),
            );
            assert!(Arc::ptr_eq(&rows, &reused));
            assert!(Arc::ptr_eq(
                &projection,
                &cache.project(&reused, false, app.snapshot.as_deref())
            ));
        }
        let command = tab.root;
        let entry = tab.archives[&command][0].clone();
        let ctx = app.backend.context().clone();
        let (output, allocated) = crate::allocation::allocated(|| {
            ctx.run(
                crate::tests::frame_input(egui::vec2(900., 700.), vec![]),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        message(ui, &mut app, command, &entry, false);
                    });
                },
            )
        });
        assert!(
            allocated < 2_097_152,
            "Message rendering allocated {allocated} bytes"
        );
        assert!(crate::tests::frame_text(&output)
            .iter()
            .any(|text| text.contains(&format!("Original chat {tab_index}, message 1"))));
        for (tab, originals) in app.tabs.iter().zip(&originals) {
            assert_eq!(tab.archives[&tab.root].len(), originals.len());
            assert!(tab.archives[&tab.root]
                .iter()
                .zip(originals)
                .all(|(entry, original)| Arc::ptr_eq(entry, original)));
        }
    }
}

#[test]
fn execution_metadata_shares_full_details_and_resolves_continuation_prompt_owners() {
    let mut app = crate::tests::fixture();
    let snapshot = app.fixture_without_questions();
    let root = snapshot.commands[0].id;
    let mut continuation = snapshot.commands[0].clone();
    continuation.id = CommandId::new();
    continuation.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: root,
        previous_command_id: root,
    });
    snapshot.commands.push(continuation.clone());
    app.open_session(app.settings.project.unwrap(), root);
    let mut full = continuation.clone();
    full.agent_spec.as_mut().unwrap().prompt = "Full original context\n".repeat(131_072);
    let expected = Arc::new(full);
    app.tabs[0]
        .execution_details
        .insert(continuation.id, expected.clone());
    let snapshot = app.snapshot.as_ref().unwrap().clone();
    let native = json!({"id":agent_message_id(continuation.id), "type":"user"});
    let (metadata, allocated) = crate::allocation::allocated(|| {
        execution_metadata::for_message(&app, &snapshot, root, &native).unwrap()
    });
    assert!(metadata.native_prompt);
    assert!(std::ptr::eq(metadata.command(), expected.as_ref()));
    assert!(
        allocated < 4096,
        "Execution lookup copied text: {allocated}"
    );
    let answer = json!({"id":"native-answer", "type":"assistant"});
    let metadata =
        execution_metadata::for_message(&app, &snapshot, continuation.id, &answer).unwrap();
    assert!(!metadata.native_prompt);
    assert!(std::ptr::eq(metadata.command(), expected.as_ref()));
    assert_eq!(
        snapshot.commands[1].agent_spec.as_ref().unwrap().prompt,
        "Test",
        "Presentation must not overwrite compact snapshot metadata"
    );
}
