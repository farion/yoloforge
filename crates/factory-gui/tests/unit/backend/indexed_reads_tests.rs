use super::*;
use factory_protocol::desktop_reads::{PageCursor, ViewQuery};

#[tokio::test]
async fn overview_reads_one_complete_response_and_refresh_replaces_membership() {
    let snapshot = crate::scroll_window::tests::snapshot();
    let query = ViewQuery {
        view: "overview".into(),
        project: Some(ProjectId::new()),
        ..Default::default()
    };
    let older = CommandId::new();
    let mut requests = Vec::new();
    let mut complete = crate::scroll_window::tests::page(&snapshot, 25);
    for high in (50..=150).step_by(25) {
        complete
            .rows
            .extend(crate::scroll_window::tests::page(&snapshot, high).rows);
    }
    complete
        .rows
        .sort_by_key(|row| std::cmp::Reverse((row.created_unix_ms, row.id)));
    let oldest = complete.rows.last().unwrap().id;
    complete
        .snapshot
        .intent_routing_commands
        .insert(oldest, older);
    let activity = desktop_reads::IntegrationPreview {
        command: Some(older),
        git_commands: vec!["$ git merge-tree base source".into()],
        runner: None,
    };
    complete
        .snapshot
        .intent_integration_activity
        .insert(oldest, activity.clone());
    complete.next = None;
    complete.previous = None;
    let (board, _) = read_desktop_view(&query, |request| {
        requests.push(request);
        std::future::ready(Ok((complete.clone(), None)))
    })
    .await
    .unwrap();
    assert_eq!(board.rows.len(), 150);
    assert!(board.rows.iter().any(|row| row.id == oldest));
    assert_eq!(board.snapshot.intent_routing_commands[&oldest], older);
    assert_eq!(
        board.snapshot.intent_integration_activity[&oldest],
        activity
    );
    assert!(board.next.is_none() && board.previous.is_none());
    assert_eq!(requests, [query.clone()]);
    let mut window = crate::scroll_window::Window::default();
    assert_eq!(window.receive(&query, board).rows.len(), 150);
    complete.rows.retain(|row| row.id != oldest);
    complete.snapshot.intent_routing_commands.remove(&oldest);
    complete
        .snapshot
        .intent_integration_activity
        .remove(&oldest);
    let (refresh, _) =
        read_desktop_view(&query, |_| std::future::ready(Ok((complete.clone(), None))))
            .await
            .unwrap();
    let refreshed = window.receive(&query, refresh);
    assert_eq!(refreshed.rows.len(), 149);
    assert!(!refreshed.rows.iter().any(|row| row.id == oldest));
    assert!(!refreshed
        .snapshot
        .intent_routing_commands
        .contains_key(&oldest));
    assert!(!refreshed
        .snapshot
        .intent_integration_activity
        .contains_key(&oldest));
}

#[test]
fn picker_resolves_all_unmarked_projects_independently_of_the_active_project() {
    use factory_protocol::desktop_reads::ProjectPickerEntry;

    let app = crate::tests::fixture();
    let snapshot = app.snapshot.as_ref().unwrap();
    let mut view = crate::scroll_window::tests::page(snapshot, 100);
    let active = view.snapshot.projects[0].id;
    let mut other = view.snapshot.projects[0].clone();
    other.id = ProjectId::new();
    other.logo = None;
    view.snapshot.projects.push(other.clone());

    let mut details = std::collections::BTreeMap::new();
    assert_eq!(
        missing_project_details(&view, Some(active), &details),
        [active, other.id]
    );
    assert_eq!(
        missing_project_details(&view, Some(other.id), &details),
        [active, other.id]
    );

    other.logo = Some(ProjectLogo {
        png_base64: "other-logo".into(),
    });
    details.insert(other.id, other.clone());
    assert_eq!(
        missing_project_details(&view, Some(active), &details),
        [active]
    );
    attach_project_details(&mut view.snapshot.projects, &details);
    assert_eq!(view.snapshot.projects[1].logo, other.logo);

    view.snapshot.projects[1].revision.0 += 1;
    assert_eq!(
        missing_project_details(&view, Some(active), &details),
        [active, other.id]
    );
    view.project_picker
        .insert(other.id, ProjectPickerEntry::default());
    assert_eq!(
        missing_project_details(&view, Some(active), &details),
        [active]
    );
}

