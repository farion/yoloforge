use super::*;

use crate::tests::shell_frame as frame;

fn rect(app: &App, key: impl std::hash::Hash) -> egui::Rect {
    app.backend
        .context()
        .data(|d| d.get_temp(egui::Id::new(key)))
        .unwrap()
}

#[test]
fn list_creation_icons_are_in_the_header_and_intents_still_open_offline() {
    fn contains_icon(shape: &egui::Shape, rect: egui::Rect, icon: &str) -> bool {
        match shape {
            egui::Shape::Text(shape) => rect.contains(shape.pos) && shape.galley.text() == icon,
            egui::Shape::Vec(shapes) => shapes.iter().any(|shape| contains_icon(shape, rect, icon)),
            _ => false,
        }
    }
    for size in [egui::vec2(900.0, 700.0), egui::vec2(1360.0, 1100.0)] {
        for page in [Page::Sessions, Page::Tasks] {
            let mut app = fixture();
            app.set_page(page);
            for _ in 0..3 {
                frame(&mut app, size, vec![]);
            }
            let ctx = app.backend.context().clone();
            let output = frame(&mut app, size, vec![]);
            let (add, _) = ctx
                .data(|d| {
                    d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-list-header-add", page)))
                })
                .unwrap();
            let (icon, other) = if page == Page::Sessions {
                (
                    egui_phosphor::regular::CHAT_CIRCLE,
                    egui_phosphor::regular::PLUS,
                )
            } else {
                (
                    egui_phosphor::regular::PLUS,
                    egui_phosphor::regular::CHAT_CIRCLE,
                )
            };
            assert!(output
                .shapes
                .iter()
                .any(|shape| contains_icon(&shape.shape, add, icon)));
            assert!(!output
                .shapes
                .iter()
                .any(|shape| contains_icon(&shape.shape, add, other)));
            let header = rect(&app, "test-page-header");
            assert!(header.contains_rect(add), "{page:?}: {header:?} {add:?}");
            assert!((header.right() - add.right() - 22.0).abs() < 1.0);
            assert!(
                ctx.data(
                    |d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-session-add-manual"))
                )
                .is_none()
            );
            app.online = false;
            frame(&mut app, size, vec![]);
            let (add, enabled) = ctx
                .data(|d| {
                    d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-list-header-add", page)))
                })
                .unwrap();
            assert_eq!(enabled, page == Page::Tasks);
            frame(&mut app, size, click_events(add.center()));
            if page == Page::Tasks {
                assert!(matches!(app.dialog, Some(Dialog::Task(_))));
            } else {
                assert!(app.settings.pending.is_empty());
            }
        }
    }
}

#[test]
fn sidebar_creation_buttons_have_exactly_one_tooltip() {
    for collapsed in [false, true] {
        for (page, label) in [
            (Page::Tasks, crate::tr!("+ Intent")),
            (Page::Sessions, crate::tr!("+ Chat")),
        ] {
            let mut app = fixture();
            app.settings.sidebar_collapsed = collapsed;
            app.fixture_snapshot_mut()
                .server_capabilities
                .push(factory_protocol::directs::CAPABILITY.into());
            let size = egui::vec2(1360.0, 1100.0);
            for _ in 0..3 {
                frame(&mut app, size, vec![]);
            }
            let ctx = app.backend.context().clone();
            let target = if collapsed {
                ctx.data(|d| {
                    d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-rail-add", page)))
                })
                .unwrap()
                .0
            } else {
                rect(&app, ("test-navigation-action", label))
            };
            let text = hover_frame_text(&ctx, target.center(), |events| {
                frame(&mut app, size, events)
            });
            assert_eq!(
                text.iter().filter(|text| text.as_str() == label).count(),
                1,
                "Exactly one tooltip for {page:?}, collapsed={collapsed}: {text:?}"
            );
        }
    }
}

