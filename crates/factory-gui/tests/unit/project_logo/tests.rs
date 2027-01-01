use super::*;
use crate::{
    dialogs::Dialog,
    tests::{click_events, fixture},
};

fn source(width: u32, height: u32) -> Vec<u8> {
    let mut image = image::RgbaImage::new(width, height);
    for (x, _, pixel) in image.enumerate_pixels_mut() {
        *pixel = if x < width / 3 {
            image::Rgba([255, 0, 0, 255])
        } else if x < 2 * width / 3 {
            image::Rgba([0, 255, 0, 128])
        } else {
            image::Rgba([0, 0, 255, 255])
        };
    }
    let mut png = Cursor::new(vec![]);
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    png.into_inner()
}

fn logo() -> ProjectLogo {
    prepare_image(&source(240, 80)).unwrap()
}

#[test]
fn missing_logos_paint_initials_in_selected_and_unselected_rows_and_previews() {
    let ctx = egui::Context::default();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            for selected in [false, true] {
                design::picker_row_with_logo(
                    ui,
                    "  No Cause For Alarm",
                    selected,
                    None,
                    None,
                    false,
                );
            }
            for side in [24.0, 28.0, 64.0] {
                show_logo(ui, None, "  No Cause For Alarm", side);
            }
            show_logo(ui, None, "äpfel", 24.0);
            show_logo(ui, None, " \t", 24.0);
        });
    });
    let text = crate::tests::frame_text(&output);
    assert_eq!(text.iter().filter(|value| *value == "N").count(), 5);
    assert!(text.iter().any(|value| value == "Ä"));
    assert!(text.iter().any(|value| value == "?"));
}