#[test]
fn overview_keeps_selected_project_details_without_a_content_project_filter() {
    let app = crate::tests::fixture();
    let first = app.snapshot.as_ref().unwrap().projects[0].clone();
    let mut selected = first.clone();
    selected.id = ProjectId::new();
    selected.logo = Some(ProjectLogo {
        png_base64: "selected-logo".into(),
    });
    let details = std::collections::BTreeMap::from([(selected.id, selected.clone())]);
    let mut metadata = selected.clone();
    metadata.logo = None;
    metadata.repository.clear();
    let mut projects = vec![first, metadata];
    let query = ViewQuery {
        view: "overview".into(),
        project: None,
        navigation_project: Some(selected.id),
        ..Default::default()
    };
    assert_eq!(
        selected_project_for_view(&query, &projects),
        Some(selected.id)
    );
    attach_project_details(&mut projects, &details);
    assert_eq!(projects[1], selected);
    projects[1].revision.0 += 1;
    projects[1].logo = None;
    attach_project_details(&mut projects, &details);
    assert!(
        projects[1].logo.is_none(),
        "A newer revision may explicitly remove artwork"
    );
}

#[test]
fn selected_intent_poll_updates_and_clears_offline_restart() {
    let mut app = crate::tests::fixture();
    let snapshot = (**app.snapshot.as_ref().unwrap()).clone();
    let mut response = crate::scroll_window::tests::page(&snapshot, 100);
    let ticket = response.rows[0].id;
    let query = ViewQuery {
        view: "intent".into(),
        intent: Some(ticket),
        ..Default::default()
    };
    app.backend.set_desktop_scope(query.clone());
    response.runner_offline = true;
    response.rows[0].revision = Revision(7);
    app.backend
        .emit_for_test(Event::DesktopView(query.clone(), response.clone(), vec![]));
    app.receive();
    assert_eq!(
        app.offline_restart_revisions.get(&ticket),
        Some(&Revision(7))
    );
    response.runner_offline = false;
    app.backend
        .emit_for_test(Event::DesktopView(query, response, vec![]));
    app.receive();
    assert!(!app.offline_restart_revisions.contains_key(&ticket));
}

#[test]
fn skeleton_selection_gate_rejects_delayed_views_and_keeps_background_content() {
    let mut app = crate::tests::fixture();
    app.fixture_snapshot_mut()
        .server_capabilities
        .push(factory_protocol::desktop_reads::CAPABILITY.into());
    let ctx = app.backend.context().clone();
    let loading = egui::Id::new("test-view-loading");
    let draw = |app: &mut crate::app::App| {
        crate::tests::shell_frame(app, egui::vec2(1000.0, 720.0), vec![]);
        ctx.data(|d| d.get_temp::<bool>(loading)).unwrap()
    };
    assert!(
        draw(&mut app),
        "first frame must not render the previous snapshot"
    );
    for change in 0..6 {
        let previous = app.backend.desktop_scope.borrow().clone();
        let snapshot = (**app.snapshot.as_ref().unwrap()).clone();
        let response = crate::scroll_window::tests::page(&snapshot, 100);
        app.backend.emit_for_test(Event::DesktopView(
            previous.clone(),
            response.clone(),
            vec![],
        ));
        app.receive();
        assert!(!draw(&mut app), "matching responses replace the skeleton");
        assert!(
            !draw(&mut app),
            "background refresh must not flash a skeleton"
        );
        match change {
            0 => app.query = "new search".into(),
            1 => app.task_filter = 1,
            2 => app.set_page(crate::model::Page::Sessions),
            3 => app.sessions_closed = true,
            4 => app.set_page(crate::model::Page::Overview),
            _ => {
                let mut project = snapshot.projects[0].clone();
                project.id = ProjectId::new();
                app.fixture_snapshot_mut().projects.push(project.clone());
                app.set_project(Some(project.id));
            }
        }
        assert!(
            draw(&mut app),
            "changed selection must show placeholders on its first frame"
        );
        app.backend
            .emit_for_test(Event::DesktopView(previous, response, vec![]));
        app.receive();
        assert!(
            draw(&mut app),
            "late response must not dismiss the current selection's placeholder"
        );
    }
}

