use super::*;
use crate::backend::ArchiveRead;

#[test]
fn failed_chat_view_shows_the_current_error_instead_of_waiting_for_history() {
    let mut app = crate::tests::fixture();
    let id = CommandId::new();
    app.open_direct_tab(app.settings.project.unwrap(), id, None, "Chat".into());
    let query = factory_protocol::desktop_reads::ViewQuery {
        view: "intent".into(),
        direct: Some(id),
        ..Default::default()
    };
    app.backend.set_desktop_scope(query.clone());
    app.desktop_view_error = Some((query, "HTTP 404 /v1/desktop/view".into()));
    let ctx = app.backend.context().clone();
    let render = |app: &mut App| {
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.session_content(ui, 0));
        });
        output.shapes.iter().any(|entry| {
            matches!(&entry.shape,
            egui::Shape::Text(text) if text.galley.text().contains("/v1/desktop/view"))
        })
    };
    assert!(render(&mut app));
    app.backend.set_desktop_scope(Default::default());
    assert!(!render(&mut app));
}

#[test]
fn intent_loading_native_history_has_skeleton_with_preview_and_prompt_but_not_on_refresh() {
    assert_initial_history_replaces_preview(true);
}

#[test]
fn switching_native_session_shows_only_skeleton_until_initial_read_completes() {
    assert_initial_history_replaces_preview(false);
}

fn assert_initial_history_replaces_preview(awaiting_session: bool) {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let id = snapshot.tickets[0].id;
    let root = snapshot.commands[0].session_root();
    app.view_intent(id);
    app.session_context_loaded.insert(root);
    let tab = &mut app.tabs[0];
    tab.awaiting_session = awaiting_session;
    tab.scroll_to_end = true;
    tab.history_prepended = true;
    tab.loading.insert(root, (10, ArchiveRead::Latest));
    tab.archives.insert(
        root,
        vec![std::sync::Arc::new(factory_core::ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 1,
            message: serde_json::json!({"id":"preview","type":"assistant","text":"old preview"}),
        })],
    );
    let ctx = app.backend.context().clone();
    let render = |app: &mut App| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(1000., 800.), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.session_content(ui, 0));
            },
        )
    };
    let skeleton = |output: &egui::FullOutput| {
        output.shapes.iter().any(|entry| {
            matches!(&entry.shape,egui::Shape::Rect(rect) if (43..=53).contains(&rect.fill.r())
            && rect.fill.g()==rect.fill.r()+5 && rect.fill.b()==rect.fill.r()+12)
        })
    };
    fn preview_visible(shape: &egui::Shape) -> bool {
        match shape {
            egui::Shape::Text(text) => text.galley.text().contains("old preview"),
            egui::Shape::Vec(shapes) => shapes.iter().any(preview_visible),
            _ => false,
        }
    }
    let loading = render(&mut app);
    assert!(
        skeleton(&loading),
        "Neither prompt nor preview proves a completed archive read"
    );
    assert!(
        !loading
            .shapes
            .iter()
            .any(|entry| preview_visible(&entry.shape)),
        "Initial loading must replace the transcript, not paint a transparent skeleton over it"
    );
    assert!(
        app.tabs[0].scroll_to_end && app.tabs[0].history_prepended,
        "Loading must not consume scroll requests for the pending document"
    );
    app.tabs[0].initialized.insert(root);
    app.tabs[0].awaiting_session = false;
    let loaded = render(&mut app);
    assert!(
        !skeleton(&loaded),
        "A background read must keep loaded content visible"
    );
    assert!(
        loaded
            .shapes
            .iter()
            .any(|entry| preview_visible(&entry.shape)),
        "A completed initial read must publish the transcript even during a background refresh"
    );
    assert!(!app.tabs[0].scroll_to_end && !app.tabs[0].history_prepended);
}
