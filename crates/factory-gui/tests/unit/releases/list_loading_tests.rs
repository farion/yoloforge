use super::*;

fn app() -> App {
    let mut app = crate::tests::fixture();
    app.online = true;
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .server_capabilities
        .push(CAPABILITY.into());
    app
}

#[test]
fn release_history_is_not_requested_from_sidebar_status_events_or_idle_frames() {
    let mut app = app();
    let initial = app.next_request;
    for page in [
        Page::Tasks,
        Page::Overview,
        Page::Synchronization,
        Page::Sessions,
    ] {
        app.settings.page = page;
        for _ in 0..10 {
            refresh_engineer_timeline(&mut app);
            poll(&mut app);
        }
    }
    assert_eq!(app.next_request, initial);
    assert!(app.releases.pending.is_empty());
}

#[test]
fn opening_the_list_loads_once_and_only_reopening_loads_it_again_even_after_failure() {
    let mut app = app();
    let project = app.settings.project.unwrap();
    app.settings.page = Page::Releases;
    let first = app.next_request;
    poll(&mut app);
    assert!(app.releases.pending.get(&first) == Some(&Operation::Overview(project)));
    assert!(response(
        &mut app,
        first,
        &Err(crate::backend::Failure {
            message: "HTTP 503".into(),
            uncertain: false
        })
    ));
    let after = app.next_request;
    for _ in 0..100 {
        refresh_engineer_timeline(&mut app);
        poll(&mut app);
    }
    assert_eq!(
        app.next_request, after,
        "An open view, timer or failed read must not reload the release list"
    );
    app.settings.page = Page::Tasks;
    poll(&mut app);
    app.settings.page = Page::Releases;
    poll(&mut app);
    assert_eq!(app.next_request, after + 1);
}
