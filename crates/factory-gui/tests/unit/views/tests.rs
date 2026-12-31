use super::*;

#[test]
fn intent_details_never_offer_manual_pause_or_resume_in_either_language() {
    fn text_rect(shape: &egui::Shape, text: &str) -> Option<egui::Rect> {
        match shape {
            egui::Shape::Text(shape) if shape.galley.text() == text => {
                Some(egui::Rect::from_min_size(shape.pos, shape.galley.size()))
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| text_rect(shape, text)),
            _ => None,
        }
    }
    for language in [
        crate::i18n::Language::German,
        crate::i18n::Language::English,
    ] {
        for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 900.0)] {
            for state in [
                TicketState::InProgress,
                TicketState::ExecutionPaused,
                TicketState::ValidationPaused,
            ] {
                let mut app = crate::tests::fixture();
                crate::i18n::set_language(language);
                let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
                snapshot.questions.clear();
                snapshot.tickets[0].status = state;
                let (project, id) = (snapshot.tickets[0].project_id, snapshot.tickets[0].id);
                app.navigate(Target::IntentProblem(project, id));
                let ctx = app.backend.context().clone();
                let frame = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.session_tab(ui));
                });
                for label in ["Fortsetzen", "Pausieren", "Resume", "Pause"] {
                    assert!(
                        frame
                            .shapes
                            .iter()
                            .all(|shape| text_rect(&shape.shape, label).is_none()),
                        "Unexpected {label} at {size:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn intent_details_show_current_failure_or_factory_note() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    let id = snapshot.tickets[0].id;
    let command = snapshot.commands[0].id;
    let reason = "OpenCode: model provider returned HTTP 503";
    let note = "Factory: Runner-Zuordnung für diesen Intent prüfen.";
    let ticket = &mut snapshot.tickets[0];
    ticket.status = TicketState::RecoveryQueued;
    ticket.execution_command = Some(command);
    ticket.routing_note = note.into();
    let run = &mut snapshot.commands[0];
    run.state = CommandState::Failed;
    let mut agent = run.agent_progress.clone().unwrap();
    agent.phase = AgentPhase::Failed;
    agent.summary = reason.into();
    run.result = Some(CommandOutput::Agent { agent });
    app.navigate(Target::IntentProblem(app.settings.project.unwrap(), id));
    assert!(app.active_tab > 0);
    assert_eq!(app.tabs[app.active_tab - 1].phase_log, Some("intent"));
    let ctx = app.backend.context().clone();
    for (execution, expected, other) in [(command, reason, note), (CommandId::new(), note, reason)]
    {
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].execution_command =
            Some(execution);
        let frame = ctx.run(
            crate::tests::frame_input(egui::vec2(1000.0, 700.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.session_tab(ui));
            },
        );
        fn contains(shape: &egui::Shape, text: &str) -> bool {
            match shape {
                egui::Shape::Text(shape) => shape.galley.text() == text,
                egui::Shape::Vec(shapes) => shapes.iter().any(|shape| contains(shape, text)),
                _ => false,
            }
        }
        assert!(
            frame
                .shapes
                .iter()
                .any(|shape| contains(&shape.shape, expected)),
            "missing {expected}"
        );
        assert!(
            !frame
                .shapes
                .iter()
                .any(|shape| contains(&shape.shape, other)),
            "unexpected {other}"
        );
    }
}

