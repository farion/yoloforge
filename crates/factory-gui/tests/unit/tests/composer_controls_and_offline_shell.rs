#[test]
fn task_advanced_toggle_hides_choices_and_second_divider_by_default() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .server_capabilities
        .push(INTENT_RUNNER_CAPABILITY.into());
    let project = app.settings.project.unwrap();
    let mut dialog = Dialog::task(app.server.clone(), project, None);
    let Dialog::Task(task) = &mut dialog else {
        unreachable!()
    };
    let id = task.id;
    task.draft.prompt = "Eingabe beim Einklappen behalten".into();
    task.draft.local_mcps = Some(vec![]);
    let ctx = app.backend.context().clone();
    let render = |dialog: &mut Dialog, app: &mut App, events| {
        ctx.run(frame_input(egui::vec2(1360.0, 900.0), events), |ctx| {
            assert!(!dialog.show(ctx, app));
        })
    };
    for expanded in [false, true, false] {
        for _ in 0..4 {
            let _ = render(&mut dialog, &mut app, vec![]);
        }
        let output = render(&mut dialog, &mut app, vec![]);
        let text = frame_text(&output);
        assert_eq!(
            text.iter().any(|t| t == "Projektwissen hinzufügen"),
            expanded
        );
        assert_eq!(text.iter().any(|t| t == "MCPs"), expanded);
        assert_eq!(text.iter().any(|t| t == "Auto Runner"), expanded);
        assert_eq!(text.iter().filter(|t| t.as_str() == "Grill me").count(), 1);
        let advanced: egui::Rect = ctx
            .data_mut(|d| d.get_temp(egui::Id::new(("test-task-advanced", id))))
            .unwrap();
        let grill_me: egui::Rect = ctx
            .data_mut(|d| d.get_temp(egui::Id::new(("test-task-grill-me", id))))
            .unwrap();
        let submit: egui::Rect = ctx
            .data_mut(|d| d.get_temp(egui::Id::new(("test-task-action", id, false))))
            .unwrap();
        assert!(advanced.right() < grill_me.left() && grill_me.right() < submit.left());
        assert!((advanced.center().y - submit.center().y).abs() < 1.0);
        assert!((grill_me.center().y - submit.center().y).abs() < 1.0);
        let Dialog::Task(task) = &dialog else {
            unreachable!()
        };
        assert_eq!(task.advanced, expanded);
        assert_eq!(task.draft.prompt, "Eingabe beim Einklappen behalten");
        assert_eq!(task.draft.local_mcps, Some(vec![]));
        if expanded {
            let divider: egui::Rect = ctx
                .data_mut(|d| d.get_temp(egui::Id::new(("test-task-footer-divider", id))))
                .unwrap();
            let mcps: egui::Rect = ctx
                .data_mut(|d| d.get_temp(egui::Id::new(("test-task-mcps", id))))
                .unwrap();
            assert!(mcps.bottom() < divider.top() && divider.bottom() < submit.top());
        } else {
            assert!(
                ctx.memory(|m| m.area_rect(egui::Id::new(("factory-task", id))))
                    .unwrap()
                    .height()
                    < 400.0
            );
        }
        if task.draft.grill_me.is_none() {
            let _ = render(&mut dialog, &mut app, click_events(grill_me.center()));
            let Dialog::Task(task) = &dialog else {
                unreachable!()
            };
            assert_eq!(task.draft.grill_me, Some(true));
        } else {
            assert_eq!(task.draft.grill_me, Some(true));
        }
        let _ = render(&mut dialog, &mut app, click_events(advanced.center()));
    }
    assert!(app.settings.pending.is_empty());
    let Dialog::Task(fresh) = Dialog::task(app.server.clone(), project, None) else {
        unreachable!()
    };
    assert!(!fresh.advanced);
    assert_eq!(fresh.draft.grill_me, None);
}