#[test]
fn sidebar_creation_icons_and_project_menu_surface_match_their_actions() {
    fn fills(shape: &egui::Shape, rect: egui::Rect, colors: &mut Vec<egui::Color32>) {
        match shape {
            egui::Shape::Rect(shape) if shape.rect == rect => colors.push(shape.fill),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    fills(shape, rect, colors);
                }
            }
            _ => {}
        }
    }
    fn texts_in(shape: &egui::Shape, rect: egui::Rect, texts: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(shape) if rect.contains(shape.pos) => {
                texts.push(shape.galley.text().to_owned())
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    texts_in(shape, rect, texts);
                }
            }
            _ => {}
        }
    }
    let mut app = fixture();
    for collapsed in [false, true] {
        app.settings.sidebar_collapsed = collapsed;
        frame(&mut app, egui::vec2(1360.0, 1100.0), vec![]);
        let output = frame(&mut app, egui::vec2(1360.0, 1100.0), vec![]);
        if !collapsed {
            let (selector, menu) = app
                .backend
                .context()
                .data(|d| {
                    d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-project-controls"))
                })
                .unwrap();
            let mut menu_fills = vec![];
            let mut selector_fills = vec![];
            for shape in &output.shapes {
                fills(&shape.shape, menu, &mut menu_fills);
                fills(&shape.shape, selector, &mut selector_fills);
            }
            assert!(menu_fills
                .iter()
                .any(|color| *color != egui::Color32::TRANSPARENT));
            assert_eq!(
                menu_fills, selector_fills,
                "Project controls share the neutral button surface"
            );
            assert_eq!(menu.height(), selector.height());
        }
        for (page, label, icon) in [
            (
                Page::Tasks,
                crate::tr!("+ Intent"),
                egui_phosphor::regular::PLUS,
            ),
            (
                Page::Sessions,
                crate::tr!("+ Chat"),
                egui_phosphor::regular::CHAT_CIRCLE,
            ),
        ] {
            let action = if collapsed {
                app.backend
                    .context()
                    .data(|d| {
                        d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-rail-add", page)))
                    })
                    .unwrap()
                    .0
            } else {
                rect(&app, ("test-navigation-action", label))
            };
            let mut texts = vec![];
            for shape in &output.shapes {
                texts_in(&shape.shape, action, &mut texts);
            }
            assert!(texts.iter().any(|text| text == icon), "{page:?}: {texts:?}");
        }
    }
}