#[test]
fn canonical_action_fences_cover_all_states_and_ignore_prose() {
    for language in [
        crate::i18n::Language::German,
        crate::i18n::Language::English,
    ] {
        let app = crate::tests::fixture();
        crate::i18n::set_language(language);
        let mut s = (*app.snapshot.unwrap()).clone();
        s.questions.clear();
        s.commands[0].state = CommandState::Succeeded;
        s.commands[0].agent_spec.as_mut().unwrap().defer_publication = true;
        let mut agent = s.commands[0].agent_progress.clone().unwrap();
        agent.phase = AgentPhase::Succeeded;
        agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot ready");
        s.commands[0].result = Some(CommandOutput::Agent { agent });
        for &state in TicketState::ALL {
            s.tickets[0].status = state;
            s.tickets[0].draft = state == TicketState::Draft;
            for action in [
                IntentAction::Requeue,
                IntentAction::Implement,
                IntentAction::Validate,
                IntentAction::Merge,
            ] {
                let baseline = intent_action_blocker(&s, &s.tickets[0], action);
                assert_eq!(
                    baseline.is_none(),
                    action.permitted_by(state) && state != TicketState::Draft,
                    "{} {action:?}",
                    state.code()
                );
                for note in [
                    DISCUSSION_OPEN_NOTE,
                    INTEGRATION_WAITING_NOTE,
                    MERGER_ATTEMPTS_EXHAUSTED_NOTE,
                    "Requirements agreed?",
                    "Approved!",
                ] {
                    s.tickets[0].routing_note = note.into();
                    assert_eq!(intent_action_blocker(&s, &s.tickets[0], action), baseline);
                }
            }
        }
        s.tickets[0].status = TicketState::ValidationBlocked;
        s.server_capabilities.clear();
        assert_eq!(
            intent_action_blocker(&s, &s.tickets[0], IntentAction::Merge),
            Some(crate::tr!(
                "Aktualisiere den Factory-Server für eindeutige Intent-Zustände."
            ))
        );
    }
    crate::i18n::set_language(crate::i18n::Language::German);
}

#[test]
fn log_severity_thresholds_render_labels_and_combine_with_component_filters() {
    use crate::diagnostics::Severity;
    let mut app = crate::tests::fixture();
    let runner = app.snapshot.as_ref().unwrap().runners[0].id;
    app.action_errors
        .push((100, "gui-error-line\ncontinuation-line".into()));
    app.events = Severity::ALL
        .into_iter()
        .enumerate()
        .map(|(index, level)| FactoryEvent {
            sequence: index as u64 + 1,
            kind: "command.updated".into(),
            aggregate_id: format!("severity-fixture-{}", level.label()),
            created_unix_ms: index as u64 + 1,
            payload: json!({"runner_id":runner,"state":"accepted","severity":level.label()}),
        })
        .collect();
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(760.0, 480.0), egui::vec2(1360.0, 900.0)] {
        for minimum in Severity::ALL {
            app.log_severity = minimum;
            for source in [None, Some(LogSource::Runner(runner)), Some(LogSource::Gui)] {
                app.log_source = source;
                let mut text = vec![];
                for _ in 0..3 {
                    let frame = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| app.log_contents(ui));
                    });
                    text = crate::tests::frame_text(&frame);
                }
                for level in Severity::ALL {
                    let needle = format!("severity-fixture-{}", level.label());
                    let visible = minimum.includes(level) && source != Some(LogSource::Gui);
                    assert_eq!(
                        text.iter().any(|line| line.contains(&needle)),
                        visible,
                        "{minimum:?}/{source:?}: {text:?}"
                    );
                    if visible {
                        assert!(text.iter().any(|line| line.contains(&needle)
                            && line.contains(&format!("[{}]", level.label()))));
                    }
                }
                let gui = text.iter().find(|line| line.contains("gui-error-line"));
                assert_eq!(gui.is_some(), source != Some(LogSource::Runner(runner)));
                if let Some(gui) = gui {
                    assert_eq!(
                        gui.matches("[ERROR]").count(),
                        2,
                        "Continuation lines retain severity too"
                    );
                }
                let rect = |name| {
                    ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new(name)))
                        .unwrap()
                };
                let source = rect("test-log-source-filter");
                let severity = rect("test-log-severity-filter");
                assert!(!source.intersects(severity));
                assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(severity));
            }
        }
    }
}

