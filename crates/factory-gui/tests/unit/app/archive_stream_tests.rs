use super::*;
use serde_json::json;

fn window(sequence:u64,text:&str)->ArchiveWindow {
    ArchiveWindow {
        status:None,
        entries:vec![ArchivedMessage {sequence,sample_revision:sequence,captured_unix_ms:sequence,
            message:json!({"id":"answer","type":"assistant","content":[{"type":"text","text":text}]})}],
        positions:BTreeMap::from([(sequence,1)]),
        next_after:sequence,next_before:None,latest_sequence:sequence,more_newer:false,
    }
}

fn push(app:&mut App,id:CommandId,window:ArchiveWindow) {
    app.backend.emit_for_test(Event::SessionDataChanged(Some(FactoryEvent {
        sequence:window.latest_sequence,kind:"archive.updated".into(),aggregate_id:id.to_string(),
        created_unix_ms:1,payload:json!({"archive":window}),
    })));
    app.receive();
}

#[test]
fn streamed_characters_update_every_open_tab_without_polling_or_selecting_it() {
    let mut app=crate::tests::fixture();
    let snapshot=app.snapshot.as_ref().unwrap();
    let command=snapshot.commands[0].clone();
    let project=snapshot.projects[0].id;
    for _ in 0..2 {
        let mut tab=App::new_session_tab(project,command.session_root(),"Stream".into(),None);
        tab.initialized.insert(command.id);
        tab.cursors.insert(command.id,0);
        tab.follow=false;
        app.tabs.push(tab);
    }
    app.active_tab=0; // The OpenCode view is not even being drawn.
    let requests=app.next_request;
    for (sequence,text) in [(1,"H"),(2,"Ha"),(3,"Hal"),(4,"Hall"),(5,"Hallo ✓")] {
        push(&mut app,command.id,window(sequence,text));
        app.poll_tabs();
        for tab in &app.tabs {
            assert_eq!(tab.archives[&command.id].len(),1);
            assert_eq!(tab.archives[&command.id][0].message["content"][0]["text"],text);
            assert_eq!(tab.cursors[&command.id],sequence);
            assert!(!tab.follow,"Streaming must not take over a reader's scroll position");
            assert!(tab.loading.is_empty());
        }
        assert_eq!(app.next_request,requests,"A stream frame must not cause a follow-up read");
    }
    app.active_tab=2;
    assert_eq!(app.tabs[1].archives[&command.id][0].message["content"][0]["text"],"Hallo ✓");
}

#[test]
fn initial_read_arriving_after_a_stream_frame_cannot_erase_or_duplicate_new_text() {
    let mut app=crate::tests::fixture();
    let snapshot=app.snapshot.as_ref().unwrap();
    let command=snapshot.commands[0].clone();
    app.tabs.push(App::new_session_tab(snapshot.projects[0].id,command.session_root(),"Stream".into(),None));
    app.poll_tabs();
    let (request,mode)=app.tabs[0].loading[&command.id];
    push(&mut app,command.id,window(5,"Hallo"));
    app.backend.emit_for_test(Event::Archive(command.id,request,mode,Ok(Box::new(window(1,"H")))));
    app.receive();
    assert_eq!(app.tabs[0].archives[&command.id].len(),1);
    assert_eq!(app.tabs[0].archives[&command.id][0].message["content"][0]["text"],"Hallo");
    assert_eq!(app.tabs[0].message_positions["answer"],1);
    let requests=app.next_request;
    app.poll_tabs();
    assert_eq!(app.next_request,requests);
    app.archive_event(None);
    app.poll_tabs();
    assert_eq!(app.next_request,requests+1,"Reconnect performs one cursor-based reconciliation");
    app.poll_tabs();
    assert_eq!(app.next_request,requests+1,"No duplicate request while reconciling");
}

#[test]
fn completed_reply_survives_compact_snapshots_while_the_next_turn_runs() {
    let mut app=crate::tests::fixture();
    let mut snapshot=app.snapshot.as_ref().unwrap().as_ref().clone();
    snapshot.server_capabilities.push(factory_protocol::desktop_reads::CAPABILITY.into());
    snapshot.questions.clear();
    let root=snapshot.commands[0].session_root();
    let mut previous=snapshot.commands[0].clone();
    previous.id=CommandId::new();
    previous.state=CommandState::Succeeded;
    previous.agent_spec.as_mut().unwrap().continuation=Some(SessionContinuation {
        root_command_id:root,previous_command_id:root,
    });
    let mut next=previous.clone();
    next.id=CommandId::new();
    next.state=CommandState::Accepted;
    next.created_unix_ms+=1;
    next.agent_spec.as_mut().unwrap().continuation.as_mut().unwrap().previous_command_id=previous.id;
    snapshot.commands=vec![previous.clone(),next.clone()];
    app.snapshot=Some(std::sync::Arc::new(snapshot.clone()));
    app.tabs.push(App::new_session_tab(snapshot.projects[0].id,root,"Chat".into(),None));
    app.tabs[0].initialized.extend([previous.id,next.id]);
    push(&mut app,previous.id,window(1,"Antwort unter dem Bild"));
    assert!(app.tabs[0].archive_in_phase(app.snapshot.as_deref(),previous.id));
    snapshot.commands=vec![next.clone()];
    snapshot.event_cursor+=1;
    app.active_tab=0; // Compact updates must also preserve background conversations.
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
    app.receive();
    let visible=|app:&App| crate::conversation::ordered_messages(app.tabs[0].archives.iter()
        .filter(|(id,_)|app.tabs[0].archive_in_phase(app.snapshot.as_deref(),**id))
        .flat_map(|(id,entries)|entries.iter().map(move |entry|(*id,entry.clone()))),
        false,Some(&app.tabs[0].message_positions));
    assert_eq!(visible(&app).len(),1,"The previous reply must remain visible during the next turn");
    // A later stream frame contains only new content, not a restored full history.
    let mut latest=window(2,"Antwort auf ja");
    latest.entries[0].message["id"]=json!("next-answer");
    latest.positions=BTreeMap::from([(2,2)]);
    push(&mut app,next.id,latest);
    snapshot.commands[0].state=CommandState::Succeeded;
    snapshot.event_cursor+=1;
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.receive();
    assert_eq!(visible(&app).iter().map(|(_,entry)|
        entry.message["content"][0]["text"].as_str().unwrap()).collect::<Vec<_>>(),
        ["Antwort unter dem Bild","Antwort auf ja"]);
}
