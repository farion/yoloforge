use super::*;
use crate::tests::{click_events, fixture, frame_input, frame_text};

#[test]
fn intent_dependency_menu_reads_archived_names_and_only_edits_editable_intents() {
    for (status, editable, online) in [
        (TicketState::Backlog, true, true),
        (TicketState::InProgress, false, true),
        (TicketState::Backlog, true, false),
    ] {
        let mut app = fixture();
        app.online = online;
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        let ticket = &mut snapshot.tickets[0];
        ticket.status = status;
        ticket.execution_command = None;
        let ticket = ticket.clone();
        if editable {
            snapshot.editable_tasks.insert(ticket.id, ticket.revision);
        }
        let dependency = IntentDependency {
            id: TicketId::new(),
            project_id: ticket.project_id,
            revision: Revision(1),
            key: "TEST-41".into(),
            title: "Archived dependency outside the live snapshot".into(),
            status: TicketState::Done,
            integrated: true,
            cycle: false,
        };
        app.view_intent(ticket.id);
        app.tabs[0].intent_settings.value = Some(Some(IntentSettings {
            dependencies: vec![dependency],
            revision: ticket.revision,
            include_project_knowledge: true,
            grill_me: false,
            local_mcps: vec![],
            models: None,
        }));
        let snapshot = app.snapshot.clone().unwrap();
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            ctx.run(frame_input(egui::vec2(1000.0, 900.0), events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.intent_dependency_menu(ui, &snapshot, &ticket);
                });
            })
        };
        draw(&mut app, vec![]);
        let menu = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-intent-dependencies-menu")))
            .unwrap();
        draw(&mut app, click_events(menu.center()));
        for _ in 0..3 {
            draw(&mut app, vec![]);
        }
        let output = draw(&mut app, vec![]);
        assert!(frame_text(&output)
            .iter()
            .any(|text| text.contains("TEST-41 · Archived dependency outside the live snapshot")));
        let (edit, enabled) = ctx
            .data(|d| {
                d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-intent-dependencies-edit"))
            })
            .unwrap();
        assert_eq!(enabled, editable && online);
        assert!(app.settings.pending.is_empty(), "Reading must not write");
        if enabled {
            draw(&mut app, click_events(edit.center()));
            assert!(matches!(app.dialog, Some(Dialog::TaskEditing { id, .. }) if id == ticket.id));
        }
    }
}