#[test]
fn gui_log_shows_connection_and_toast_entries_without_a_factory_snapshot() {
    use crate::backend::Event;
    let mut app = crate::tests::fixture();
    app.online = false;
    app.backend.use_manual_snapshots_for_test();
    app.connect("https://factory.example".into(), "x".repeat(32))
        .unwrap();
    app.backend
        .emit_for_test(Event::Snapshot(Err("test connection timeout".into())));
    app.receive();
    app.log_source = Some(LogSource::Gui);
    let ctx = app.backend.context().clone();
    let draw = || crate::tests::frame_input(egui::vec2(900.0, 600.0), vec![]);
    let mut text = vec![];
    for _ in 0..3 {
        let frame = ctx.run(draw(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.log_contents(ui));
        });
        text = crate::tests::frame_text(&frame);
    }
    for (level, message) in [
        ("INFO", "Connecting to the Factory…"),
        ("ERROR", "test connection timeout"),
    ] {
        assert!(
            text.iter()
                .any(|line| line.contains(&format!("[{level}]  [GUI]")) && line.contains(message)),
            "{text:?}"
        );
    }
}

#[test]
fn log_export_button_opens_a_compact_dialog_with_a_safe_default_each_time() {
    for size in [egui::vec2(420.0, 360.0), egui::vec2(1200.0, 900.0)] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        crate::app::configure_style(&ctx);
        let draw = |app: &mut App, events| {
            ctx.run(crate::tests::frame_input(size, events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.log_contents(ui));
            })
        };
        let rect = |name| {
            ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name)))
                .unwrap()
        };
        let click = |rect: egui::Rect| crate::tests::click_events(rect.center());
        for _ in 0..3 {
            let _ = draw(&mut app, vec![]);
        }
        let _ = draw(&mut app, click(rect("test-log-export-open")));
        assert_eq!(app.log_export_options, Some(true), "viewport: {size:?}");
        let _ = draw(&mut app, vec![]);
        let modal = rect("test-log-export-modal");
        assert!(
            ctx.content_rect().shrink(30.0).contains_rect(modal),
            "{modal:?}"
        );
        assert!(
            modal.width() <= 450.0 && modal.height() < 300.0,
            "{modal:?}"
        );
        let (choice, hint) = ctx
            .data(|d| {
                d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-log-export-options"))
            })
            .unwrap();
        let (save, cancel) = ctx
            .data(|d| {
                d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-log-export-actions"))
            })
            .unwrap();
        assert!(
            (12.0..48.0).contains(&(save.top() - hint.bottom())),
            "{hint:?} {save:?}"
        );
        assert!(save.left() > cancel.right());
        let warning = draw(&mut app, click(choice));
        assert_eq!(app.log_export_options, Some(false));
        let text = crate::tests::frame_text(&warning);
        assert!(
            text.iter().any(|label| label
                == crate::tr!("Der unveränderte Export kann sensible Daten enthalten.")),
            "{text:?}"
        );
        let _ = draw(&mut app, vec![]);
        let (_, cancel) = ctx
            .data(|d| {
                d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-log-export-actions"))
            })
            .unwrap();
        let _ = draw(&mut app, click(cancel));
        assert_eq!(app.log_export_options, None);
        let _ = draw(&mut app, vec![]);
        let _ = draw(&mut app, click(rect("test-log-export-open")));
        assert_eq!(app.log_export_options, Some(true));
    }
}

#[test]
fn log_export_dialog_submits_the_selected_mode_only_on_save() {
    for anonymized in [true, false] {
        let ctx = egui::Context::default();
        let mut options = Some(anonymized);
        let mut draw = |events| {
            let mut export = None;
            let _ = ctx.run(
                crate::tests::frame_input(egui::vec2(800.0, 600.0), events),
                |ctx| export = log_export_dialog(ctx, &mut options),
            );
            export
        };
        assert_eq!(draw(vec![]), None);
        assert_eq!(draw(vec![]), None);
        let (save, _) = ctx
            .data(|d| {
                d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-log-export-actions"))
            })
            .unwrap();
        assert_eq!(
            draw(crate::tests::click_events(save.center())),
            Some(anonymized)
        );
        assert_eq!(draw(vec![]), None);
    }
}