#[test]
fn lazy_scroll_queued_responses_cannot_replace_a_newer_filter() {
    let mut app = crate::tests::fixture();
    let snapshot = (**app.snapshot.as_ref().unwrap()).clone();
    let old = ViewQuery {
        view: "tasks".into(),
        ..Default::default()
    };
    let current = ViewQuery {
        q: "new filter".into(),
        ..old.clone()
    };
    app.backend.set_desktop_scope(current.clone());
    let mut stale = crate::scroll_window::tests::page(&snapshot, 100);
    stale.snapshot.server_version = "stale response".into();
    stale.navigation = Some(factory_protocol::desktop_reads::NavigationCounts {
        project_id: snapshot.projects[0].id,
        intents: 999,
        ..Default::default()
    });
    app.backend
        .emit_for_test(Event::DesktopView(old, stale, vec![]));
    app.receive();
    assert!(app.desktop_window.is_none());
    assert!(
        app.navigation_counts.is_none(),
        "Stale views must not overwrite navigation totals"
    );
    assert_ne!(
        app.snapshot.as_ref().unwrap().server_version,
        "stale response"
    );
    assert!(app.backend.desktop_pending);
    assert!(app.backend.desktop_query_is_current(&current));
}

#[test]
fn lazy_scroll_visible_page_refresh_is_scoped_and_not_repeated_each_frame() {
    let mut backend = Backend::new(egui::Context::default());
    let head = ViewQuery {
        project: Some(ProjectId::new()),
        view: "tasks".into(),
        ..Default::default()
    };
    backend.set_desktop_scope(head.clone());
    backend.desktop_loaded();
    backend.next_desktop_page(
        Some(PageCursor {
            sort_key: 42,
            id: TicketId::new().to_string(),
        }),
        None,
    );
    backend.desktop_loaded();
    backend.revisit_desktop_page(head.clone());
    assert!(backend.desktop_query_is_current(&head));
    backend.desktop_loaded();
    let mut observer = backend.desktop_scope.subscribe();
    observer.borrow_and_update();
    backend.revisit_desktop_page(head.clone());
    backend.revisit_desktop_page(ViewQuery {
        q: "other scope".into(),
        ..head
    });
    assert!(
        !observer.has_changed().unwrap(),
        "No reload on every render and no stale-scope requests"
    );
}

#[test]
fn indexed_page_cursor_survives_frames_but_not_filter_or_server_changes() {
    let mut backend = Backend::new(egui::Context::default());
    let query = ViewQuery {
        project: Some(ProjectId::new()),
        view: "tasks".into(),
        ..Default::default()
    };
    backend.set_desktop_scope(query.clone());
    backend.desktop_loaded();
    let cursor = PageCursor {
        sort_key: 42,
        id: TicketId::new().to_string(),
    };
    backend.next_desktop_page(Some(cursor.clone()), None);
    backend.next_desktop_page(
        Some(PageCursor {
            sort_key: 1,
            id: TicketId::new().to_string(),
        }),
        None,
    );
    backend.set_desktop_scope(query.clone());
    assert_eq!(
        backend.desktop_scope.borrow().before_id,
        Some(cursor.id.clone())
    );
    backend.desktop_loaded();
    backend.previous_desktop_page(cursor.clone());
    assert!(backend.desktop_scope.borrow().reverse);
    assert_eq!(backend.desktop_scope.borrow().before_id, Some(cursor.id));
    backend.set_desktop_scope(query.clone());
    assert!(
        backend.desktop_scope.borrow().reverse,
        "Frames must preserve the newer-page cursor too"
    );
    backend.desktop_loaded();
    backend.next_desktop_page(None, Some(12));
    let changed = ViewQuery {
        q: "different".into(),
        ..query
    };
    backend.set_desktop_scope(changed.clone());
    assert_eq!(*backend.desktop_scope.borrow(), changed);
    assert!(backend.desktop_pending);
    backend.disconnect();
    assert_eq!(*backend.desktop_scope.borrow(), ViewQuery::default());
}

#[test]
fn indexed_changes_ignore_other_projects_and_other_open_sessions() {
    let project = ProjectId::new();
    let root = CommandId::new();
    let query = ViewQuery {
        project: Some(project),
        session: Some(root),
        ..Default::default()
    };
    let mut event = FactoryEvent {
        sequence: 1,
        kind: "command.updated".into(),
        aggregate_id: CommandId::new().to_string(),
        created_unix_ms: 1,
        payload: serde_json::json!({"project_id":ProjectId::new(),"root_command_id":root}),
    };
    assert!(!desktop_event_relevant(&query, &event));
    event.payload["project_id"] = serde_json::json!(project);
    assert!(desktop_event_relevant(&query, &event));
    event.payload["root_command_id"] = serde_json::json!(CommandId::new());
    assert!(!desktop_event_relevant(&query, &event));
    event.kind = "project.updated".into();
    assert!(
        desktop_event_relevant(&query, &event),
        "Project selection metadata must refresh"
    );
    event.kind = "unknown".into();
    event.payload = serde_json::Value::Null;
    assert!(
        desktop_event_relevant(&query, &event),
        "Unknown scope is invalidated conservatively"
    );
}

