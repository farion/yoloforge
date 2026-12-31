use super::*;

#[test]
fn expanded_and_collapsed_quota_bars_paint_remaining_quota_and_time_marker() {
    use factory_protocol::provider_usage::UsageWindow;
    for remaining in [0.0, 25.0, 80.0, 100.0] {
        for time in [None, Some(0.0), Some(0.6), Some(1.0)] {
            for collapsed in [false, true] {
                let now = 1_000_000;
                let value = ProviderUsage {
                    access_id: "account".into(),
                    provider_id: "openai".into(),
                    name: "Work".into(),
                    windows: vec![UsageWindow {
                        scope: None,
                        duration_seconds: 100,
                        remaining_percent: remaining,
                        resets_unix_ms: time.map(|fraction| now + (fraction * 100_000.0) as u64),
                    }],
                    ..Default::default()
                };
                // A zero-time window is already expired; neither view should paint it.
                let expected_remaining = if time == Some(0.0) {
                    None
                } else {
                    Some(remaining)
                };
                let expected_time = if time == Some(0.0) { None } else { time };
                let ctx = egui::Context::default();
                let output = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if collapsed {
                            compact_row(ui, &value, true, now, None, 0);
                        } else {
                            row(ui, &value, true, now, None);
                        }
                    });
                });
                let bar = if collapsed {
                    ctx.data(|d| {
                        d.get_temp::<(egui::Rect, egui::Rect, Option<f64>, String)>(egui::Id::new(
                            ("test-rail-provider", "account"),
                        ))
                    })
                    .unwrap()
                    .1
                } else {
                    ctx.data(|d| {
                        d.get_temp::<(egui::Rect, Option<f64>, egui::Color32)>(egui::Id::new((
                            "test-provider-bar",
                            "account",
                        )))
                    })
                    .unwrap()
                    .0
                };
                if let Some(percent) = expected_remaining {
                    let fill = egui::Rect::from_min_size(
                        bar.min,
                        egui::vec2(bar.width() * percent as f32 / 100.0, bar.height()),
                    );
                    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                        egui::Shape::Rect(rect) if rect.rect == fill
                            && rect.fill == bar_color(expected_remaining, expected_time))));
                }
                let markers = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::LineSegment { points, stroke }
                            if stroke.width == 1.5
                                && points[0].y == bar.center().y - 5.0
                                && points[1].y == bar.center().y + 5.0 =>
                        {
                            Some(points)
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(markers.len(), usize::from(expected_time.is_some()));
                if let Some(fraction) = expected_time {
                    let x = bar.left() + bar.width() * fraction as f32;
                    assert_eq!(
                        *markers[0],
                        [
                            egui::pos2(x, bar.center().y - 5.0),
                            egui::pos2(x, bar.center().y + 5.0),
                        ]
                    );
                }
            }
        }
    }
}