#[test]
fn log_severity_dropdown_changes_the_threshold_by_click() {
    use crate::diagnostics::Severity;
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(900.0, 600.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.log_contents(ui));
            },
        )
    };
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let filter = ctx
        .data(|data| data.get_temp::<egui::Rect>(egui::Id::new("test-log-severity-filter")))
        .unwrap();
    let _ = draw(&mut app, crate::tests::click_events(filter.center()));
    let _ = draw(&mut app, vec![]);
    let option = ctx
        .data(|data| {
            data.get_temp::<egui::Rect>(egui::Id::new(("test-log-severity-option", Severity::Warn)))
        })
        .unwrap();
    let _ = draw(&mut app, crate::tests::click_events(option.center()));
    assert_eq!(app.log_severity, Severity::Warn);
}

#[test]
fn lazy_scroll_small_response_pages_do_not_autofetch_the_entire_history() {
    use factory_protocol::desktop_reads::*;
    let mut app = crate::tests::fixture();
    let query = ViewQuery {
        view: "tasks".into(),
        bucket: Bucket::Archive,
        ..Default::default()
    };
    app.backend.set_desktop_scope(query.clone());
    app.backend.desktop_loaded();
    let cursor = PageCursor {
        sort_key: 10,
        id: TicketId::new().to_string(),
    };
    app.desktop_window = Some((query.clone(), Some(cursor.clone()), None, vec![], None));
    app.desktop_cached_pages = crate::scroll_window::MAX_PAGES;
    app.load_scroll_edge(Some(crate::list_scroll::Edge::FillOlder));
    assert!(
        app.backend.desktop_query_is_current(&query),
        "A small viewport buffer is not permission to drain history"
    );
    app.load_scroll_edge(Some(crate::list_scroll::Edge::Older));
    let requested = ViewQuery {
        before_key: Some(cursor.sort_key),
        before_id: Some(cursor.id),
        ..query
    };
    assert!(
        app.backend.desktop_query_is_current(&requested),
        "A real scroll gesture can request the next page"
    );
}