#[test]
fn rail_logo_fills_the_adjacent_button_with_matching_corners() {
    for (uploaded, hovered) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut app = fixture();
        app.settings.sidebar_collapsed = true;
        app.fixture_snapshot_mut().projects[0].logo = uploaded.then(logo);
        let ctx = app.backend.context().clone();
        crate::tests::shell_frame(&mut app, egui::vec2(820.0, 560.0), vec![]);
        let (selector, _): (Rect, Rect) = ctx
            .data(|d| d.get_temp(egui::Id::new("test-project-controls")))
            .unwrap();
        let pointer = if hovered {
            selector.center()
        } else {
            egui::pos2(800.0, 540.0)
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            let output = crate::tests::shell_frame(
                &mut app,
                egui::vec2(820.0, 560.0),
                vec![egui::Event::PointerMoved(pointer)],
            );
            let (selector, menu): (Rect, Rect) = ctx
                .data(|d| d.get_temp(egui::Id::new("test-project-controls")))
                .unwrap();
            assert_eq!(selector.size(), egui::vec2(44.0, 44.0));
            assert_eq!(selector.size(), menu.size());
            assert_eq!(selector.x_range(), menu.x_range());
            let logo_shape = output.shapes.iter().find_map(|item| match &item.shape {
                egui::Shape::Rect(shape)
                    if shape.rect == selector
                        && shape.brush.is_some() == uploaded
                        && (uploaded || shape.fill == design::SEPARATOR_COLOR) =>
                {
                    Some((item, shape))
                }
                _ => None,
            });
            if let Some((item, logo_shape)) = logo_shape {
                let button_shape = output
                    .shapes
                    .iter()
                    .find_map(|item| match &item.shape {
                        egui::Shape::Rect(shape) if shape.rect == menu => Some(shape),
                        _ => None,
                    })
                    .unwrap();
                assert_eq!(logo_shape.corner_radius, button_shape.corner_radius);
                assert!(logo_shape.corner_radius.nw > 0);
                assert!(logo_shape.stroke.is_empty(), "Logos must not have a border");
                if let Some(brush) = &logo_shape.brush {
                    assert_eq!(
                        brush.uv,
                        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                        "The whole uploaded image must fill the button"
                    );
                }
                let primitives = ctx.tessellate(vec![item.clone()], output.pixels_per_point);
                let mut painted = Rect::NOTHING;
                for primitive in primitives {
                    if let egui::epaint::Primitive::Mesh(mesh) = primitive.primitive {
                        assert!(primitive.clip_rect.contains_rect(selector));
                        for vertex in mesh.vertices {
                            if vertex.color.a() > 0 {
                                painted.extend_with(vertex.pos);
                            }
                        }
                    }
                }
                let tolerance = 1.0 / output.pixels_per_point;
                assert!(
                    (painted.min - selector.min).abs().max_elem() <= tolerance
                        && (painted.max - selector.max).abs().max_elem() <= tolerance,
                    "The painted logo must reach every button edge: {painted:?} vs {selector:?}"
                );
                if !uploaded {
                    let initial = app.available_projects()[0]
                        .name
                        .trim()
                        .chars()
                        .next()
                        .unwrap()
                        .to_uppercase()
                        .collect::<String>();
                    assert!(crate::tests::frame_text(&output).contains(&initial));
                }
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "The full-size project logo was not painted"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

#[test]
fn raster_upload_is_center_cropped_without_stretching_and_preserves_transparency() {
    let logo = logo();
    let image = image::load_from_memory(&logo.png_bytes().unwrap())
        .unwrap()
        .to_rgba8();
    assert_eq!(image.dimensions(), (128, 128));
    assert_eq!(image.get_pixel(64, 64).0, [0, 255, 0, 128]);
    assert_eq!(image.get_pixel(64, 20).0, [0, 255, 0, 128]);
    assert!(prepare_image(b"<svg/>").is_err());
    assert!(prepare_image(&source(9000, 1)).is_err());
}

#[test]
fn sidebar_project_picker_fully_shows_both_projects_without_scrolling() {
    let mut app = fixture();
    let template = app.available_projects()[0].clone();
    let mut second = template.clone();
    second.id = ProjectId::new();
    second.name = "Second project".into();
    app.fixture_snapshot_mut().projects = vec![template.clone(), second.clone()];
    let ctx = app.backend.context().clone();
    let mut draw = |events| crate::tests::shell_frame(&mut app, egui::vec2(1280.0, 900.0), events);
    for _ in 0..3 {
        draw(vec![]);
    }
    let trigger = ctx
        .data_mut(|data| data.get_temp::<(Rect, Rect)>(egui::Id::new("test-project-controls")))
        .unwrap()
        .0;
    draw(click_events(trigger.center()));
    for _ in 0..3 {
        draw(vec![]);
    }
    for project in [&template, &second] {
        let (row, clip) = ctx
            .data_mut(|data| {
                data.get_temp::<(Rect, Rect)>(egui::Id::new((
                    "test-project-picker-option",
                    project.id,
                )))
            })
            .unwrap();
        assert!(clip.contains_rect(row), "{row:?} outside {clip:?}");
    }
}

#[test]
fn project_picker_uses_viewport_height_and_selects_an_inactive_row_with_logo_and_status() {
    for height in [300.0, 620.0] {
        let app = fixture();
        let ctx = app.backend.context().clone();
        let template = app.available_projects()[0].clone();
        let mut projects: Vec<_> = (0..20)
            .map(|index| Project {
                id: ProjectId::new(),
                name: format!("Project {index}"),
                logo: None,
                ..template.clone()
            })
            .collect();
        projects[7].name = "YoloForge".into();
        projects[7].key = "YOLO".into();
        projects[7].logo = Some(logo());
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, height));
        let mut selected = Some(projects[0].id);
        let picker = std::cell::Cell::new((egui::Id::NULL, Rect::NOTHING));
        let mut time = 0.0;
        let mut draw = |events| {
            ctx.run(
                egui::RawInput {
                    time: Some({
                        time += 1.0 / 60.0;
                        time
                    }),
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let response = project_picker(
                            ui,
                            218.0,
                            &projects,
                            &mut selected,
                            |id| {
                                if id == projects[7].id {
                                    Some(crate::overview::FactoryAttention::WaitingAcceptance)
                                } else if id == projects[0].id {
                                    Some(crate::overview::FactoryAttention::Blocked)
                                } else {
                                    None
                                }
                            },
                            false,
                        );
                        picker.set((egui::Popup::default_response_id(&response), response.rect));
                    });
                },
            )
        };
        draw(vec![]);
        let (picker_id, trigger) = picker.get();
        draw(click_events(trigger.center()));
        draw(vec![]);
        let option = |index: usize| {
            ctx.data(|d| {
                d.get_temp::<(Rect, Rect)>(egui::Id::new((
                    "test-project-picker-option",
                    projects[index].id,
                )))
            })
            .unwrap()
        };
        let (row, clip) = option(7);
        assert!(screen.contains_rect(clip));
        assert_eq!(clip.contains_rect(row), height > 300.0);
        assert!(clip.height() > 200.0, "{clip:?}");
        assert_eq!(row.x_range(), option(0).0.x_range());
        if !clip.contains_rect(row) {
            // The clip can be wider than the popup. Hit an actual row.
            draw(vec![egui::Event::PointerMoved(option(0).0.center())]);
            draw(vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -180.0),
                modifiers: egui::Modifiers::NONE,
            }]);
            for _ in 0..30 {
                draw(vec![]);
            }
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let target = loop {
            let output = draw(vec![]);
            let (row, clip) = option(7);
            if clip.contains_rect(row)
                && output.shapes.iter().any(|shape| {
                    matches!(&shape.shape,
                egui::Shape::Rect(image) if image.brush.is_some() && row.contains_rect(image.rect)
                    && image.rect.size() == egui::Vec2::splat(24.0))
                })
            {
                assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Text(text) if row.contains(text.pos)
                        && text.galley.text() == "YoloForge" && !text.galley.elided)));
                assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Text(text) if row.contains(text.pos)
                        && text.galley.text() == design::ACCEPTANCE_ICON
                        // Popup fade applies to the shape; the layout stores the status color.
                        && text.galley.job.sections.iter().any(|section| section.format.color == crate::app::PURPLE))));
                break row.center();
            }
            assert!(
                std::time::Instant::now() < deadline,
                "Visible project logo was not painted: {row:?} vs {clip:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        draw(click_events(target));
        assert!(!egui::Popup::is_id_open(&ctx, picker_id));
        let output = draw(vec![]);
        assert_eq!(selected, Some(projects[7].id));
        let (_, selected_trigger) = picker.get();
        assert_eq!(selected_trigger.x_range(), trigger.x_range());
        let title = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if selected_trigger.contains(text.pos)
                        && text.galley.text() == "YoloForge"
                        && !text.galley.elided =>
                {
                    Some(text.pos)
                }
                _ => None,
            })
            .unwrap();
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(image) if image.brush.is_some() && selected_trigger.contains_rect(image.rect)
                && image.rect.right() <= title.x && image.rect.size() == egui::Vec2::splat(24.0))));
    }
}

