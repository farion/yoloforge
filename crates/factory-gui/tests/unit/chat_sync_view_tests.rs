use super::*;

#[test]
fn receipt_status_keeps_sync_separate_from_agent_activity_and_preserves_errors() {
    crate::i18n::set_language(crate::i18n::Language::German);
    for (state, color, text) in [
        (
            ChatCheckoutPhase::Running,
            crate::app::BLUE,
            "Synchronisierung läuft",
        ),
        (
            ChatCheckoutPhase::Available,
            crate::app::GREEN,
            "Lokal verfügbar",
        ),
        (
            ChatCheckoutPhase::Failed,
            crate::app::RED,
            "Git: Zugriff verweigert",
        ),
    ] {
        let (label, actual) = label(&ChatCheckoutStatus {
            state,
            error: Some("Git: Zugriff verweigert".into()),
        });
        assert_eq!(actual, color);
        assert!(label.contains(text));
    }
}

#[test]
fn compact_footer_renders_sync_next_to_agent_status_and_keeps_full_cause_for_hover() {
    crate::i18n::set_language(crate::i18n::Language::German);
    for width in [360.0, 1200.0] {
        let ctx = egui::Context::default();
        let sync = ChatCheckoutStatus {
            state: ChatCheckoutPhase::Failed,
            error: Some("Git: Zugriff verweigert".into()),
        };
        let sync_label = label(&sync).0;
        let expected = format!("Fertig · {sync_label} · Model / Provider");
        let mut footer = crate::dialogs::SessionPromptFooter::default();
        footer.status = Some(("Fertig".into(), crate::app::GREEN));
        footer.sync_status = Some(label(&sync));
        footer.details = "Model / Provider".into();
        let output = ctx.run(
            crate::tests::frame_input(egui::vec2(width, 180.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| footer.ensure_visible(ui));
            },
        );
        assert!(
            output
                .shapes
                .iter()
                .any(|shape| matches!(&shape.shape,egui::Shape::Text(text)
            if text.galley.text()==expected)),
            "Full status remains in the single tooltip-capable footer label"
        );
        footer.paint(false);
    }
}
