use super::*;
use crate::backend::ArchiveRead;

#[test]
fn intent_loading_native_history_has_skeleton_with_preview_and_prompt_but_not_on_refresh() {
    let mut app=crate::tests::fixture();
    let snapshot=std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let id=snapshot.tickets[0].id;
    let root=snapshot.commands[0].session_root();
    app.view_intent(id);
    app.session_context_loaded.insert(root);
    let tab=&mut app.tabs[0];
    tab.awaiting_session=true;
    tab.loading.insert(root,(10,ArchiveRead::Latest));
    tab.archives.insert(root,vec![std::sync::Arc::new(factory_core::ArchivedMessage {
        sequence:1,sample_revision:1,captured_unix_ms:1,
        message:serde_json::json!({"id":"preview","type":"assistant","text":"old preview"}),
    })]);
    let ctx=app.backend.context().clone();
    let render=|app:&mut App|ctx.run(egui::RawInput {
        screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,800.))),
        ..Default::default()
    },|ctx| {egui::CentralPanel::default().show(ctx,|ui|app.session_content(ui,0));});
    let skeleton=|output:&egui::FullOutput|output.shapes.iter().any(|entry|
        matches!(&entry.shape,egui::Shape::Rect(rect) if (43..=53).contains(&rect.fill.r())
            && rect.fill.g()==rect.fill.r()+5 && rect.fill.b()==rect.fill.r()+12));
    assert!(skeleton(&render(&mut app)),"Neither prompt nor preview proves a completed archive read");
    app.tabs[0].initialized.insert(root);
    assert!(!skeleton(&render(&mut app)),"A background read must keep loaded content visible");
}