#[test]
fn failed_provider_request_keeps_last_rows_and_quota_until_successful_replacement() {
    let mut app = crate::tests::fixture();
    app.models = Default::default();
    app.ai_providers.scope = app
        .snapshot
        .as_ref()
        .map(|snapshot| (app.backend.generation, snapshot.boot_id));
    let sample = ProviderUsage {
        access_id: "account".into(),
        provider_id: "openai".into(),
        name: "Work".into(),
        checked_unix_ms: Some(100),
        windows: vec![factory_protocol::provider_usage::UsageWindow {
            scope: None,
            duration_seconds: 60,
            remaining_percent: 42.0,
            resets_unix_ms: None,
        }],
        ..Default::default()
    };
    let boot = app.snapshot.as_ref().unwrap().boot_id;
    receive(&mut app, boot, Ok(vec![sample]));
    for _ in 0..2 {
        receive(
            &mut app,
            boot,
            Err(crate::backend::Failure {
                message: "HTTP 503".into(),
                uncertain: false,
            }),
        );
        assert!(
            app.ai_providers.polled.is_some(),
            "Retain the last shared observation"
        );
        assert_eq!(app.ai_providers.error.as_deref(), Some("HTTP 503"));
        let rows = menu_rows(&app);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].remaining_percent(200), Some(42.0));
        assert_eq!(rows[0].checked_unix_ms, Some(100));
        let ctx = egui::Context::default();
        for collapsed in [false, true] {
            app.settings.sidebar_collapsed = collapsed;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| menu(ui, &app));
            });
            if collapsed {
                let rail = ctx
                    .data(|d| {
                        d.get_temp::<(egui::Rect, egui::Rect, Option<f64>, String)>(egui::Id::new(
                            ("test-rail-provider", "account"),
                        ))
                    })
                    .unwrap();
                assert_eq!(rail.2, Some(42.0));
                assert!(rail.3.contains("HTTP 503"));
            } else {
                let bar = ctx
                    .data(|d| {
                        d.get_temp::<(egui::Rect, Option<f64>, egui::Color32)>(egui::Id::new((
                            "test-provider-bar",
                            "account",
                        )))
                    })
                    .unwrap();
                assert_eq!(bar.1, Some(42.0));
            }
        }
    }
    receive(&mut app, boot, Ok(Vec::new()));
    assert!(
        menu_rows(&app).is_empty(),
        "A successful removal remains authoritative"
    );
    assert!(app.ai_providers.error.is_none());
}

#[test]
fn new_factory_boot_replaces_provider_observations_without_a_window_timer() {
    let mut app = crate::tests::fixture();
    let first = app.snapshot.as_ref().unwrap().boot_id;
    receive(
        &mut app,
        first,
        Ok(vec![ProviderUsage {
            access_id: "old".into(),
            ..Default::default()
        }]),
    );
    receive(
        &mut app,
        factory_core::BootId::new(),
        Err(crate::backend::Failure {
            message: "HTTP 503".into(),
            uncertain: false,
        }),
    );
    assert!(app.ai_providers.rows.is_empty());
    assert_eq!(app.ai_providers.error.as_deref(), Some("HTTP 503"));
}
#[test]
fn sidebar_rail_provider_uses_lowest_known_remaining_quota_and_opens_cached_details() {
    use factory_protocol::provider_usage::UsageWindow;
    let ctx = egui::Context::default();
    let mut value = ProviderUsage {
        access_id: "account".into(),
        provider_id: "openai".into(),
        name: "Work account".into(),
        windows: vec![
            UsageWindow {
                scope: None,
                duration_seconds: 18_000,
                remaining_percent: 70.0,
                resets_unix_ms: Some(999_999),
            },
            UsageWindow {
                scope: Some("model".into()),
                duration_seconds: 604_800,
                remaining_percent: 12.0,
                resets_unix_ms: Some(888_888),
            },
            UsageWindow {
                scope: None,
                duration_seconds: 60,
                remaining_percent: 0.0,
                resets_unix_ms: Some(50),
            },
        ],
        ..Default::default()
    };
    let draw = |value: &ProviderUsage, events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(760.0, 360.0), events),
            |ctx| {
                egui::SidePanel::left("rail")
                    .exact_width(56.0)
                    .show(ctx, |ui| compact_row(ui, value, true, 100, None, 0));
            },
        )
    };
    let data = || {
        ctx.data(|d| {
            d.get_temp::<(egui::Rect, egui::Rect, Option<f64>, String)>(egui::Id::new((
                "test-rail-provider",
                "account",
            )))
        })
        .unwrap()
    };
    let _ = draw(&value, vec![]);
    let (target, bar, remaining, tooltip) = data();
    assert_eq!(remaining, Some(12.0));
    assert!(target.contains_rect(bar));
    assert!(tooltip.contains("model"));
    assert!(tooltip.contains("12 %"));
    assert!(tooltip.contains(&timestamp(888_888)));
    assert!(tooltip.contains(&timestamp(999_999)));
    let _ = draw(&value, crate::tests::click_events(target.center()));
    let _ = draw(&value, vec![]);
    let panel = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-rail-provider-panel", "account"))))
        .unwrap();
    assert!(panel.left() >= 56.0);
    assert!(ctx.content_rect().contains_rect(panel));
    let (_, remaining, _) = ctx
        .data(|d| {
            d.get_temp::<(egui::Rect, Option<f64>, egui::Color32)>(egui::Id::new((
                "test-provider-bar",
                "account",
            )))
        })
        .unwrap();
    assert_eq!(
        remaining, None,
        "Historical details retain expired-window semantics"
    );
    value.windows.clear();
    let _ = draw(&value, vec![]);
    assert_eq!(data().2, None);
    value.issue = Some(UsageIssue::RequestFailed);
    let _ = draw(&value, vec![]);
    assert_eq!(data().2, None);
}

