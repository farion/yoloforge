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
