use super::*;

fn fixture() -> (App, Release) {
    let app = crate::tests::fixture();
    let run = Release {
        id: RequestId::new(),
        project: app.settings.project.unwrap(),
        runner: RunnerId::new(),
        status: Status::Running,
        cancel_requested: false,
        started_unix_ms: 10,
        finished_unix_ms: None,
        script: ".factory/release.sh".into(),
        checkout_commit: None,
        checkout_dirty: None,
        tag: Some("v1.2.3".into()),
        attributes: Values::new(),
    };
    (app, run)
}

#[test]
fn release_navigation_links_scroll_into_view_and_load_older_page() {
    let (mut app, run) = fixture();
    let before = RequestId::new();
    let history = (0..8)
        .map(|_| Release {
            id: RequestId::new(),
            ..run.clone()
        })
        .collect();
    app.releases.history_pages.insert(
        run.project,
        Overview {
            history,
            next_before: Some(before),
            ..Default::default()
        },
    );
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480., 240.));
    let mut frame = |events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
            },
        )
    };
    let visible = |out: &egui::FullOutput, label: &str| {
        out.shapes.iter().find_map(|shape| {
            let egui::Shape::Text(text) = &shape.shape else {
                return None;
            };
            let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
            (text.galley.job.text == label && shape.clip_rect.intersect(screen).contains_rect(rect))
                .then_some(rect.center())
        })
    };
    let older = crate::tr!("Ältere Releases");
    assert!(visible(&frame(vec![]), older).is_none());
    frame(vec![
        egui::Event::PointerMoved(screen.center()),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., -3000.),
            modifiers: Default::default(),
        },
    ]);
    let out = (0..20)
        .map(|_| frame(vec![]))
        .find(|out| visible(out, older).is_some())
        .unwrap();
    assert!(visible(&out, crate::tr!("Neueste Releases")).is_some());
    let pos = visible(&out, older).unwrap();
    for pressed in [true, false] {
        frame(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]);
    }
    assert_eq!(
        app.releases.history_cursors.get(&run.project),
        Some(&before)
    );
}

fn deliver(app: &mut App, run: &Release) {
    app.backend
        .emit_for_test(crate::backend::Event::ReleaseChanged(
            factory_protocol::FactoryEvent {
                sequence: 10,
                kind: if run.status == Status::Running {
                    "release.started"
                } else {
                    "release.finished"
                }
                .into(),
                aggregate_id: run.id.to_string(),
                created_unix_ms: 20,
                payload: json!({"release": run}),
            },
        ));
    app.receive();
}

#[test]
fn live_release_completion_updates_menu_and_open_list_without_navigation_or_requests() {
    for status in [Status::Succeeded, Status::Failed, Status::Cancelled] {
        let (mut app, mut run) = fixture();
        app.settings.page = Page::Releases;
        app.releases.overviews.insert(
            run.project,
            Overview {
                history: vec![run.clone()],
                busy: true,
                ..Default::default()
            },
        );
        app.releases
            .history_pages
            .insert(run.project, app.releases.overviews[&run.project].clone());
        let requests = app.next_request;
        assert!(is_running(&app, run.project));
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
        });
        run.finish(status, 25);
        deliver(&mut app, &run);
        assert_eq!(app.page(), Page::Releases);
        assert!(!is_running(&app, run.project));
        for overview in [
            &app.releases.overviews[&run.project],
            &app.releases.history_pages[&run.project],
        ] {
            assert_eq!(overview.history[0].status, status);
            assert_eq!(overview.history[0].finished_unix_ms, Some(25));
            assert!(!overview.busy);
        }
        assert_eq!(app.next_request, requests);
        assert!(app.releases.pending.is_empty());
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
        });
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.job.text == pill(status, false).0)));
    }
}

#[test]
fn terminal_overview_is_not_masked_by_an_earlier_start_event() {
    let (mut app, mut run) = fixture();
    deliver(&mut app, &run);
    run.finish(Status::Succeeded, 30);
    app.releases
        .pending
        .insert(42, Operation::Overview(run.project));
    response(
        &mut app,
        42,
        &Ok(json!(Overview {
            history: vec![run.clone()],
            ..Default::default()
        })),
    );
    assert!(!is_running(&app, run.project));
    assert_eq!(
        app.releases.overviews[&run.project].history[0].status,
        Status::Succeeded
    );
}

#[test]
fn start_events_update_menu_before_list_is_ever_opened_and_delayed_reads_cannot_restore_running() {
    let (mut app, mut run) = fixture();
    let project = run.project;
    deliver(&mut app, &run);
    assert!(is_running(&app, project));
    let stale = Overview {
        history: vec![run.clone()],
        busy: true,
        ..Default::default()
    };
    run.finish(Status::Succeeded, 30);
    deliver(&mut app, &run);
    assert!(!is_running(&app, project));
    app.releases
        .pending
        .insert(42, Operation::Overview(project));
    response(&mut app, 42, &Ok(json!(stale)));
    assert_eq!(
        app.releases.overviews[&project].history[0].status,
        Status::Succeeded
    );
    assert!(!app.releases.overviews[&project].busy);
    deliver(&mut app, &stale.history[0]);
    assert!(!is_running(&app, project));
}

#[test]
fn detail_completion_updates_list_but_keeps_project_pause_and_other_running_releases() {
    let (mut app, mut run) = fixture();
    let mut other = run.clone();
    other.id = RequestId::new();
    app.releases.overviews.insert(
        run.project,
        Overview {
            history: vec![run.clone(), other.clone()],
            busy: true,
            ..Default::default()
        },
    );
    run.finish(Status::Succeeded, 30);
    app.releases
        .pending
        .insert(42, Operation::Detail(run.project, run.id));
    response(
        &mut app,
        42,
        &Ok(json!(Detail {
            release: run.clone(),
            log: "done".into()
        })),
    );
    assert!(is_running(&app, run.project));
    assert!(app.releases.overviews[&run.project].busy);
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .projects
        .iter_mut()
        .find(|p| p.id == run.project)
        .unwrap()
        .paused = true;
    other.finish(Status::Failed, 40);
    deliver(&mut app, &other);
    assert!(!is_running(&app, run.project));
    assert!(app.releases.overviews[&run.project].busy);
}