#[tokio::test]
async fn indexed_client_never_falls_back_to_full_snapshot_on_old_server() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            request.push(byte[0]);
        }
        let header = String::from_utf8(request).unwrap();
        assert!(header.starts_with("POST /v1/desktop/view HTTP/1.1\r\n"));
        let length = header
            .lines()
            .find_map(|line| {
                line.to_ascii_lowercase()
                    .strip_prefix("content-length: ")
                    .and_then(|value| value.parse::<usize>().ok())
            })
            .unwrap();
        let mut body = vec![0; length];
        stream.read_exact(&mut body).unwrap();
        let query: ViewQuery = serde_json::from_slice(&body).unwrap();
        assert_eq!(query.view, "tasks");
        stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .unwrap();
    });
    let client = FactoryClient::new_desktop(
        &endpoint,
        "indexed-test-token-at-least-32-bytes",
        RequestId::new(),
    )
    .unwrap();
    let result = client
        .desktop_view(&ViewQuery {
            view: "tasks".into(),
            ..Default::default()
        })
        .await;
    assert!(matches!(result,Err(ClientError::Http {status,..}) if status.as_u16()==404));
    server.join().unwrap();
}

#[tokio::test]
async fn indexed_project_detail_uses_the_selected_resource_without_snapshot_fallback() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let project = ProjectId::new();
    let server = std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            assert!(String::from_utf8(request)
                .unwrap()
                .starts_with(&format!("GET /v1/projects/{project} HTTP/1.1\r\n")));
            stream
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
        }
    });
    let client = FactoryClient::new_desktop(
        &endpoint,
        "indexed-test-token-at-least-32-bytes",
        RequestId::new(),
    )
    .unwrap();
    assert!(
        matches!(client.project(project).await,Err(ClientError::Http {status,..}) if status.as_u16()==404)
    );
    assert!(
        matches!(client.desktop_project_detail(project).await,Err(ClientError::Http {status,..}) if status.as_u16()==404)
    );
    server.join().unwrap();
}

#[tokio::test]
async fn indexed_runner_status_is_scoped_and_rejects_another_runners_response() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let runner = RunnerId::new();
    let server = std::thread::spawn(move || {
        for returned in [runner, RunnerId::new()] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            let header = String::from_utf8(request).unwrap();
            assert!(header.starts_with(&format!(
                "GET /v1/desktop/runners/{runner}/work-status HTTP/1.1\r\n"
            )));
            let body = serde_json::to_string(&factory_protocol::RunnerWorkStatus {
                runner_id: returned,
                busy: true,
                ready: false,
            })
            .unwrap();
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    let client = FactoryClient::new_desktop(
        &endpoint,
        "indexed-test-token-at-least-32-bytes",
        RequestId::new(),
    )
    .unwrap();
    let status = client.runner_work_status(runner).await.unwrap();
    assert!(status.busy);
    assert!(!status.ready);
    assert!(matches!(
        client.runner_work_status(runner).await,
        Err(ClientError::InvalidResponse)
    ));
    server.join().unwrap();
}

#[tokio::test]
async fn indexed_runner_status_never_uses_snapshot_when_endpoint_is_missing() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let runner = RunnerId::new();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            request.push(byte[0]);
        }
        assert!(String::from_utf8(request).unwrap().starts_with(&format!(
            "GET /v1/desktop/runners/{runner}/work-status HTTP/1.1\r\n"
        )));
        stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .unwrap();
    });
    let client = FactoryClient::new_desktop(
        &endpoint,
        "indexed-test-token-at-least-32-bytes",
        RequestId::new(),
    )
    .unwrap();
    assert!(matches!(client.runner_work_status(runner).await,
        Err(ClientError::Http {status,..}) if status.as_u16()==404));
    server.join().unwrap();
}
fn failed_chat_view(query: desktop_reads::ViewQuery, code: Option<ErrorCode>) -> Event {
    Event::DesktopViewFailed(
        query,
        ClientError::Http {
            status: 404u16.try_into().unwrap(),
            code,
            current_revision: None,
            detail: Some("/v1/desktop/view: not found".into()),
        },
    )
}

