use super::*;
use crate::backend::Event;
use serde_json::json;

fn deletion(app: &mut App, id: TicketId) -> u64 {
    app.write(
        "Intent löschen",
        "DELETE",
        format!("/v1/tasks/{id}/intent"),
        json!({"request_id": RequestId::new()}),
    )
}

fn confirm(app: &mut App, request: u64, id: TicketId) {
    app.backend.emit_for_test(Event::Request(
        request,
        Ok(json!({"id": id, "status": "cancelled"})),
    ));
    app.receive();
}

#[test]
fn intent_deletion_closes_all_matching_tabs_and_preserves_other_tabs() {
    for selected_deleted in [true, false] {
        let mut app = crate::tests::fixture();
        let id = app.snapshot.as_ref().unwrap().tickets[0].id;
        app.view_intent(id);
        app.open_direct_tab(
            app.settings.project.unwrap(),
            CommandId::new(),
            None,
            "Second intent view".into(),
        );
        app.tabs[1].intent = Some(id);
        let other = CommandId::new();
        app.open_direct_tab(app.settings.project.unwrap(), other, None, "Other".into());
        app.active_tab = if selected_deleted { 2 } else { 3 };
        app.detail = Some(id);
        let request = deletion(&mut app, id);
        assert_eq!(app.tabs.len(), 3, "Wait for server confirmation");
        confirm(&mut app, request, id);
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[0].direct_id, Some(other));
        assert_eq!(app.active_tab, usize::from(!selected_deleted));
        assert_eq!(app.detail, None);
        app.remember_workspace(true);
        app.restore_workspace();
        assert_eq!(app.tabs.len(), 1, "Deleted tabs must not return on restore");
        assert_eq!(app.tabs[0].direct_id, Some(other));
    }
}

#[test]
fn intent_deletion_rejection_keeps_the_open_intent() {
    let mut app = crate::tests::fixture();
    let id = app.snapshot.as_ref().unwrap().tickets[0].id;
    app.view_intent(id);
    let request = deletion(&mut app, id);
    app.backend.emit_for_test(Event::Request(
        request,
        Err(Failure {
            message: "Revision conflict".into(),
            uncertain: false,
        }),
    ));
    app.receive();
    assert_eq!(app.active_tab, 1);
    assert_eq!(app.tabs[0].intent, Some(id));
    assert!(app
        .snapshot
        .as_ref()
        .unwrap()
        .tickets
        .iter()
        .any(|t| t.id == id));
}

#[test]
fn intent_deletion_ignores_late_contexts_and_view_failures_before_the_next_frame() {
    let mut app = crate::tests::fixture();
    let snapshot = app.snapshot.as_ref().unwrap();
    let stale_view = crate::scroll_window::tests::page(snapshot, 100);
    let ticket = snapshot.tickets[0].clone();
    let id = ticket.id;
    let context = desktop_reads::IntentContext {
        intent: desktop_reads::IntentRow::from_ticket(&ticket),
        workspaces: Default::default(),
        integration_pending: false,
        commands: snapshot.commands.clone(),
        streams: snapshot.streams.clone(),
        questions: vec![],
        next_before: None,
        problem: None,
        runner_offline: false,
        integration: None,
        review_outcomes: Default::default(),
    };
    app.view_intent(id);
    let query = desktop_reads::ViewQuery {
        view: "intent".into(),
        intent: Some(id),
        ..Default::default()
    };
    app.backend.set_desktop_scope(query.clone());
    let request = deletion(&mut app, id);
    confirm(&mut app, request, id);
    let notices = app.notices.len();
    app.backend
        .emit_for_test(Event::DesktopView(query.clone(), stale_view, vec![]));
    app.backend
        .emit_for_test(Event::IntentContext(id, Ok(context.clone())));
    app.backend
        .emit_for_test(Event::IntentPhaseRefresh(id, Ok(Box::new(context))));
    app.backend
        .emit_for_test(Event::IntentDocument(id, Err("late 404".into())));
    app.backend.emit_for_test(Event::DesktopViewFailed(
        query,
        factory_protocol::client::ClientError::Http {
            status: 404u16.try_into().unwrap(),
            code: Some(factory_protocol::ErrorCode::NotFound),
            current_revision: None,
            detail: Some("/v1/desktop/view: Requested aggregate not found".into()),
        },
    ));
    app.receive();
    assert!(!app
        .snapshot
        .as_ref()
        .unwrap()
        .tickets
        .iter()
        .any(|t| t.id == id));
    assert!(app.tabs.is_empty());
    assert!(!app.intent_context_errors.contains_key(&id));
    assert!(!app.intent_context_pending.contains(&id));
    assert!(app.desktop_view_error.is_none());
    assert_eq!(
        app.notices.len(),
        notices,
        "No error for a confirmed deletion"
    );
    crate::tests::shell_frame(&mut app, egui::vec2(1340.0, 900.0), vec![]);
    assert!(!app
        .backend
        .desktop_query_is_current(&desktop_reads::ViewQuery {
            view: "intent".into(),
            intent: Some(id),
            ..Default::default()
        }));
}