#[test]
fn dropdowns_use_available_height_and_scroll_only_on_overflow() {
    let app = fixture();
    let ctx = app.backend.context().clone();
    for (height, count) in [(420.0, 4), (900.0, 8), (420.0, 30)] {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, height));
        let id = egui::Id::new(("dropdown-height", count));
        let mut selected = None;
        let mut render = |events, open| {
            let mut rows = vec![];
            let mut button = egui::Rect::NOTHING;
            let mut popup = id;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add_space(height - 70.0);
                        let response = egui::ComboBox::from_id_salt(id)
                            .width(240.0)
                            .selected_text("Auswahl")
                            .show_ui(ui, |ui| {
                                for index in 0..count {
                                    let row = design::navigation_row(
                                        ui,
                                        &format!("Option {index}"),
                                        selected == Some(index),
                                        None,
                                    );
                                    rows.push((row.rect, ui.clip_rect()));
                                    if row.clicked() {
                                        selected = Some(index);
                                        ui.close();
                                    }
                                }
                            })
                            .response;
                        button = response.rect;
                        popup = response.id.with("popup");
                        if open {
                            egui::Popup::open_id(ctx, popup);
                        }
                    });
                },
            );
            (rows, button, popup)
        };
        let _ = render(vec![], true);
        // Popup sizing and placement settle over subsequent frames.
        for _ in 0..4 {
            let _ = render(vec![], false);
        }
        let (rows, button, popup) = render(vec![], false);
        assert_eq!(rows.len(), count);
        let popup_rect = ctx.memory(|m| m.area_rect(popup)).unwrap();
        assert!(
            screen.contains_rect(popup_rect),
            "{popup_rect:?} outside {screen:?}"
        );
        if count <= 8 {
            assert!(
                popup_rect.bottom() <= button.top(),
                "Menu should open above the button"
            );
            for (row, clip) in &rows {
                assert!(
                    clip.contains_rect(*row),
                    "Fitting option clipped: {row:?}, clip {clip:?}"
                );
            }
            let _ = render(click_events(rows.last().unwrap().0.center()), false);
        } else {
            let (last, clip) = rows.last().unwrap();
            assert!(
                !clip.contains_rect(*last),
                "Overflow must remain scrollable"
            );
            let events = vec![
                egui::Event::PointerMoved(popup_rect.center()),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -300.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            let _ = render(events, false);
            let (scrolled, _, _) = render(vec![], false);
            assert!(
                scrolled[0].0.top() < rows[0].0.top(),
                "Overflow should scroll with the wheel"
            );
        }
        drop(render);
        if count <= 8 {
            assert_eq!(selected, Some(count - 1));
        }
        egui::Popup::close_id(&ctx, popup);
    }
}

#[test]
fn checkboxes_have_a_global_comfortable_gap_before_their_labels() {
    let app = fixture();
    let ctx = app.backend.context().clone();
    assert_eq!(ctx.style().spacing.icon_spacing, 12.0);
    let mut checked = false;
    let mut rows = vec![];
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            rows.push((
                "Aktive Checkbox",
                ui.checkbox(&mut checked, "Aktive Checkbox").rect,
            ));
            ui.add_enabled_ui(false, |ui| {
                rows.push((
                    "Deaktivierte Checkbox",
                    ui.checkbox(&mut checked, "Deaktivierte Checkbox").rect,
                ));
            });
        });
    });
    for (label, rect) in rows {
        let text_position = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text) if text.galley.job.text == label => Some(text.pos),
                _ => None,
            })
            .unwrap();
        let gap = text_position.x - rect.left() - ctx.style().spacing.icon_width;
        assert!(gap >= 11.5, "{label}: {gap}");
    }
}