#[test]
fn lazy_scroll_archive_virtualizes_and_keeps_its_anchor_when_old_pages_are_evicted() {
    use factory_protocol::desktop_reads::*;
    for size in [egui::vec2(760.0, 460.0), egui::vec2(1440.0, 900.0)] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
        let project = app.settings.project.unwrap();
        let mut pages = Vec::new();
        for high in [150, 125, 100, 75] {
            let mut page = crate::scroll_window::tests::page(&snapshot, high);
            for row in &mut page.rows {
                row.project_id = project;
            }
            pages.push(page.rows);
        }
        snapshot
            .server_capabilities
            .extend([CAPABILITY.into(), SCROLL_CAPABILITY.into()]);
        let query = ViewQuery {
            view: "tasks".into(),
            project: Some(project),
            bucket: Bucket::Archive,
            ..Default::default()
        };
        app.backend.set_desktop_scope(query.clone());
        app.backend.desktop_loaded();
        let next = PageCursor {
            sort_key: 76,
            id: pages[2][24].id.to_string(),
        };
        app.desktop_window = Some((query, Some(next), None, vec![], None));
        let replace = |app: &mut App, snapshot: &mut Snapshot, rows: Vec<IntentRow>| {
            snapshot.tickets = rows.iter().map(IntentRow::list_ticket).collect();
            app.desktop_attachments = rows.iter().map(|r| (r.id, 0)).collect();
        };
        replace(&mut app, &mut snapshot, pages[..3].concat());
        let draw = |app: &mut App, snapshot: &Snapshot, events| {
            for row in pages.iter().flatten() {
                ctx.data_mut(|d| {
                    d.remove::<egui::Rect>(egui::Id::new(("test-archive-row", row.id)))
                });
            }
            let _ = ctx.run(crate::tests::frame_input(size, events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.scrolling_indexed_archive(ui, snapshot, project)
                });
            });
        };
        draw(&mut app, &snapshot, vec![]);
        let last = pages[2][24].id;
        let rect =
            |id| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-archive-row", id))));
        assert!(rect(pages[0][0].id).is_some());
        assert!(rect(last).is_none(), "Only viewport rows are drawn");
        let (scroll_id, mut state, content, viewport) = ctx.data(|d| {
            d.get_temp::<(egui::Id, egui::scroll_area::State, egui::Vec2, egui::Rect)>(
                egui::Id::new("test-indexed-archive-scroll"),
            )
            .unwrap()
        });
        state.offset.y = (content.y - viewport.height()).max(0.0);
        state.store(&ctx, scroll_id);
        let events = vec![
            egui::Event::PointerMoved(size.to_pos2() * 0.5),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -120.0),
                modifiers: Default::default(),
            },
        ];
        draw(&mut app, &snapshot, events);
        draw(&mut app, &snapshot, vec![]);
        let before = rect(last).expect("Last cached row is visible after scrolling");
        replace(&mut app, &mut snapshot, pages[1..4].concat());
        draw(&mut app, &snapshot, vec![]);
        let after = rect(last).expect("Evicting a page must retain the visible anchor");
        assert!(
            (before.top() - after.top()).abs() <= 1.0,
            "{size:?}: {before:?} -> {after:?}"
        );
        assert_eq!(app.desktop_attachments.len(), 75);
    }
}
#[test]
fn excerpts_do_not_split_unicode_and_are_marked() {
    assert_eq!(design::elide("Grüße界", 5), "Grüße…");
    assert_eq!(design::elide("abc", 3), "abc");
}

#[test]
fn archive_rows_stay_virtualized_and_append_without_moving_the_viewport() {
    use crate::intent_archive::tests::row;
    for size in [egui::vec2(760.0, 460.0), egui::vec2(1440.0, 900.0)] {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let ctx = app.backend.context().clone();
        let snapshot = app.snapshot.clone().unwrap();
        let summary = IntentArchiveSummary {
            count: 100,
            version: 1,
        };
        app.intent_archive
            .select(project, "", true, summary, std::time::Instant::now());
        let rows: Vec<_> = (51..=100).rev().map(row).collect();
        let first = rows[0].id;
        let second = rows[1].id;
        let last = rows.last().unwrap().id;
        let cursor = IntentArchiveCursor {
            created_unix_ms: 51,
            id: last,
        };
        app.intent_archive.pending = Some(1);
        app.intent_archive.receive(
            1,
            Ok(IntentArchivePage {
                rows,
                next_before: Some(cursor),
            }),
            &Default::default(),
        );
        let draw = |app: &mut App, events| {
            let _ = ctx.run(crate::tests::frame_input(size, events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.paged_intent_archive(ui, &snapshot, project, summary)
                });
            });
        };
        let rect =
            |id| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-archive-row", id))));
        draw(&mut app, vec![]);
        assert!(rect(first).is_some());
        assert!(rect(last).is_none());
        assert_eq!(rect(first).unwrap().width(), rect(second).unwrap().width());
        let position = size.to_pos2() * 0.5;
        draw(
            &mut app,
            vec![
                egui::Event::PointerMoved(position),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -9000.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        for _ in 0..3 {
            draw(&mut app, vec![]);
        }
        let before = rect(last).expect("oldest loaded row should now be visible");
        app.intent_archive.pending = Some(2);
        app.intent_archive.receive(
            2,
            Ok(IntentArchivePage {
                rows: (1..=50).rev().map(row).collect(),
                next_before: None,
            }),
            &Default::default(),
        );
        draw(&mut app, vec![]);
        let after = rect(last).unwrap();
        assert!(
            (before.top() - after.top()).abs() <= 1.0,
            "{before:?} -> {after:?}"
        );
    }
}