#[test]
fn sidebar_rail_details_and_width_changes_never_invalidate_the_shared_poll() {
    let mut app = crate::tests::fixture();
    app.ai_providers.polled = Some(Instant::now());
    app.ai_providers.rows = vec![ProviderUsage {
        access_id: "account".into(),
        provider_id: "openai".into(),
        name: "Work".into(),
        ..Default::default()
    }];
    let ctx = egui::Context::default();
    for collapsed in [true, false, true] {
        app.settings.sidebar_collapsed = collapsed;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| menu(ui, &app));
        });
        assert!(app.ai_providers.polled.is_some());
        assert_eq!(app.ai_providers.rows.len(), 1);
    }
}
#[test]
fn refreshing_an_empty_catalog_does_not_alternate_loading_and_empty_labels() {
    let mut app = crate::tests::fixture();
    app.models = Default::default();
    app.ai_providers.polled = Some(Instant::now());
    let ctx = egui::Context::default();
    let mut labels = Vec::new();
    for _ in 0..4 {
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| menu(ui, &app));
        });
        let text = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>();
        if labels.is_empty() {
            labels = text;
        } else {
            assert_eq!(text, labels);
        }
    }
    assert!(labels
        .iter()
        .any(|label| label == crate::tr!("Keine aktiven Provider")));
}

#[test]
fn quota_color_compares_remaining_time_using_percentage_points() {
    for (remaining, time, color) in [
        (50.01, 0.5, GREEN),
        (50.0, 0.5, GREEN),
        (49.99, 0.5, ORANGE),
        (30.0, 0.5, ORANGE),
        (10.0, 0.5, ORANGE),
        (9.99, 0.5, RED),
        (60.0, 1.0, ORANGE),
        (59.99, 1.0, RED),
        (5.0, 0.04, GREEN),
        (0.0, 0.2, ORANGE),
    ] {
        assert_eq!(bar_color(Some(remaining), Some(time)), color);
    }
    assert_eq!(bar_color(None, Some(0.5)), MUTED);
    for (remaining, color) in [(0.0, RED), (5.0, RED), (20.0, AMBER), (20.01, GREEN)] {
        assert_eq!(bar_color(Some(remaining), None), color);
    }
}

