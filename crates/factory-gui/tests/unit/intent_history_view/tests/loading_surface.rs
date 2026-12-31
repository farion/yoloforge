#[test]
fn initial_intent_skeleton_has_transcript_insets_and_a_separate_bottom_prompt() {
    for size in [egui::vec2(480.0, 420.0), egui::vec2(1360.0, 1000.0)] {
        let (mut app, _, _) = setup();
        app.tabs[0].intent_history.presented = false;
        app.tabs[0].intent_history.inputs_loaded = false;
        let ctx = app.backend.context().clone();
        let output = crate::tests::shell_frame(&mut app, size, vec![]);
        let (outer, history, prompt) = ctx
            .data(|data| {
                data.get_temp::<(egui::Rect, egui::Rect, egui::Rect)>(egui::Id::new(
                    "test-conversation-skeleton",
                ))
            })
            .expect("complete loading surface");
        let margin = conversation::SURFACE_INSET;
        assert_eq!(history.left() - outer.left(), margin.left as f32);
        assert_eq!(outer.right() - history.right(), margin.right as f32);
        assert_eq!(history.top() - outer.top(), margin.top as f32);
        assert_eq!(history.left(), prompt.left());
        assert_eq!(history.right(), prompt.right());
        assert!(history.bottom() < prompt.top());
        assert!(prompt.is_positive() && outer.contains_rect(prompt));
        assert!(
            outer.bottom() - prompt.bottom() >= crate::dialogs::SessionPromptFooter::ROW_HEIGHT
        );
        assert!(
            output
                .shapes
                .iter()
                .any(|entry| matches!(&entry.shape,egui::Shape::Rect(rect)
            if rect.rect==prompt)),
            "prompt placeholder must actually be painted"
        );
        assert!(!app.tabs[0].intent_history.presented);
    }
}