#[test]
fn task_action_checkboxes_persist_and_offline_has_one_action_without_mcps() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let mut dialog = Dialog::task(app.server.clone(), project, None);
    let Dialog::Task(task) = &dialog else {
        unreachable!()
    };
    let id = task.id;
    let ctx = app.backend.context().clone();
    let render = |dialog: &mut Dialog, app: &mut App, events| {
        ctx.run(frame_input(egui::vec2(1360.0, 900.0), events), |ctx| {
            assert!(!dialog.show(ctx, app));
        })
    };
    for _ in 0..3 {
        let _ = render(&mut dialog, &mut app, vec![]);
    }
    for key in ["test-task-keep-open", "test-task-as-draft"] {
        let rect: egui::Rect = ctx
            .data_mut(|d| d.get_temp(egui::Id::new((key, id))))
            .unwrap();
        let _ = render(&mut dialog, &mut app, click_events(rect.center()));
    }
    assert!(app.settings.task_keep_open && app.settings.task_as_draft);
    assert!(app.settings_dirty);
    let output = render(&mut dialog, &mut app, vec![]);
    let text = frame_text(&output);
    assert_eq!(
        text.iter()
            .filter(|t| t.as_str() == "Entwurf & neu")
            .count(),
        1
    );
    assert!(!text
        .iter()
        .any(|t| t == "Einreihen" || t == "Einreihen & neu"));
    let saved = serde_json::to_value(&app.settings).unwrap();
    let mut restored = fixture();
    restored.settings = serde_json::from_value(saved).unwrap();
    restored.online = false;
    let mut offline = Dialog::task(restored.server.clone(), project, None);
    let Dialog::Task(task) = &mut offline else {
        unreachable!()
    };
    let offline_id = task.id;
    task.draft.prompt = "Offline und danach direkt weiter".into();
    let ctx = restored.backend.context().clone();
    let render = |dialog: &mut Dialog, app: &mut App, events| {
        ctx.run(frame_input(egui::vec2(1360.0, 900.0), events), |ctx| {
            assert!(!dialog.show(ctx, app));
        })
    };
    for _ in 0..3 {
        let _ = render(&mut offline, &mut restored, vec![]);
    }
    let output = render(&mut offline, &mut restored, vec![]);
    let text = frame_text(&output);
    assert!(text.iter().any(|t| t == "Nicht schließen"));
    assert!(text.iter().any(|t| t == "Vorbereiten & neu"));
    assert!(!text
        .iter()
        .any(|t| t == "Entwurf" || t == "MCPs" || t == "Lokal vorbereiten"));
    let _ = render(
        &mut offline,
        &mut restored,
        enter_events(egui::Modifiers::NONE),
    );
    let _ = render(&mut offline, &mut restored, vec![]);
    assert!(
        matches!(&offline, Dialog::Task(task) if task.id != offline_id && task.draft.prompt.is_empty())
    );
    assert_eq!(restored.settings.offline_tasks.len(), 1);
    assert!(restored.settings.pending.is_empty());
    assert!(restored.settings.task_keep_open && restored.settings.task_as_draft);
}

