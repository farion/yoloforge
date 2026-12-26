use super::*;
use crate::conversation;
use factory_protocol::subagents::*;

#[test]
fn actual_footer_menus_select_native_sessions_and_shells_separately_from_attachments() {
    for width in [640.,1100.] {
        let ctx=egui::Context::default();
        let root=CommandId::new();
        let page:SubagentPage=serde_json::from_value(serde_json::json!({
            "count":2,"working":0,"entries":[
                {"session_id":"ses_one","parent_session_id":"ses_main","title":"First task","complete":true,"status":"succeeded"},
                {"session_id":"ses_two","parent_session_id":"ses_main","title":"Second task","complete":true,"status":"succeeded"}],
            "shells":[{"id":"sh_one","session_id":"ses_two","command":"long command","status":"running","output":"","started_unix_ms":1}]
        })).unwrap();
        ctx.data_mut(|d|d.insert_temp(conversation::navigation_key(root),
            conversation::NavigationControls {root,page,selected:None}));
        let draw=|events|ctx.run(egui::RawInput {events,
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(width,800.))),
            ..Default::default()},|ctx| {
            egui::CentralPanel::default().show(ctx,|ui|{
                let mut footer=SessionPromptFooter::default();
                footer.navigation_root=Some(root);footer.offer_attachments=true;
                session_prompt_bar(ui,root,&mut footer,None,|ui|{ui.label("Prompt");});
            });
        });
        let rect=|key|ctx.data(|d|d.get_temp::<egui::Rect>(key)).unwrap();
        let click=|key| {
            let pos=rect(key).center();
            let _=draw(vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton {
                pos,button:egui::PointerButton::Primary,pressed:true,modifiers:Default::default()}]);
            let _=draw(vec![egui::Event::PointerButton {pos,button:egui::PointerButton::Primary,
                pressed:false,modifiers:Default::default()}]);
            let _=draw(Vec::new());
        };
        let _=draw(Vec::new());
        let key=conversation::navigation_key(root);
        let agents=rect(key.with("agents"));
        let shells=rect(key.with("shells"));
        let attachments=rect(egui::Id::new("test-session-attachments"));
        assert!(shells.right()<agents.left());
        assert!(agents.right()<attachments.left());
        assert!(agents.center().x>width/2.);
        click(key.with("agents"));
        click(key.with("ses_two"));
        assert!(matches!(ctx.data(|d|d.get_temp::<conversation::NavigationAction>(key.with("action"))),
            Some(conversation::NavigationAction::Select(Some(id))) if id=="ses_two"));
        click(key.with("shells"));
        click(key.with("sh_one"));
        assert!(matches!(ctx.data(|d|d.get_temp::<conversation::NavigationAction>(key.with("action"))),
            Some(conversation::NavigationAction::Shell(id)) if id=="sh_one"));
    }
}
