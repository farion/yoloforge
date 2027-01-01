include!("tests/preview_metadata_receipts_never_replace_native_text_with_a_permanent_loader.rs");
include!("tests/canonical_states_and_integration.rs");
include!("tests/card_explanations.rs");
include!("tests/validation_actor.rs");
include!(
    "tests/unreachable_publication_runner_has_short_pill_and_full_blocker_not_git_activity.rs"
);
include!("tests/waiting_and_visibility.rs");
include!("tests/intent_order_and_relations.rs");
include!("tests/overview_cards_are_in_place_on_reflow_and_on_return.rs");
include!("tests/overview_loading_and_attention.rs");
include!("tests/overview_scrolls_at_the_edges_with_compact_canvas_insets.rs");
include!("tests/task_tiles_and_previews.rs");
include!("tests/working_waiting_and_error_cards_paint_at_their_click_target_during_animation.rs");

#[test]
fn activity_preview_applies_stream_revisions_without_archive_reads() {
    let mut app = crate::tests::fixture();
    let id = app.snapshot.as_ref().unwrap().commands[0].id;
    let preview = app.factory_flow.activity.entry(id).or_default();
    preview.sources = vec![id];
    preview.request = Some(1);
    let frame = |seq: u64, name: &str| factory_protocol::ArchiveWindow {
        entries: vec![ArchivedMessage {
            sequence: seq,
            sample_revision: seq,
            captured_unix_ms: seq,
            message: serde_json::json!({"id":name,"type":"assistant","content":[{"type":"text","text":seq.to_string()}]}),
        }],
        positions: BTreeMap::new(),
        status: None,
        next_after: seq,
        next_before: None,
        latest_sequence: seq,
        more_newer: false,
    };
    receive_activity(&mut app, id, 1, Ok(vec![(id, frame(1, "a"))]));
    for (seq, name) in [(4, "a"), (2, "b"), (3, "a")] {
        app.archive_event(Some(&factory_protocol::FactoryEvent {
            sequence: seq,
            kind: "archive.updated".into(),
            aggregate_id: id.to_string(),
            created_unix_ms: seq,
            payload: serde_json::json!({"archive":frame(seq,name)}),
        }));
    }
    let preview = &app.factory_flow.activity[&id];
    assert!(!preview.dirty);
    assert_eq!(preview.revisions, vec![(id, 4)]);
    assert_eq!(
        preview
            .entries
            .iter()
            .map(|(_, m)| m.sequence)
            .collect::<Vec<_>>(),
        [2, 4]
    );
}

#[test]
fn activity_preview_keeps_matching_events_during_reads_and_reconciles_on_reconnect() {
    let mut app = crate::tests::fixture();
    let id = app.snapshot.as_ref().unwrap().commands[0].id;
    let previous = CommandId::new();
    let preview = app.factory_flow.activity.entry(id).or_default();
    preview.sources = vec![id, previous];
    preview.request = Some(1);
    app.factory_flow.archive_changed(Some(CommandId::new()));
    assert!(!app.factory_flow.activity[&id].dirty);
    app.factory_flow.archive_changed(Some(previous));
    receive_activity(&mut app, id, 1, Ok(vec![]));
    assert!(app.factory_flow.activity[&id].dirty);
    app.factory_flow.activity.get_mut(&id).unwrap().dirty = false;
    app.archive_event(None);
    assert!(app.factory_flow.activity[&id].dirty);
}