#[test]
fn task_advanced_options_use_two_rows_without_widening_the_dialog() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .server_capabilities
        .push(INTENT_RUNNER_CAPABILITY.into());
    crate::model_settings::seed(&mut app, true);
    let project = app.settings.project.unwrap();
    let factory = app.models.factory.value.as_mut().unwrap();
    factory.default_model.as_mut().unwrap().model_id = "gpt-6.2-sol".into();
    factory.accesses[0].models = vec!["gpt-6.2-sol".into()];
    app.models.projects.entry(project).or_default().value =
        Some(factory_protocol::models::ProjectModelSettings {
            reasoning: Default::default(),
            revision: Revision(1),
            roles: Default::default(),
        });
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(1360.0, 900.0), egui::vec2(680.0, 400.0)] {
        let mut dialog = Dialog::task(app.server.clone(), project, None);
        let Dialog::Task(task) = &dialog else {
            unreachable!()
        };
        let id = task.id;
        let modal_id = egui::Id::new(("factory-task", id));
        let modal_rect = || ctx.memory(|m| m.area_rect(modal_id)).unwrap();
        let render = |app: &mut App, dialog: &mut Dialog| {
            ctx.run(frame_input(size, vec![]), |ctx| {
                dialog.show(ctx, app);
            })
        };
        for _ in 0..3 {
            let _ = render(&mut app, &mut dialog);
        }
        let collapsed = modal_rect();
        let Dialog::Task(task) = &mut dialog else {
            unreachable!()
        };
        task.advanced = true;
        for _ in 0..3 {
            let _ = render(&mut app, &mut dialog);
        }
        let output = render(&mut app, &mut dialog);
        let expanded = modal_rect();
        assert!(
            (expanded.width() - collapsed.width()).abs() < 1.0,
            "{collapsed:?} {expanded:?}"
        );
        let text = frame_text(&output);
        assert!(text
            .iter()
            .any(|t| t == "Default (gpt-6.2-sol / OpenAI Arbeit)"));
        assert!(text.iter().any(|t| t == "Projektwissen hinzufügen"));
        assert!(!text
            .iter()
            .any(|t| t == "Implementer-Modell" || t == "OpenAI Arbeit · gpt-6.2-sol"));

        let rect = |key| {
            ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new((key, id))))
                .unwrap()
        };
        let (model, runner) = (rect("test-task-model"), rect("test-task-runner"));
        let (knowledge, attachments, mcps) = (
            rect("test-task-knowledge"),
            rect("test-task-attachments"),
            rect("test-task-mcps"),
        );
        let divider = rect("test-task-footer-divider");
        let queue: egui::Rect = ctx
            .data_mut(|d| d.get_temp(egui::Id::new(("test-task-action", id, false))))
            .unwrap();
        let (body, _): (egui::Rect, egui::Vec2) = ctx
            .data_mut(|d| d.get_temp(modal_id.with("test-body-scroll")))
            .unwrap();
        assert!(body.bottom() <= model.top());
        assert!(model.width() >= 300.0 && model.width() <= 421.0);
        assert!(
            model.right() < runner.left() && (model.center().y - runner.center().y).abs() < 1.0
        );
        assert!(model.bottom().max(runner.bottom()) < knowledge.top());
        assert!(knowledge.right() < attachments.left() && attachments.right() < mcps.left());
        for action in [attachments, mcps] {
            assert!((action.center().y - knowledge.center().y).abs() < 1.0);
        }
        assert!(mcps.bottom() < divider.top() && divider.bottom() < queue.top());
        for control in [model, runner, knowledge, attachments, mcps, queue] {
            assert!(
                expanded.contains_rect(control) && control.bottom() <= size.y,
                "{control:?} in {expanded:?}"
            );
        }
    }
    assert!(app.settings.pending.is_empty());
}

#[test]
fn overview_is_the_start_destination_and_survives_offline_fallback() {
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx, String::new(), None, None);
    assert_eq!(app.settings.page, Page::Overview);
    app.enter_offline_mode();
    assert_eq!(app.page(), Page::Tasks);
    app.connecting = true;
    let output = ctx.run(frame_input(egui::vec2(1340.0, 900.0), vec![]), |ctx| {
        app.draw_shell(ctx)
    });
    assert_eq!(app.page(), Page::Overview);
    assert!(crate::skeleton::tests::overview_visible(&output));
    app.connecting = false;
    app.online = true;
    assert_eq!(app.page(), Page::Overview);
}

