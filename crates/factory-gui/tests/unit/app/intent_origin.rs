use super::*;
use crate::{backend::Event, tests::fixture};

#[test]
fn dependency_response_opens_from_intent_tabs_and_task_details() {
    for details in [false, true] {
        for already_open in [false, true] {
            let mut app = fixture();
            let source = app.snapshot.as_ref().unwrap().tickets[0].clone();
            let mut dependency = source.clone();
            dependency.id = TicketId::new();
            dependency.status = TicketState::Done;
            dependency.execution_command = None;
            if already_open {
                app.remember_task_payload(dependency.clone());
                app.view_intent(dependency.id);
            }
            if details {
                app.active_tab = 0;
                app.set_page(Page::Tasks);
                app.detail = Some(source.id);
            } else {
                app.view_intent(source.id);
            }
            let origin = IntentOrigin::current(&app);
            app.opening_archived_intent = Some((42, dependency.id, dependency.project_id, origin));
            let previous_tabs = app.tabs.len();
            app.backend
                .emit_for_test(Event::OpenArchivedIntent(42, Ok(dependency.clone())));
            app.receive();
            assert_eq!(app.tabs[app.active_tab - 1].intent, Some(dependency.id));
            assert_eq!(app.tabs.len(), previous_tabs + usize::from(!already_open));
            assert_eq!(app.task_payloads[&dependency.id].id, dependency.id);
            assert!(!app
                .snapshot
                .as_ref()
                .unwrap()
                .tickets
                .iter()
                .any(|ticket| { ticket.id == dependency.id }));
        }
    }
}

#[test]
fn dependency_response_does_not_navigate_after_leaving_its_source() {
    for details in [false, true] {
        let mut app = fixture();
        let source = app.snapshot.as_ref().unwrap().tickets[0].clone();
        let mut dependency = source.clone();
        dependency.id = TicketId::new();
        dependency.execution_command = None;
        if details {
            app.set_page(Page::Tasks);
            app.detail = Some(source.id);
        } else {
            app.view_intent(source.id);
        }
        let origin = IntentOrigin::current(&app);
        app.opening_archived_intent = Some((42, dependency.id, dependency.project_id, origin));
        if details {
            app.detail = None;
        } else {
            app.active_tab = 0;
        }
        let previous_tabs = app.tabs.len();
        app.backend
            .emit_for_test(Event::OpenArchivedIntent(42, Ok(dependency.clone())));
        app.receive();
        assert_eq!(app.active_tab, 0);
        assert_eq!(app.tabs.len(), previous_tabs);
        assert!(app.task_payloads.contains_key(&dependency.id));
    }
}