#[test]
fn sidebar_rail_uses_existing_square_logo_only_when_collapsed() {
    let mut app = fixture();
    for collapsed in [false, true, false] {
        app.settings.sidebar_collapsed = collapsed;
        frame(&mut app, egui::vec2(760.0, 360.0), vec![]);
        let uri = app
            .backend
            .context()
            .data(|d| d.get_temp::<&'static str>(egui::Id::new("test-header-logo-uri")))
            .unwrap();
        let logo = rect(&app, "test-header-logo");
        assert_eq!(
            uri,
            if collapsed {
                "bytes://yolosquarelogo.png"
            } else {
                "bytes://yoloforgelogo.png"
            }
        );
        if collapsed {
            assert_eq!(logo.size(), egui::Vec2::splat(36.0));
            assert!(
                logo.right() <= 56.0,
                "Compact logo stays above the sidebar rail"
            );
        } else {
            assert!(
                logo.width() > logo.height(),
                "Expanded sidebar keeps the full wordmark"
            );
        }
        assert!(rect(&app, "test-global-header").contains_rect(logo));
        assert!(!logo.intersects(rect(&app, "test-sidebar-toggle")));
    }
}

#[test]
fn sidebar_rail_toggle_persists_both_widths_and_does_not_expand_on_hover() {
    let mut app = fixture();
    let size = egui::vec2(1360.0, 900.0);
    for collapsed in [false, true, false] {
        frame(&mut app, size, vec![]);
        assert_eq!(
            rect(&app, "test-sidebar-panel").width(),
            if collapsed { 56.0 } else { 300.0 }
        );
        assert_eq!(app.settings.sidebar_collapsed, collapsed);
        let encoded = serde_json::to_value(&app.settings).unwrap();
        let restored: crate::persistence::Settings = serde_json::from_value(encoded).unwrap();
        assert_eq!(restored.sidebar_collapsed, collapsed);
        let toggle = rect(&app, "test-sidebar-toggle").center();
        assert!(rect(&app, "test-global-header").contains_rect(rect(&app, "test-sidebar-toggle")));
        assert!(!rect(&app, "test-header-logo").intersects(rect(&app, "test-sidebar-toggle")));
        frame(&mut app, size, vec![egui::Event::PointerMoved(toggle)]);
        assert_eq!(app.settings.sidebar_collapsed, collapsed);
        frame(&mut app, size, click_events(toggle));
        assert_eq!(app.settings.sidebar_collapsed, !collapsed);
        assert!(app.settings_dirty);
    }
    let old: crate::persistence::Settings = serde_json::from_value(json!({})).unwrap();
    assert!(!old.sidebar_collapsed);
}

#[test]
fn sidebar_rail_navigation_and_creation_have_separate_targets() {
    let mut app = fixture();
    app.settings.sidebar_collapsed = true;
    app.settings.page = Page::Overview;
    app.fixture_snapshot_mut()
        .server_capabilities
        .push(factory_protocol::directs::CAPABILITY.into());
    let size = egui::vec2(1360.0, 1100.0);
    frame(&mut app, size, vec![]);
    let ctx = app.backend.context().clone();
    let action = |page| {
        ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-rail-add", page))))
            .unwrap()
    };
    let selector = rect(&app, "test-project-selector");
    let chat_add = action(Page::Sessions).0;
    let intent_add = action(Page::Tasks).0;
    let chats = rect(&app, ("test-project-navigation", Page::Sessions));
    assert!(selector.bottom() <= chat_add.top());
    assert!(chat_add.bottom() <= intent_add.top());
    assert!(intent_add.bottom() <= chats.top());
    for page in [Page::Sessions, Page::Tasks] {
        let nav = rect(&app, ("test-project-navigation", page));
        let (add, enabled) = action(page);
        assert!(enabled);
        assert_eq!(nav.width(), 44.0);
        assert_eq!(nav.height(), 44.0);
        assert_eq!(nav.size(), add.size());
        assert_eq!(nav.center().x, add.center().x);
        assert!(add.bottom() <= nav.top());
        assert!(!nav.intersects(add));
        frame(&mut app, size, click_events(nav.center()));
        assert_eq!(app.settings.page, page);
        assert!(app.dialog.is_none(), "Navigation must not create an Intent");
    }
    let (add, _) = action(Page::Tasks);
    frame(&mut app, size, click_events(add.center()));
    assert!(matches!(app.dialog, Some(Dialog::Task(_))));
    app.dialog = None;
    let page_before_create = app.settings.page;
    let (add, _) = action(Page::Sessions);
    frame(&mut app, size, click_events(add.center()));
    assert_eq!(app.settings.page, page_before_create);
    assert!(app
        .settings
        .pending
        .iter()
        .any(|write| write.path == "/v1/directs"));
    app.online = false;
    frame(&mut app, size, vec![]);
    assert!(
        !action(Page::Sessions).1,
        "Offline chat creation keeps its permission"
    );
    assert!(
        action(Page::Tasks).1,
        "Offline Intent drafts remain available"
    );
    app.online = true;
    app.settings.project = None;
    frame(&mut app, size, vec![]);
    for page in [Page::Sessions, Page::Tasks] {
        assert!(!action(page).1, "Creation requires a selected project");
    }
}

#[test]
fn sidebar_rail_small_window_scrolls_footer_but_keeps_toggle_visible() {
    let mut app = fixture();
    app.settings.sidebar_collapsed = true;
    let size = egui::vec2(760.0, 360.0);
    frame(&mut app, size, vec![]);
    let toggle = rect(&app, "test-sidebar-toggle");
    let viewport = rect(&app, "test-sidebar-viewport");
    assert!(rect(&app, "test-sidebar-version").bottom() > viewport.bottom());
    frame(
        &mut app,
        size,
        vec![
            egui::Event::PointerMoved(viewport.center()),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -2000.0),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    for _ in 0..30 {
        frame(&mut app, size, vec![]);
    }
    assert!(viewport.contains_rect(rect(&app, "test-sidebar-version")));
    assert_eq!(rect(&app, "test-sidebar-toggle"), toggle);
}

#[test]
fn sidebar_rail_project_switch_menu_and_empty_list() {
    let mut app = fixture();
    app.settings.sidebar_collapsed = true;
    let snapshot = app.fixture_snapshot_mut();
    let first = snapshot.projects[0].id;
    snapshot.projects[0].logo = None;
    let mut second = snapshot.projects[0].clone();
    second.id = ProjectId::new();
    second.name = "Zweites Projekt ohne Logo".into();
    let second_id = second.id;
    snapshot.projects.push(second);
    let size = egui::vec2(760.0, 800.0);
    let output = frame(&mut app, size, vec![]);
    let text = crate::tests::frame_text(&output);
    assert!(
        text.iter().any(|text| text == "P"),
        "Neutral initial tile without logo"
    );
    let selector = rect(&app, "test-project-selector");
    assert!(app
        .backend
        .context()
        .data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-project-controls")))
        .is_none());
    frame(&mut app, size, click_events(selector.center()));
    frame(&mut app, size, vec![]);
    let popup = rect(&app, "test-rail-project-popup");
    assert!(popup.left() >= 56.0);
    assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(popup));
    let (option, clip) = app
        .backend
        .context()
        .data(|d| {
            d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new((
                "test-project-picker-option",
                second_id,
            )))
        })
        .unwrap();
    assert!(clip.contains_rect(option));
    frame(&mut app, size, click_events(option.center()));
    assert_eq!(app.settings.project, Some(second_id));
    assert_ne!(app.settings.project, Some(first));
    frame(&mut app, size, vec![]);
    let selector = rect(&app, "test-project-selector");
    frame(&mut app, size, click_events(selector.center()));
    frame(&mut app, size, vec![]);
    let rows = app
        .backend
        .context()
        .data(|d| d.get_temp::<[egui::Rect; 5]>(egui::Id::new("test-project-menu-rows")))
        .unwrap();
    assert!(rows
        .iter()
        .all(|row| egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(*row)));
    let separator = rect(&app, "test-project-menu-separator");
    let (last_project, _) = app
        .backend
        .context()
        .data(|d| {
            d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new((
                "test-project-picker-option",
                second_id,
            )))
        })
        .unwrap();
    assert!(separator.top() >= last_project.bottom());
    assert!(rows[0].top() >= separator.bottom());
    assert_eq!(rows[0].x_range(), last_project.x_range());
    assert!(rows
        .iter()
        .all(|row| rect(&app, "test-rail-project-popup").contains_rect(*row)));
    frame(&mut app, size, click_events(rows[1].center()));
    assert!(app.dialog.is_some(), "Project settings remain reachable");
    app.dialog = None;
    app.fixture_snapshot_mut().projects.clear();
    let size = egui::vec2(760.0, 1100.0);
    frame(&mut app, size, vec![]);
    frame(&mut app, size, vec![]);
    let (create, enabled) = app
        .backend
        .context()
        .data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-create-first-project")))
        .unwrap();
    assert!(enabled);
    assert!(create.width() <= 44.0);
    frame(&mut app, size, click_events(create.center()));
    assert!(
        app.dialog.is_some(),
        "Project creation opens setup or the project editor"
    );
}