#[test]
fn row_names_the_provider_behind_the_access() {
    use factory_protocol::models::{KeyModelProvider, CLAUDE_AGENT_ACCESS, COPILOT_ACCESS_PREFIX};
    let draw = |value: &ProviderUsage, width: f32| {
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.allocate_ui(egui::vec2(width, 60.0), |ui| {
                    row(ui, value, true, 100, None)
                });
            });
        });
        output
            .shapes
            .into_iter()
            .filter_map(|shape| match shape.shape {
                egui::Shape::Text(text) => Some(text),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let text = |value: &ProviderUsage| {
        let shapes = draw(value, 300.0);
        let mut job = (*shapes
            .iter()
            .find(|text| text.galley.job.text == value.name)
            .unwrap()
            .galley
            .job)
            .clone();
        if let Some(label) = shapes
            .iter()
            .find(|text| text.galley.job.text != value.name && text.galley.job.text != "—")
        {
            job.append(
                &format!("  {}", label.galley.job.text),
                0.0,
                label.galley.job.sections[0].format.clone(),
            );
        }
        job
    };
    let usage = |access_id: &str, provider_id: &str, name: &str| ProviderUsage {
        access_id: access_id.into(),
        provider_id: provider_id.into(),
        name: name.into(),
        ..Default::default()
    };
    let claude = usage(CLAUDE_AGENT_ACCESS, CLAUDE_AGENT_ACCESS, "Test");
    let job = text(&claude);
    assert_eq!(job.text, "Test  Claude Agent (OpenCode)");
    assert_eq!(job.sections[1].format.color, MUTED);
    assert_eq!(job.sections[1].format.font_id.size, 9.0);
    assert!(tooltip(&claude, true, 100)
        .plain_text()
        .starts_with("Test\nClaude Agent (OpenCode)\n"));
    let legacy = usage("factory-test", "openai", "Work");
    assert_eq!(text(&legacy).text, "Work  OpenAI (ChatGPT)");
    assert!(tooltip(&legacy, true, 100)
        .plain_text()
        .starts_with("Work\nOpenAI (ChatGPT)\n"));
    let fallback = format!("factory-openai-{}", factory_core::RequestId::new());
    assert_eq!(
        text(&usage(&fallback, &fallback, "Work")).text,
        "Work  OpenAI (ChatGPT)"
    );
    let copilot = format!("{COPILOT_ACCESS_PREFIX}{}", factory_core::RequestId::new());
    assert_eq!(
        text(&usage(&copilot, "github-copilot", "Work")).text,
        "Work  GitHub Copilot"
    );
    for key in KeyModelProvider::ALL {
        assert_eq!(
            text(&usage(&key.new_access_id(), "openai", "Work")).text,
            format!("Work  {}", key.label())
        );
    }
    let free = usage(factory_protocol::models::OPENCODE_FREE_ACCESS, "", "Work");
    assert_eq!(
        text(&free).text,
        format!("Work  {}", crate::tr!("OpenCode (kostenlos)"))
    );
    let gemini = KeyModelProvider::Gemini.new_access_id();
    for (access, name) in [(CLAUDE_AGENT_ACCESS, "Claude"), (&gemini, "AI")] {
        assert!(
            text(&usage(access, "", name)).text.len() > name.len(),
            "{name} must keep its provider label"
        );
    }
    for name in [
        "OpenAI (ChatGPT)",
        "OpenAI",
        " OpenAI ",
        "My OpenAI (ChatGPT)",
    ] {
        assert_eq!(text(&usage("factory-test", "openai", name)).text, name);
    }
    assert_eq!(
        text(&usage(CLAUDE_AGENT_ACCESS, "", "claude agent")).text,
        "claude agent"
    );
    assert_eq!(text(&usage("custom", "custom", "Mine")).text, "Mine");
    assert!(tooltip(&usage("custom", "custom", "Mine"), false, 100)
        .plain_text()
        .starts_with("Mine\ncustom\n"));
    assert_eq!(
        text(&usage("factory-google-invalid", "", "Mine")).text,
        "Mine"
    );
    let mut narrow = usage(CLAUDE_AGENT_ACCESS, CLAUDE_AGENT_ACCESS, "Test");
    narrow.windows = vec![factory_protocol::provider_usage::UsageWindow {
        scope: None,
        duration_seconds: 18000,
        remaining_percent: 83.0,
        resets_unix_ms: Some(100 + 111 * 60_000),
    }];
    let shapes = draw(&narrow, 140.0);
    let name = shapes
        .iter()
        .find(|text| text.galley.job.text.starts_with("Test"))
        .unwrap();
    let reset = shapes
        .iter()
        .find(|text| text.galley.job.text == "1h 51m")
        .unwrap();
    assert_eq!(name.galley.rows.len(), 1);
    assert_eq!(name.galley.job.text, "Test");
    let provider = shapes
        .iter()
        .find(|text| text.galley.job.text == "Claude Agent (OpenCode)")
        .unwrap();
    assert!(provider.pos.y > name.pos.y);
    assert!(provider.galley.rows.len() > 1);
    assert!(provider.pos.x + provider.galley.size().x <= reset.pos.x - 9.0);
    assert_eq!(provider.pos.y, reset.pos.y);
}
#[test]
fn wrapped_provider_stays_with_its_bar_and_separate_from_next_provider() {
    let value = ProviderUsage {
        access_id: "claude-agent".into(),
        name: "Claude Local".into(),
        windows: vec![factory_protocol::provider_usage::UsageWindow {
            scope: None,
            duration_seconds: 18000,
            remaining_percent: 83.0,
            resets_unix_ms: Some(100 + 111 * 60_000),
        }],
        ..Default::default()
    };
    for width in [168.0, 264.0] {
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(width);
                row(ui, &value, true, 100, None);
                row(
                    ui,
                    &ProviderUsage {
                        access_id: "next".into(),
                        name: "Next Provider".into(),
                        ..Default::default()
                    },
                    true,
                    100,
                    None,
                );
            });
        });
        let text = |label: &str| {
            output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == label => Some(text),
                    _ => None,
                })
                .unwrap()
        };
        let provider = text("Claude Agent (OpenCode)");
        let reset = text("1h 51m");
        let next = text("Next Provider");
        let bar = ctx
            .data(|data| {
                data.get_temp::<(egui::Rect, Option<f64>, egui::Color32)>(egui::Id::new((
                    "test-provider-bar",
                    "claude-agent",
                )))
                .unwrap()
            })
            .0;
        assert!((provider.pos.y - reset.pos.y).abs() < 0.1);
        assert!(provider.pos.x + provider.galley.size().x + 9.0 <= reset.pos.x);
        assert!(!provider
            .galley
            .rows
            .iter()
            .flat_map(|row| &row.glyphs)
            .any(|glyph| glyph.chr == '…'));
        let above = bar.top()
            - (provider.pos.y + provider.galley.size().y).max(reset.pos.y + reset.galley.size().y);
        assert!((above - 6.0).abs() < 0.1);
        assert!(next.pos.y - bar.bottom() > above + 10.0);
    }
}
#[test]
fn time_marker_decreases_with_remaining_time_and_is_hidden_offline() {
    let value = ProviderUsage {
        windows: vec![factory_protocol::provider_usage::UsageWindow {
            scope: None,
            duration_seconds: 604800,
            remaining_percent: 80.0,
            resets_unix_ms: Some(604800000),
        }],
        ..Default::default()
    };
    for (online, now, fraction) in [
        (true, 0, 1.0),
        (true, 151200000, 0.75),
        (true, 302400000, 0.5),
        (true, 453600000, 0.25),
        (false, 302400000, 0.5),
    ] {
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                row(ui, &value, online, now, None);
            });
        });
        let bar = ctx
            .data(|data| {
                data.get_temp::<(egui::Rect, Option<f64>, egui::Color32)>(egui::Id::new((
                    "test-provider-bar",
                    "",
                )))
                .unwrap()
            })
            .0;
        let marker = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::LineSegment { points, .. }
                if (points[0].x - points[1].x).abs() < 0.01
                    && (points[1].y - points[0].y - 10.0).abs() < 0.01 =>
            {
                Some(points)
            }
            _ => None,
        });
        assert_eq!(marker.is_some(), online);
        if let Some(points) = marker {
            assert!((points[0].x - (bar.left() + bar.width() * fraction)).abs() < 0.01);
            assert_eq!(points[0].y, bar.center().y - 5.0);
            assert_eq!(points[1].y, bar.center().y + 5.0);
        }
    }
}
#[test]
fn countdown_is_dimmed_on_second_line_and_right_aligned_with_percentage() {
    let value = ProviderUsage {
        name: "OpenAI Sub".into(),
        windows: vec![factory_protocol::provider_usage::UsageWindow {
            scope: None,
            duration_seconds: 604800,
            remaining_percent: 85.0,
            resets_unix_ms: Some(7740 * 60_000 + 100),
        }],
        ..Default::default()
    };
    for width in [220.0, 300.0] {
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(width);
                row(ui, &value, true, 100, None);
            });
        });
        let text = |label: &str| {
            output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == label => Some(text),
                    _ => None,
                })
                .unwrap()
        };
        let name = text("OpenAI Sub");
        let reset = text("5d 9h");
        let percent = text("85 %");
        assert!(name.pos.x + name.galley.size().x < percent.pos.x);
        assert!(reset.pos.y > name.pos.y);
        assert!(
            (reset.pos.x + reset.galley.size().x - percent.pos.x - percent.galley.size().x).abs()
                < 0.1
        );
        assert_eq!(name.pos.y, percent.pos.y);
        assert_eq!(
            reset.galley.job.sections[0].format.color,
            MUTED.gamma_multiply(0.7)
        );
        assert_eq!(reset.galley.job.sections[0].format.font_id.size, 9.0);
        assert_eq!(name.galley.job.sections[0].format.font_id.size, 13.0);
        assert_eq!(percent.galley.job.sections[0].format.font_id.size, 12.0);
        assert_eq!(percent.galley.job.sections[0].format.color, MUTED);
    }
}
#[test]
fn countdown_uses_binding_window_and_compact_units() {
    let now = 100;
    let mut value = ProviderUsage {
        windows: vec![factory_protocol::provider_usage::UsageWindow {
            scope: None,
            duration_seconds: 604800,
            remaining_percent: 40.0,
            resets_unix_ms: None,
        }],
        ..Default::default()
    };
    assert_eq!(reset_countdown(&value, true, now), None);
    for (minutes, label) in [
        (7740, "5d 9h"),
        (1440, "1d 0h"),
        (1439, "23h 59m"),
        (60, "1h 0m"),
        (59, "59m"),
        (0, "<1m"),
    ] {
        value.windows[0].resets_unix_ms = Some(now + minutes * 60_000 + 1);
        assert_eq!(reset_countdown(&value, true, now).as_deref(), Some(label));
        assert_eq!(reset_countdown(&value, false, now), None);
    }
    value.windows[0].resets_unix_ms = Some(now);
    assert_eq!(reset_countdown(&value, true, now), None);
    value.issue = Some(UsageIssue::RequestFailed);
    assert_eq!(reset_countdown(&value, true, now), None);
}
#[test]
fn quota_bar_starts_without_an_empty_icon_column_and_offline_values_are_gray() {
    let ctx = egui::Context::default();
    let value = ProviderUsage {
        access_id: "account".into(),
        name: "ChatGPT".into(),
        windows: vec![factory_protocol::provider_usage::UsageWindow {
            scope: None,
            duration_seconds: 18000,
            remaining_percent: 40.0,
            resets_unix_ms: Some(10000),
        }],
        ..Default::default()
    };
    for online in [true, false] {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(220.0);
                let width = ui.available_width();
                let left = ui.cursor().left();
                row(ui, &value, online, 100, None);
                let (bar, remaining, color) = ctx.data(|data| {
                    data.get_temp::<(egui::Rect, Option<f64>, egui::Color32)>(egui::Id::new((
                        "test-provider-bar",
                        "account",
                    )))
                    .unwrap()
                });
                assert!((bar.left() - left - 14.0).abs() < 0.1);
                assert!((bar.right() - (left + width - 14.0)).abs() < 0.1);
                assert_eq!(remaining, online.then_some(40.0));
                if !online {
                    assert_eq!(color, MUTED);
                }
            });
        });
    }
    let missing = ProviderUsage {
        issue: Some(UsageIssue::NotReported),
        ..value
    };
    assert!(
        tooltip(&missing, true, 100)
            .plain_text()
            .contains("Restkontingent")
            || tooltip(&missing, true, 100).plain_text().contains("quota")
    );
}
