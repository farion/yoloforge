#[test]
fn intent_turn_marker_shares_the_model_footer_instead_of_creating_an_icon_row() {
    let (mut app, _, root) = setup();
    let reply = Arc::new(ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":"reply","type":"assistant","text":"Original answer","finish":"stop",
            "model":{"id":"native-model"},"time":{"created":1000,"completed":2000},"tokens":{"output":40}}),
    });
    let idle = Arc::new(ArchivedMessage {
        sequence: 2,
        sample_revision: 1,
        captured_unix_ms: 2,
        message: json!({"id":"idle-marker","type":"idle","outcome":"succeeded","time":{"created":2001}}),
    });
    app.tabs[0].archives.insert(root, vec![reply, idle]);
    app.tabs[0].follow = false;
    let output = crate::tests::shell_frame(&mut app, egui::vec2(1360., 900.), vec![]);
    let text = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(text) => Some(text),
            _ => None,
        })
        .collect::<Vec<_>>();
    let footer = text
        .iter()
        .find(|text| text.galley.text().starts_with("native-model"))
        .expect("model footer");
    assert!(
        text.iter().any(
            |text| text.galley.text() == egui_phosphor::regular::CHECK_CIRCLE
                && (text.pos.y - footer.pos.y).abs() <= 3.0
        ),
        "turn icon must share the footer baseline"
    );
    assert!(!app.tabs[0]
        .intent_history
        .layout
        .contains(&egui::Id::new(("intent-message", "idle-marker"))));
    assert_eq!(
        app.tabs[0].archives[&root].len(),
        2,
        "native archive stays unchanged"
    );
}
