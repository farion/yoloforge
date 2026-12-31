use super::*;
#[test]
fn statistics_initial_read_uses_rows_skeleton_and_failure_removes_it() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    app.statistics = State {
        target: Some(Target {
            kind: "intent",
            id: "scope".into(),
        }),
        ..Default::default()
    };
    let draw = |app: &mut App| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(1000.0, 720.0), vec![]),
            |ctx| show(ctx, app),
        )
    };
    let bars = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .filter(|shape| {
                matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.rect.height() == 10.0)
            })
            .count()
    };
    // Modal sizing has an invisible first measuring pass.
    draw(&mut app);
    assert!(bars(&draw(&mut app)) >= 4);
    app.statistics.result = Some(Err("HTTP 503".into()));
    assert_eq!(bars(&draw(&mut app)), 0);
}

#[test]
fn statistics_grows_after_loading_and_uses_available_window_height() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    app.statistics = State {
        target: Some(Target {
            kind: "intent",
            id: "scope".into(),
        }),
        ..Default::default()
    };
    let frame = |app: &mut App, size| {
        let _ = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
            show(ctx, app)
        });
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-statistics-dialog")))
            .unwrap()
    };
    let large = egui::vec2(1400.0, 1000.0);
    for _ in 0..3 {
        frame(&mut app, large);
    }
    let loading = frame(&mut app, large);
    app.statistics.result = Some(Ok(Statistics::default()));
    for size in [large, egui::vec2(460.0, 720.0), large] {
        for _ in 0..4 {
            let rect = frame(&mut app, size);
            assert!(
                rect.height() > loading.height() + 200.0,
                "results must grow beyond the loading dialog: {rect:?}, loading {loading:?}"
            );
            assert!(
                rect.height() > size.y * 0.5,
                "statistics must use available height: {rect:?}"
            );
            assert!(
                rect.height() <= size.y - 60.0 && rect.width() <= size.x - 60.0,
                "dialog must retain window margins: {rect:?} in {size:?}"
            );
        }
    }
}

#[test]
fn metric_rows_have_finite_compact_height_and_visible_wrapped_values() {
    for width in [260.0, 720.0] {
        for value in [
            None,
            Some("123456"),
            Some("1234567890".repeat(12)).as_deref(),
        ] {
            let ctx = egui::Context::default();
            let output = ctx.run(
                crate::tests::frame_input(egui::vec2(width + 16.0, 600.0), vec![]),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(width);
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            let top = ui.cursor().top();
                            row(ui, "active_elapsed_ms", value);
                            let height = ui.cursor().top() - top;
                            assert!(height.is_finite() && height < 200.0, "row height: {height}");
                        });
                    });
                },
            );
            let value = value.unwrap_or_else(|| crate::tr!("Nicht erfasst"));
            let text = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::epaint::Shape::Text(text) if text.galley.text() == value => Some(text),
                    _ => None,
                })
                .expect("metric value must be painted in the scroll viewport");
            assert!(
                text.pos.y.is_finite() && text.pos.y < 200.0,
                "value at {:?}",
                text.pos
            );
            assert!(
                text.galley.size().x <= width / 2.0,
                "value width {} must fit in a column of a {width}-point row",
                text.galley.size().x
            );
        }
    }
}

#[test]
fn section_details_expand_independently() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    app.statistics = State {
        target: Some(Target {
            kind: "intent",
            id: "scope".into(),
        }),
        result: Some(Ok(Statistics::default())),
        ..Default::default()
    };
    let frame = |app: &mut App, events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(1000.0, 1200.0), events),
            |ctx| show(ctx, app),
        )
    };
    let details = |section| {
        ctx.data(|d| {
            d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-statistics-details", section)))
        })
        .unwrap()
    };
    for _ in 0..3 {
        let _ = frame(&mut app, vec![]);
    }
    let tokens = details("tokens").0;
    let workflow = details("workflow").0;
    assert!(tokens.bottom() < workflow.top());
    let _ = frame(&mut app, crate::tests::click_events(tokens.center()));
    for _ in 0..3 {
        let _ = frame(&mut app, vec![]);
    }
    assert!(details("tokens").1, "clicked details must expand");
    for section in [
        "workflow", "files", "tools", "time", "cost", "reviews", "coverage",
    ] {
        assert!(!details(section).1, "{section} must remain collapsed");
    }
}

#[test]
fn statistics_targets_are_scoped_reads() {
    assert_eq!(
        Target {
            kind: "intent",
            id: "a".into()
        }
        .path(),
        "/v1/tickets/a/statistics"
    );
    assert_eq!(
        Target {
            kind: "chat",
            id: "b".into()
        }
        .path(),
        "/v1/directs/b/statistics"
    );
}
#[test]
fn closed_dialogs_ignore_events_and_old_reads_cannot_replace_a_reopened_dialog() {
    let mut app = crate::tests::fixture();
    changed(&mut app, "a");
    assert!(!app.statistics.pending);
    let target = Target {
        kind: "intent",
        id: "a".into(),
    };
    open(&mut app, target.clone());
    let old = app.statistics.request;
    open(&mut app, target.clone());
    receive(&mut app, target, old, Ok(Statistics::default()));
    assert!(app.statistics.pending);
    assert!(app.statistics.result.is_none());
    let before_reconnect = app.statistics.request;
    changed(&mut app, "");
    assert_ne!(app.statistics.request, before_reconnect);
    assert!(app.statistics.pending);
    assert!(!app.statistics.dirty);
}
#[test]
fn statistics_dialogs_fit_both_sizes_and_closing_keeps_the_conversation() {
    for kind in ["intent", "chat"] {
        for size in [egui::vec2(460.0, 720.0), egui::vec2(1400.0, 1000.0)] {
            let mut app = crate::tests::fixture();
            let ctx = app.backend.context().clone();
            let tabs = app.tabs.len();
            app.statistics = State {
                target: Some(Target {
                    kind,
                    id: "scope".into(),
                }),
                result: Some(Ok(Statistics {
                    version: 1,
                    file_types_version: 1,
                    updated_unix_ms: Some(1),
                    rows: vec![StatisticRow {
                        section: "tokens".into(),
                        metric: "total".into(),
                        dimension: "".into(),
                        value: Some("0".into()),
                    }],
                })),
                ..Default::default()
            };
            let frame = |app: &mut App, events| {
                ctx.run(crate::tests::frame_input(size, events), |ctx| {
                    show(ctx, app)
                })
            };
            for _ in 0..3 {
                let _ = frame(&mut app, vec![]);
            }
            let rect = ctx
                .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-statistics-dialog")))
                .unwrap();
            assert!(
                rect.width() <= size.x - 60.0 && rect.height() <= size.y - 60.0,
                "{kind}: {rect:?} in {size:?}"
            );
            let close = ctx
                .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-statistics-close")))
                .unwrap();
            let _ = frame(&mut app, crate::tests::click_events(close.center()));
            assert!(app.statistics.target.is_none());
            assert_eq!(app.tabs.len(), tabs);
        }
    }
}