#[test]
fn restored_missing_chat_returns_to_previous_page_without_retrying_or_deleting_other_tabs() {
    let (mut app, project) = crate::tests::project_fixture();
    let id = CommandId::new();
    let other = CommandId::new();
    app.open_direct_tab(project, other, None, "Other".into());
    app.open_direct_tab(project, id, None, "Missing".into());
    app.remember_workspace(true);
    app.restore_workspace();
    let query = desktop_reads::ViewQuery {
        view: "intent".into(),
        direct: Some(id),
        project: Some(project),
        ..Default::default()
    };
    app.backend.set_desktop_scope(query.clone());
    app.backend
        .emit_for_test(failed_chat_view(query.clone(), Some(ErrorCode::NotFound)));
    app.receive();
    assert_eq!(app.active_tab, 0);
    assert!(app.settings.pending.is_empty());
    app.remember_workspace(true);
    app.restore_workspace();
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].direct_id, Some(other));
    app.active_tab = 1;
    app.backend.set_desktop_scope(desktop_reads::ViewQuery {
        direct: Some(other),
        ..query.clone()
    });
    app.backend
        .emit_for_test(failed_chat_view(query, Some(ErrorCode::NotFound)));
    app.receive();
    assert_eq!(app.active_tab, 1);
    assert!(app.backend.desktop_pending);
}

fn presence_event() -> Event {
    Event::Presence(DesktopPresence {
        connected_desktops: None,
        runners: vec![],
        server_resources: None,
        runner_activity: None,
        runner_work: None,
        instances: vec![],
        clients: vec![],
        project_sync: None,
    })
}

#[test]
fn presence_before_first_overview_shows_loading_then_view_or_its_error() {
    let mut app = crate::tests::fixture();
    app.set_page(crate::model::Page::Overview);
    let snapshot = app.snapshot.take().unwrap();
    app.online = false;
    app.connecting = true;
    app.backend.emit_for_test(presence_event());
    app.receive();
    let draw = |app: &mut crate::app::App| {
        let frame = crate::tests::shell_frame(app, egui::vec2(1440.0, 900.0), vec![]);
        let loading = app.backend.context().data(|d| {
            d.get_temp::<bool>(egui::Id::new("test-view-loading"))
                .unwrap()
        });
        (loading, crate::tests::frame_text(&frame).join("\n"))
    };
    let (loading, text) = draw(&mut app);
    assert!(app.online && loading);
    assert!(!text.contains("Verbindung einrichten") && !text.contains("Set up connection"));
    let query = app.backend.desktop_scope.borrow().clone();
    assert_eq!(query.view, "overview");
    app.backend
        .emit_for_test(failed_chat_view(query.clone(), None));
    app.receive();
    let (loading, text) = draw(&mut app);
    assert!(app.online && !loading && text.contains("/v1/desktop/view"));
    let response = crate::scroll_window::tests::page(&snapshot, 100);
    app.backend
        .emit_for_test(Event::DesktopView(query, response, vec![]));
    app.receive();
    let (loading, text) = draw(&mut app);
    assert!(app.online && !loading && app.snapshot.is_some());
    assert!(!text.contains("/v1/desktop/view"));
}

#[test]
fn routing_404_preserves_chat_and_presence_cannot_clear_a_view_failure() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let id = CommandId::new();
    app.open_direct_tab(app.settings.project.unwrap(), id, None, "Chat".into());
    let query = desktop_reads::ViewQuery {
        view: "intent".into(),
        direct: Some(id),
        ..Default::default()
    };
    app.backend.set_desktop_scope(query.clone());
    let before = app.notices.len();
    app.backend
        .emit_for_test(failed_chat_view(query.clone(), None));
    app.backend.emit_for_test(presence_event());
    app.backend.emit_for_test(failed_chat_view(query, None));
    app.receive();
    assert_eq!(app.active_tab, 1);
    assert_eq!(app.notices.len(), before + 1);
    assert!(app.error.is_none());
    assert!(app
        .desktop_view_error
        .as_ref()
        .unwrap()
        .1
        .contains("/v1/desktop/view"));
    let response = crate::scroll_window::tests::page(app.snapshot.as_ref().unwrap(), 100);
    app.backend.emit_for_test(Event::DesktopView(
        app.backend.desktop_scope.borrow().clone(),
        response,
        vec![],
    ));
    app.receive();
    assert!(app.desktop_view_error.is_none());
}
