use super::*;
use crate::conversation;
use factory_protocol::subagents::*;

#[test]
fn actual_footer_menus_select_native_sessions_and_shells_separately_from_attachments() {
    for width in [640., 1100.] {
        let ctx = egui::Context::default();
        let root = CommandId::new();
        let page:SubagentPage=serde_json::from_value(serde_json::json!({
            "count":2,"working":0,"entries":[
                {"session_id":"ses_one","parent_session_id":"ses_main","title":"First task","complete":true,"status":"succeeded"},
                {"session_id":"ses_two","parent_session_id":"ses_main","title":"Second task","complete":true,"status":"succeeded"}],
            "shells":[{"id":"sh_one","session_id":"ses_two","command":"long command","status":"running","output":"","started_unix_ms":1}]
        })).unwrap();
        ctx.data_mut(|d| {
            d.insert_temp(
                conversation::navigation_key(root),
                conversation::NavigationControls {
                    page,
                    selected: None,
                },
            )
        });
        let draw = |events| {
            ctx.run(
                crate::tests::frame_input(egui::vec2(width, 800.), events),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let mut footer = SessionPromptFooter::default();
                        footer.navigation_root = Some(root);
                        footer.offer_attachments = true;
                        session_prompt_bar(ui, root, &mut footer, None, |ui| {
                            ui.label("Prompt");
                        });
                    });
                },
            )
        };
        let rect = |key| ctx.data(|d| d.get_temp::<egui::Rect>(key)).unwrap();
        let click = |key| {
            let pos = rect(key).center();
            let _ = draw(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ]);
            let _ = draw(vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }]);
            let _ = draw(Vec::new());
        };
        let _ = draw(Vec::new());
        let key = conversation::navigation_key(root);
        let agents = rect(key.with("agents"));
        let shells = rect(key.with("shells"));
        let attachments = rect(egui::Id::new("test-session-attachments"));
        assert!(agents.right() < shells.left());
        assert!(shells.right() < attachments.left());
        assert!(agents.width() < 100., "{agents:?}");
        assert!(agents.center().x > width / 2.);
        assert!((agents.center().y - attachments.center().y).abs() < 1.);
        assert!((shells.center().y - attachments.center().y).abs() < 1.);
        assert!(shells.left() - agents.right() <= 13.);
        assert!(attachments.left() - shells.right() <= 13.);
        click(key.with("agents"));
        click(key.with("ses_two"));
        assert!(
            matches!(ctx.data(|d|d.get_temp::<conversation::NavigationAction>(key.with("action"))),
            Some(conversation::NavigationAction::Select(Some(id))) if id=="ses_two")
        );
        click(key.with("shells"));
        click(key.with("sh_one"));
        assert!(
            matches!(ctx.data(|d|d.get_temp::<conversation::NavigationAction>(key.with("action"))),
            Some(conversation::NavigationAction::Shell(id)) if id=="sh_one")
        );
    }
}

#[test]
fn navigation_menus_use_available_height_and_keep_long_titles_compact() {
    for (count, initial_height, expected_scroll) in
        [(2, 800., false), (10, 800., false), (10, 320., true)]
    {
        let ctx = egui::Context::default();
        let root = CommandId::new();
        let key = conversation::navigation_key(root);
        let entries: Vec<_> = (0..count)
            .map(|i| {
                serde_json::json!({
                    "session_id":format!("ses_{i}"),"parent_session_id":"ses_main",
                    "title":"Very long task title ".repeat(20),"complete":true,"status":"succeeded"
                })
            })
            .collect();
        let shells:Vec<_>=(0..count).map(|i|serde_json::json!({
            "id":format!("sh_{i}"),"session_id":"ses_0","command":"long command ".repeat(30),
            "status":"running","output":"","started_unix_ms":1
        })).collect();
        let page = serde_json::from_value(serde_json::json!({
            "count":count,"working":0,"entries":entries,"shells":shells
        }))
        .unwrap();
        ctx.data_mut(|d| {
            d.insert_temp(
                key,
                conversation::NavigationControls {
                    page,
                    selected: Some("ses_0".into()),
                },
            )
        });
        let draw = |height, events| {
            ctx.run(
                crate::tests::frame_input(egui::vec2(640., height), events),
                |ctx| {
                    egui::TopBottomPanel::bottom("composer").show(ctx, |ui| {
                        let mut footer = SessionPromptFooter::default();
                        footer.navigation_root = Some(root);
                        footer.offer_attachments = true;
                        session_prompt_bar_with_action(
                            ui,
                            root,
                            &mut footer,
                            "Nacharbeit anfordern",
                            None,
                            |ui| {
                                ui.label("Prompt");
                            },
                        );
                    });
                },
            )
        };
        let _ = draw(initial_height, vec![]);
        let _ = draw(initial_height, vec![]);
        for menu in ["agents", "shells"] {
            let rect = ctx
                .data(|d| d.get_temp::<egui::Rect>(key.with(menu)))
                .unwrap();
            assert!(rect.width() < 100., "{rect:?}");
            let pos = rect.center();
            for pressed in [true, false] {
                let _ = draw(
                    initial_height,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            let popup_id = ctx
                .data(|d| d.get_temp::<egui::Id>(key.with(format!("{menu}-popup"))))
                .unwrap();
            let geometry = || {
                ctx.data(|d| {
                    d.get_temp::<(bool, egui::Rect)>(egui::Id::new(("test-row-dropdown", popup_id)))
                })
                .unwrap()
            };
            let _ = draw(initial_height, vec![]);
            let (scroll, viewport) = geometry();
            assert_eq!(scroll, expected_scroll, "{menu}: {viewport:?}");
            assert!(viewport.width() <= 260., "{menu}: {viewport:?}");
            assert!(
                viewport.top() >= 0. && viewport.bottom() <= initial_height,
                "{viewport:?}"
            );
            if expected_scroll {
                let _ = draw(800., vec![]);
                let _ = draw(800., vec![]);
                assert!(!geometry().0, "{menu} must grow with the window");
            }
            let _ = draw(
                800.,
                vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                }],
            );
            let _ = draw(initial_height, vec![]);
            let _ = draw(initial_height, vec![]);
        }
    }
}
