use super::*;
use factory_core::statistics::StatisticRow;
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
fn compact_table_shows_all_requested_values_without_interaction() {
    crate::i18n::set_language(crate::i18n::Language::German);
    let statistics = Statistics {
        rows: [
            ("tokens", "total", "2202613"),
            ("tokens", "input", "1500000"),
            ("tokens", "output", "102613"),
            ("tokens", "cache_read", "600000"),
            ("time", "llm_sum_ms", "90061000"),
            ("time", "tool_sum_ms", "753000"),
            ("time", "user_wait_ms", "1200000"),
            ("time", "infrastructure_wait_ms", "360000"),
            ("files", "net_added", "342"),
            ("files", "net_removed", "128"),
            ("tools", "calls", "43"),
            ("tools", "succeeded", "41"),
            ("tools", "failed", "2"),
            ("workflow", "implementation_rounds", "3"),
            ("workflow", "review_steps", "2"),
            ("workflow", "user_prompts", "4"),
            ("workflow", "factory_prompts", "12"),
            ("files", "volume_added", "999999"),
            ("time", "active_elapsed_ms", "999999"),
            ("time", "llm_elapsed_ms", "999999"),
            ("tokens", "cache_write", "999999"),
            ("cost", "reported_usd", "999999"),
        ]
        .into_iter()
        .map(|(section, metric, value)| StatisticRow {
            section: section.into(),
            metric: metric.into(),
            dimension: "".into(),
            value: Some(value.into()),
        })
        .collect(),
        ..Default::default()
    };
    for width in [260.0, 720.0] {
        let ctx = egui::Context::default();
        let output = ctx.run(
            crate::tests::frame_input(egui::vec2(width + 16.0, 1800.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(width);
                    table::show(ui, &statistics);
                });
            },
        );
        let texts: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(text) => Some(text),
                _ => None,
            })
            .collect();
        for expected in [
            "2.202.613",
            "1.500.000",
            "102.613",
            "600.000",
            "25:01:01",
            "00:12:33",
            "00:20:00",
            "00:06:00",
            "+342",
            "−128",
            "43",
            "41",
            "2",
            "3",
            "4",
            "12",
            "Tokens gesamt",
            "Zeit gesamt",
            "Änderungen",
            "Ablauf",
            "Prompts",
            "  Reviewrunden",
        ] {
            assert!(
                texts.iter().any(|t| t.galley.text() == expected),
                "missing {expected}"
            );
        }
        assert!(!texts.iter().any(|t| t.galley.text().contains("999")));
        assert!(!texts.iter().any(|t| t.galley.text() == "Details"));
        for text in texts {
            if text.galley.text().is_empty() {
                continue;
            }
            let bounds = text.visual_bounding_rect();
            assert!(
                bounds.left() >= 0.0 && bounds.right() <= width + 16.0,
                "{} at {bounds:?}, width {width}",
                text.galley.text()
            );
            if text.galley.text() == "+342" {
                assert_eq!(text.galley.job.sections[0].format.color, crate::app::GREEN);
            }
            if text.galley.text() == "−128" {
                assert_eq!(text.galley.job.sections[0].format.color, crate::app::RED);
            }
        }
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