#[test]
fn offline_shell_redirects_disables_navigation_and_shows_status_in_header() {
    let mut app = fixture();
    let snapshot = app.snapshot.clone().unwrap();
    app.cache_projects(&snapshot.projects);
    app.set_page(Page::Releases);
    assert_eq!(app.page(), Page::Releases);
    app.dialog = Some(Dialog::FactorySettings);
    app.backend
        .emit_for_test(crate::backend::Event::Snapshot(Err("network gone".into())));
    app.receive();
    assert!(!app.online);
    assert_eq!(app.page(), Page::Tasks);
    assert_eq!(app.active_tab, 0);
    assert!(app.dialog.is_none());
    app.snapshot = None; // A restart still has the server-scoped project cache.
    app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    app.settings.page = Page::Synchronization; // A saved Sync view cannot open before connection.
    assert_eq!(app.project().unwrap().id, snapshot.projects[0].id);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| shell_frame(app, egui::vec2(1360.0, 900.0), events);
    for _ in 0..3 {
        let _ = render(&mut app, vec![]);
    }
    assert_eq!(app.page(), Page::Tasks);
    let output = render(&mut app, vec![]);
    let text = frame_text(&output);
    assert!(!text.iter().any(|t| t == "Keine Verbindung zum Server"
        || t == "Bereite Aufgaben für ein gespeichertes Projekt vor."));
    assert!(text
        .iter()
        .any(|t| t == crate::tr!("Noch keine lokal vorbereiteten Aufgaben für dieses Projekt.")));
    assert!(text.iter().any(|t| t == Page::Tasks.icon()));
    let (bounds, state): (egui::Rect, egui::Rect) = ctx
        .data_mut(|d| d.get_temp(egui::Id::new("test-list-empty-state")))
        .unwrap();
    assert!(bounds.height() > 200.0);
    assert!(
        (bounds.center() - state.center()).length() < 1.0,
        "{bounds:?} {state:?}"
    );
    let connection: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::new("test-header-connect")))
        .unwrap();
    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Text(text) if connection.contains(text.pos)
            && text.galley.job.text == "Nicht verbunden" && text.fallback_color == crate::app::MUTED)));
    assert!(!text.iter().any(|t| t.starts_with("Offline-Modus:")));
    for (navigation, page) in [
        ("test-project-navigation", Page::Releases),
        ("test-project-navigation", Page::Synchronization),
        ("test-factory-navigation", Page::Infrastructure),
        ("test-project-navigation", Page::Overview),
    ] {
        let rect: egui::Rect = ctx
            .data_mut(|d| d.get_temp(egui::Id::new((navigation, page))))
            .unwrap();
        assert_hover_tooltip(
            &ctx,
            rect.center(),
            crate::tr!("Keine Verbindung zum Server."),
            |events| render(&mut app, events),
        );
        let _ = render(&mut app, click_events(rect.center()));
        assert_eq!(app.page(), Page::Tasks);
    }
    app.set_page(Page::Synchronization);
    assert_eq!(app.page(), Page::Tasks);
    app.set_page(Page::Settings);
    assert!(app.dialog.is_none());
    let settings: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::new(("test-icon-button", Page::Settings.title()))))
        .unwrap();
    assert_hover_tooltip(
        &ctx,
        settings.center(),
        crate::tr!("Keine Verbindung zum Server."),
        |events| render(&mut app, events),
    );
    let _ = render(&mut app, click_events(settings.center()));
    assert!(app.dialog.is_none());
    assert_eq!(app.page(), Page::Tasks);
    let version: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::new("test-sidebar-version")))
        .unwrap();
    let _ = render(&mut app, click_events(version.center()));
    assert!(matches!(app.dialog.take(), Some(Dialog::About)));
    let (_, menu): (egui::Rect, egui::Rect) = ctx
        .data_mut(|d| d.get_temp(egui::Id::new("test-project-controls")))
        .unwrap();
    assert_hover_tooltip(
        &ctx,
        menu.center(),
        crate::tr!("Keine Verbindung zum Server."),
        |events| render(&mut app, events),
    );
    let output = render(&mut app, click_events(menu.center()));
    let text = frame_text(&output);
    assert!(!text.iter().any(|t| t == "Projekteinstellungen"));
    app.new_task();
    assert!(matches!(&app.dialog, Some(Dialog::Task(task)) if !task.read_only));
    assert!(app.settings.pending.is_empty());
}