#[path = "sidebar_rail_project_menu.rs"]
mod project_menu;

#[test]
fn sidebar_rail_project_logo_and_wrapped_names_stay_inside_short_popover() {
    let app = fixture();
    let ctx = app.backend.context().clone();
    let mut projects = app.snapshot.as_ref().unwrap().projects.clone();
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(128, 128)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    projects[0].logo = Some(ProjectLogo::from_png(png.get_ref()).unwrap());
    projects[0].name =
        "Ein Projekt mit einem sehr langen vollständigen Namen, der im Picker umbricht".into();
    for n in 1..20 {
        let mut project = projects[0].clone();
        project.id = ProjectId::new();
        project.name = format!("Projekt {n}");
        projects.push(project);
    }
    let mut selected = Some(projects[0].id);
    let draw = |selected: &mut Option<ProjectId>, events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(760.0, 360.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.add_space(220.0);
                    let picker = crate::project_logo::rail_picker(
                        ui,
                        projects.iter().find(|p| Some(p.id) == *selected),
                    );
                    design::rail_popup(&picker).show(|ui| {
                        egui::ScrollArea::vertical()
                            .max_height((ui.ctx().content_rect().height() - 32.0).max(0.0))
                            .show(ui, |ui| {
                                crate::project_logo::rail_picker_options(
                                    ui,
                                    &projects,
                                    selected,
                                    |_| None,
                                    false,
                                )
                            });
                        ui.data_mut(|d| {
                            d.insert_temp(egui::Id::new("test-rail-project-popup"), ui.min_rect())
                        });
                    });
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("picker"), picker.rect));
                });
            },
        )
    };
    let _ = draw(&mut selected, vec![]);
    let trigger = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("picker")))
        .unwrap();
    let _ = draw(&mut selected, click_events(trigger.center()));
    let output = draw(&mut selected, vec![]);
    let popup = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-rail-project-popup")))
        .unwrap();
    assert!(ctx.content_rect().contains_rect(popup));
    let long = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(text) if text.galley.job.text == projects[0].name => Some(text),
            _ => None,
        })
        .unwrap();
    assert!(long.galley.rows.len() > 1);
    assert!(!long.galley.job.text.contains('…'));
    let (last, clip) = ctx
        .data(|d| {
            d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new((
                "test-project-picker-option",
                projects.last().unwrap().id,
            )))
        })
        .unwrap();
    assert!(
        last.bottom() > clip.bottom(),
        "Long lists scroll inside the window"
    );
}

