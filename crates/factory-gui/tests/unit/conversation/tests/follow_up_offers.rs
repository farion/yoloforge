#[test]
fn six_follow_up_links_open_their_own_forms_and_restore_receipts_in_any_order() {
    use super::*;
    use factory_protocol::directs::Direct;
    use serde_json::json;

    let mut app = crate::tests::fixture();
    app.online = true;
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    let direct: Direct = serde_json::from_value(json!({
        "id":CommandId::new(), "project_id":app.settings.project.unwrap(), "state":"open",
        "created_unix_ms":1, "current_command_id":command, "root_command_id":command,
        "preparation_failed":false
    }))
    .unwrap();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).directs = vec![direct.clone()];
    app.open_direct(&direct);
    let link = "[Folge-Intent erstellen](yoloforge://direct/follow-up)";
    let entries = [0, 1].map(|n| {
        let body = (0..3)
            .map(|i| format!("Auftrag {}\n\n{link}", n * 3 + i))
            .collect::<Vec<_>>()
            .join("\n\n");
        Arc::new(ArchivedMessage {
            sequence: n + 1,
            sample_revision: 1,
            captured_unix_ms: n + 1,
            message: json!({"id":format!("answer{n}"),"type":"assistant","finish":"stop",
                "content":[{"type":"text","text":body}]}),
        })
    });
    app.tabs[app.active_tab - 1]
        .archives
        .insert(command, entries.to_vec());
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(820., 1200.), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for entry in &entries {
                        ui.push_id(entry.sequence, |ui| {
                            message_content(ui, app, command, entry, false, None, true, false)
                        });
                    }
                });
            },
        )
    };
    let mut remaining = vec![0, 1, 2, 3, 4, 5];
    for i in [4, 2, 0, 3, 1, 5] {
        let output = draw(&mut app, vec![]);
        let links = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t)
                    if t.galley.text() == crate::tr!("Folge-Intent erstellen …") =>
                {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(links.len(), remaining.len());
        let slot = remaining.iter().position(|&n| n == i).unwrap();
        let pos = links[slot];
        let click = |pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        draw(&mut app, vec![egui::Event::PointerMoved(pos), click(true)]);
        draw(&mut app, vec![click(false)]);
        let Some(crate::dialogs::Dialog::Task(task)) = app.dialog.take() else {
            panic!("form {i}")
        };
        assert_eq!(task.draft.prompt, format!("Auftrag {i}"));
        let key = task.direct_action.unwrap();
        assert_eq!(
            key.2,
            factory_protocol::directs::follow_up_key(&format!("answer{}", i / 3), i % 3, 3)
        );
        let ticket = factory_core::TicketId::new();
        crate::directs::confirmed_follow_up(
            &mut app,
            &key,
            &json!({"id":ticket,"title":format!("Ticket {i}")}),
        );
        let chat = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0];
        *chat = serde_json::from_value(serde_json::to_value(&*chat).unwrap()).unwrap();
        assert_eq!(chat.follow_ups[&key.2].ticket_id, ticket);
        remaining.remove(slot);
    }
    let output = draw(&mut app, vec![]);
    let titles = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains("Ticket ") => Some(t.galley.text()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(titles.len(), 6);
    for (i, title) in titles.iter().enumerate() {
        assert!(title.contains(&format!("Ticket {i}")));
    }
}