#[test]
fn new_intent_dialog_centers_its_project_logo_without_moving_the_header() {
    let mut app = fixture();
    let snapshot = app.fixture_snapshot_mut();
    let mut other_project = snapshot.projects[0].clone();
    other_project.id = factory_core::ProjectId::new();
    other_project.logo = Some(logo());
    let project = other_project.id;
    snapshot.projects.push(other_project);
    let mut dialog = Dialog::task(app.server.clone(), project, None);
    let Dialog::Task(task) = &dialog else {
        unreachable!()
    };
    let modal_id = egui::Id::new(("factory-task", task.id));
    let ctx = app.backend.context().clone();
    let header_geometry = |title: egui::Pos2| {
        let top = ctx.memory(|m| m.area_rect(modal_id)).unwrap().top();
        let rect = |name| {
            ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(name)))
                .unwrap()
        };
        let close = rect("test-dialog-close-rect");
        (
            [
                title.y - top,
                close.center().y - top,
                rect("test-task-prompt").top() - top,
            ],
            close,
        )
    };

    let logo_rect = |output: &egui::FullOutput| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(shape)
                if shape.brush.is_some() && shape.rect.size() == egui::Vec2::splat(28.0) =>
            {
                Some(shape.rect)
            }
            _ => None,
        })
    };
    let title = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == crate::tr!("Neue Aufgabe") => {
                    Some((
                        text.pos,
                        text.galley.mesh_bounds.translate(text.pos.to_vec2()),
                    ))
                }
                _ => None,
            })
            .expect("New Intent dialog title")
    };

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let (image, (heading, ink)) = loop {
        let output = render(&mut dialog, &mut app, vec![]);
        if let Some(image) = logo_rect(&output) {
            break (image, title(&output));
        }
        assert!(
            std::time::Instant::now() < deadline,
            "The dialog did not paint its project logo"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert!(
        (heading.x - image.right() - 8.0).abs() <= 1.0,
        "{image:?} vs {heading:?}"
    );
    assert!(
        (ink.center().y - image.center().y).abs() <= 1.5,
        "{image:?} vs {ink:?}"
    );
    let (with_logo, close) = header_geometry(heading);
    assert!(
        (image.center().y - close.center().y).abs() <= 1.0,
        "{image:?} vs {close:?}"
    );

    app.fixture_snapshot_mut().projects.last_mut().unwrap().logo = None;
    let output = render(&mut dialog, &mut app, vec![]);
    assert!(logo_rect(&output).is_none());
    let (plain_title, _) = title(&output);
    assert!((plain_title.x - heading.x).abs() <= 1.0);
    let text = crate::tests::frame_text(&output);
    let initial = app
        .available_projects()
        .last()
        .unwrap()
        .name
        .trim()
        .chars()
        .next()
        .unwrap()
        .to_uppercase()
        .collect::<String>();
    assert!(text.contains(&initial));
    let (without_logo, _) = header_geometry(plain_title);
    for ((with, without), element) in with_logo
        .into_iter()
        .zip(without_logo)
        .zip(["title", "X", "prompt"])
    {
        assert!(
            (with - without).abs() <= 1.0,
            "The logo moved the {element}: {with} vs {without}"
        );
    }
}

#[test]
fn session_tab_breadcrumb_uses_uploaded_or_letter_logo_instead_of_the_key() {
    let mut app = fixture();
    let snapshot = app.fixture_snapshot_mut();
    let ticket = snapshot.tickets[0].id;
    snapshot.projects[0].key = "TABKEY".into();
    app.view_intent(ticket);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut crate::app::App| {
        crate::tests::shell_frame(app, egui::vec2(820.0, 560.0), vec![])
    };
    let has_key = |output: &egui::FullOutput| {
        let text = crate::tests::frame_text(&output);
        text.iter().any(|value| value == "TABKEY")
    };
    let output = draw(&mut app);
    assert!(!has_key(&output));
    let text = crate::tests::frame_text(&output);
    let initial = app.available_projects()[0]
        .name
        .trim()
        .chars()
        .next()
        .unwrap()
        .to_uppercase()
        .collect::<String>();
    assert!(text.contains(&initial));
    app.fixture_snapshot_mut().projects[0].logo = Some(logo());
    // The real egui image loader decodes PNGs on a background thread.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let (output, image, title) = loop {
        let output = draw(&mut app);
        let title: Rect = ctx
            .data(|d| d.get_temp(egui::Id::new("test-intent-title")))
            .unwrap();
        let image = output.shapes.iter().find_map(|item| match &item.shape {
            egui::Shape::Rect(shape)
                if item.clip_rect.contains(title.center())
                    && shape.brush.is_some()
                    && shape.rect.size() == egui::vec2(24.0, 24.0) =>
            {
                Some(shape.rect)
            }
            _ => None,
        });
        if let Some(image) = image {
            break (output, image, title);
        }
        assert!(
            std::time::Instant::now() < deadline,
            "The project logo was not painted"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert!(!has_key(&output));
    assert!(image.right() < title.left());
    assert!(
        (image.center().y - title.center().y).abs() <= 1.0,
        "{image:?} vs {title:?}"
    );
}

fn render(
    dialog: &mut Dialog,
    app: &mut crate::app::App,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let ctx = app.backend.context().clone();
    ctx.run(
        crate::tests::frame_input(egui::vec2(1360.0, 900.0), events),
        |ctx| {
            dialog.show(ctx, app);
        },
    )
}

#[test]
fn uploads_in_create_and_general_are_retained_drafts_and_removal_is_explicit() {
    for editing in [false, true] {
        let mut app = fixture();
        app.settings.form_drafts.clear();
        let project = app.snapshot.as_ref().unwrap().projects[0].clone();
        app.project_editor(editing.then_some(&project));
        let mut dialog = app.dialog.take().unwrap();
        let logo = logo();
        let Dialog::Form(form) = &mut dialog else {
            unreachable!()
        };
        if editing {
            form.stage_in_project_settings();
        } else {
            form.body["_create_kind"] = serde_json::json!("new");
        }
        form.logo_picker.complete(Ok(Some(logo.clone())));
        for _ in 0..3 {
            let _ = render(&mut dialog, &mut app, vec![]);
        }
        let Dialog::Form(form) = &mut dialog else {
            unreachable!()
        };
        assert_eq!(draft_image(&form.body, editing), Some(logo.clone()));
        assert!(form.request.is_none());
        if editing {
            assert!(form.settings_dirty());
        }
        form.logo_picker.complete(Ok(None));
        let _ = render(&mut dialog, &mut app, vec![]);
        dialog.persist_drafts(&mut app);
        assert_eq!(
            draft_image(&app.settings.form_drafts.last().unwrap().body, editing),
            Some(logo.clone())
        );
        app.project_editor(editing.then_some(&project));
        let mut reopened = app.dialog.take().unwrap();
        let Dialog::Form(form) = &reopened else {
            unreachable!()
        };
        assert_eq!(draft_image(&form.body, editing), Some(logo));
        for _ in 0..3 {
            let _ = render(&mut reopened, &mut app, vec![]);
        }
        let ctx = app.backend.context().clone();
        let remove: Option<Rect> = ctx
            .data_mut(|data| data.get_temp(egui::Id::new("test-project-logo-remove")))
            .unwrap();
        let _ = render(
            &mut reopened,
            &mut app,
            click_events(remove.unwrap().center()),
        );
        let Dialog::Form(form) = &reopened else {
            unreachable!()
        };
        assert!(draft_image(&form.body, editing).is_none());
        if editing {
            assert_eq!(form.body["logo"], json!({"image": null}));
        }
        assert!(app.settings.pending.is_empty());
        assert!(app.snapshot.as_ref().unwrap().projects[0].logo.is_none());
    }
}

#[test]
fn invalid_upload_keeps_the_previous_image_and_reports_a_toast_not_a_form_error() {
    let mut app = fixture();
    let project = app.snapshot.as_ref().unwrap().projects[0].clone();
    app.project_editor(Some(&project));
    let mut dialog = app.dialog.take().unwrap();
    let Dialog::Form(form) = &mut dialog else {
        unreachable!()
    };
    set_draft(&mut form.body, true, Some(logo()));
    let before = form.body.clone();
    form.logo_picker.complete(Err("test-image-error".into()));
    let output = render(&mut dialog, &mut app, vec![]);
    let Dialog::Form(form) = &dialog else {
        unreachable!()
    };
    assert_eq!(form.body, before);
    assert!(form.error.is_none());
    assert!(app
        .notices
        .iter()
        .any(|toast| toast.0 == "test-image-error"));
    let text = crate::tests::frame_text(&output);
    assert!(!text.iter().any(|text| text.contains("test-image-error")));
}