#[test]
fn sidebar_rail_gears_rotate_on_existing_frames_only() {
    let ctx = egui::Context::default();
    let frame = |time, focused| {
        let input = egui::RawInput {
            time: Some(time),
            focused,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                design::navigation_icon(
                    ui,
                    Page::Overview.icon(),
                    "Overview",
                    true,
                    &[],
                    Some(design::RowIndicator::Activity(crate::app::BLUE, "Working")),
                    "",
                );
                design::navigation_icon(
                    ui,
                    Page::ProjectActivity.icon(),
                    "Activity",
                    false,
                    &[(1, crate::app::BLUE)],
                    None,
                    "",
                );
                design::navigation_icon(
                    ui,
                    Page::Tasks.icon(),
                    "Waiting",
                    false,
                    &[],
                    Some(design::RowIndicator::Status(
                        egui_phosphor::regular::CLOCK,
                        crate::app::BLUE,
                        "Waiting",
                    )),
                    "",
                );
            });
        });
        let angles = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.text() == egui_phosphor::regular::GEAR_SIX =>
                {
                    Some(text.angle)
                }
                egui::Shape::Text(text) => {
                    assert_eq!(text.angle, 0.0);
                    None
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        (
            angles,
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
        )
    };
    frame(0.0, true);
    frame(0.1, true);
    let (first, _) = frame(0.2, true);
    let (second, delay) = frame(0.3, true);
    assert_eq!(first.len(), 2);
    assert_eq!(second.len(), 2);
    assert!(first.iter().zip(second).all(|(a, b)| *a != b));
    assert_eq!(delay, std::time::Duration::MAX);
    assert_eq!(frame(0.4, false).0, [0.0, 0.0]);
    ctx.style_mut(|style| style.animation_time = 0.0);
    assert_eq!(frame(0.5, true).0, [0.0, 0.0]);
}

