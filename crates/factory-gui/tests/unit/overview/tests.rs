include!("tests/preview_metadata_receipts_never_replace_native_text_with_a_permanent_loader.rs");
include!("tests/unreachable_publication_runner_has_short_pill_and_full_blocker_not_git_activity.rs");
include!("tests/overview_cards_are_in_place_on_reflow_and_on_return.rs");
include!("tests/overview_scrolls_at_the_edges_with_compact_canvas_insets.rs");
include!("tests/working_waiting_and_error_cards_paint_at_their_click_target_during_animation.rs");

#[test]
fn activity_preview_keeps_matching_events_during_reads_and_reconciles_on_reconnect() {
    let mut app=crate::tests::fixture();
    let id=app.snapshot.as_ref().unwrap().commands[0].id;
    let previous=CommandId::new();
    let preview=app.factory_flow.activity.entry(id).or_default();
    preview.sources=vec![id,previous];
    preview.request=Some(1);
    app.factory_flow.archive_changed(Some(CommandId::new()));
    assert!(!app.factory_flow.activity[&id].dirty);
    app.factory_flow.archive_changed(Some(previous));
    receive_activity(&mut app,id,1,Ok(vec![]));
    assert!(app.factory_flow.activity[&id].dirty);
    app.factory_flow.activity.get_mut(&id).unwrap().dirty=false;
    app.archive_event(None);
    assert!(app.factory_flow.activity[&id].dirty);
}