#[test]
fn sidebar_rail_badges_keep_counts_status_priority_selection_and_glyph_clear() {
    let ctx = egui::Context::default();
    let title = "Navigation";
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            design::navigation_icon(
                ui,
                Page::Tasks.icon(),
                title,
                true,
                &[
                    (120, crate::app::MUTED),
                    (2, crate::app::RED),
                    (3, crate::app::PURPLE),
                ],
                Some(design::RowIndicator::Activity(crate::app::BLUE, "Working")),
                "120 Drafts\n2 Errors\n3 Questions",
            );
        });
    });
    let (target, glyph, selected, badge, status, details) = ctx
        .data(|d| {
            d.get_temp::<(
                egui::Rect,
                egui::Rect,
                bool,
                Option<String>,
                Option<(String, egui::Color32)>,
                String,
            )>(egui::Id::new(("test-rail-icon", title)))
        })
        .unwrap();
    assert!(selected);
    assert_eq!(badge.as_deref(), Some("99+"));
    assert_eq!(status.unwrap().1, crate::app::RED);
    assert!(details.contains("120 Drafts\n2 Errors\n3 Questions"));
    assert!(details.contains("Working"));
    assert!(target.contains_rect(glyph));
    assert!((glyph.center() - target.center()).length() < 0.01);
    assert_eq!(target.size(), design::RAIL_BUTTON_SIZE);
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            design::navigation_icon(ui, Page::Tasks.icon(), title, false, &[], None, "");
        });
    });
    let (plain_target, plain_glyph, ..) = ctx
        .data(|d| {
            d.get_temp::<(
                egui::Rect,
                egui::Rect,
                bool,
                Option<String>,
                Option<(String, egui::Color32)>,
                String,
            )>(egui::Id::new(("test-rail-icon", title)))
        })
        .unwrap();
    assert_eq!(
        target, plain_target,
        "Badges must not resize or move the button"
    );
    assert_eq!(glyph, plain_glyph, "Badges must not move the central glyph");
}

#[test]
fn sidebar_icons_and_creation_actions_have_centered_visible_glyphs() {
    let mut app = fixture();
    let size = egui::vec2(1360.0, 1500.0);
    for collapsed in [false, true] {
        app.settings.sidebar_collapsed = collapsed;
        let output = frame(&mut app, size, vec![]);
        if !collapsed {
            let controls = app
                .backend
                .context()
                .data(|d| {
                    d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-project-controls"))
                })
                .unwrap();
            assert_eq!(controls.0.height(), controls.1.height());
            assert_eq!(controls.1.size(), design::RAIL_BUTTON_SIZE);
        }
        if collapsed {
            for page in [
                Page::Sessions,
                Page::Tasks,
                Page::Overview,
                Page::Releases,
                Page::Synchronization,
                Page::ProjectActivity,
            ] {
                let button = rect(&app, ("test-project-navigation", page));
                let text = output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(text)
                            if text.galley.job.text == page.icon()
                                && button.contains(
                                    text.pos + text.galley.mesh_bounds.center().to_vec2(),
                                ) =>
                        {
                            Some(text)
                        }
                        _ => None,
                    })
                    .unwrap();
                let center = text.pos + text.galley.mesh_bounds.center().to_vec2();
                assert!((center - button.center()).length() < 0.01, "{page:?}");
            }
        }
        for (page, icon, label) in [
            (
                Page::Sessions,
                egui_phosphor::regular::CHAT_CIRCLE,
                crate::tr!("+ Chat"),
            ),
            (
                Page::Tasks,
                egui_phosphor::regular::PLUS,
                crate::tr!("+ Intent"),
            ),
        ] {
            let button = rect(&app, ("test-navigation-action", label));
            let text = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(text)
                        if text.galley.job.text == icon
                            && button.contains(
                                text.pos + text.galley.mesh_bounds.center().to_vec2(),
                            ) =>
                    {
                        Some(text)
                    }
                    _ => None,
                })
                .expect("Creation action must paint its own semantic icon");
            let center = text.pos + text.galley.mesh_bounds.center().to_vec2();
            assert!((center - button.center()).length() < 0.01);
            assert_eq!(button.width(), if collapsed { 44.0 } else { 36.0 });
            let nav = rect(&app, ("test-project-navigation", page));
            assert!(!nav.intersects(button) || !collapsed);
        }
    }
}
