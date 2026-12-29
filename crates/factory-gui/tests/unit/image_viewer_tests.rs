use super::{geometry::*, worker::Pyramid};
use egui::{vec2, Pos2, Rect};
use std::sync::atomic::AtomicBool;

#[test]
fn image_viewer_failed_preview_keeps_original_download_and_replaces_loading() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut preview = crate::dialogs::ImagePreview::workspace(
        "photo.png".into(), factory_core::CommandId::new(), "assets/photo.png".into(), &app,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640.0, 480.0))),
            ..Default::default()
        }, |ctx| { assert!(!preview.show(ctx, &mut app)); });
        let mut text = vec![];
        for shape in output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        if text.iter().any(|s| s == crate::tr!("Nicht verbunden")) {
            assert!(text.iter().any(|s| s == crate::tr!("Originaldatei herunterladen …")));
            assert!(!text.iter().any(|s| s == crate::tr!("Bild lädt …")));
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{text:?}");
    }
}

#[test]
fn image_viewer_workspace_image_links_skip_the_reduced_preview() {
    for path in ["assets/photo.PNG", "file:///tmp/large.jpg#detail", r"C:\images\large.webp", "scan.gif?view=1"] {
        assert!(super::workspace_image_name(path).is_some(), "{path}");
    }
    for path in ["model.glb", "notes.txt", "vector.svg", "png"] {
        assert!(super::workspace_image_name(path).is_none(), "{path}");
    }
}

#[test]
fn image_viewer_fit_and_actual_are_reproducible_at_hidpi() {
    let mut view = View::default();
    view.fit(vec2(12000.0, 8000.0), vec2(600.0, 500.0), 2.0);
    assert_eq!(view.scale, 0.05);
    assert_eq!(view.pan, egui::Vec2::ZERO);
    view.pan = vec2(100.0, -50.0);
    view.actual(2.0);
    assert_eq!(view.scale * 2.0, 1.0);
    assert_eq!(view.pan, egui::Vec2::ZERO);
    view.fit(vec2(12000.0, 8000.0), vec2(600.0, 500.0), 2.0);
    assert_eq!(view.scale, 0.05);
}

#[test]
fn image_viewer_zoom_anchors_original_point_and_pan_stays_in_bounds() {
    let image = vec2(10000.0, 8000.0);
    let viewport = vec2(600.0, 400.0);
    let mut view = View::default();
    view.actual(1.0);
    let anchor = vec2(50.0, 60.0);
    let before = (anchor - view.pan) / view.scale;
    view.zoom(2.0, anchor, image, viewport, 1.0);
    assert_eq!((anchor - view.pan) / view.scale, before);
    view.pan += vec2(1e8, -1e8);
    view.constrain(image, viewport);
    assert_eq!(view.pan, vec2(9700.0, -7800.0));
    view.zoom(0.5, egui::Vec2::ZERO, image, viewport, 1.0);
    assert_eq!(view.scale, 1.0);
}

#[test]
fn image_viewer_original_tiles_exceed_old_decoder_and_texture_edges() {
    let info = ImageInfo::new(20000, 12000, 256);
    let viewport = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
    let mut view = View::default();
    view.actual(2.0);
    let tiles = info.visible(view, viewport, 2.0).unwrap();
    assert!(!tiles.is_empty());
    assert!(tiles.iter().all(|tile| tile.level == info.levels));
    assert!(tiles.iter().any(|tile| info.tile_rect(*tile).left() > 8192.0));
    assert!(tiles.len() <= 128);
    view.fit(info.size(), viewport.size(), 2.0);
    assert!(info.visible(view, viewport, 2.0).unwrap().iter().all(|tile| tile.level < info.levels));
}

#[test]
fn image_viewer_tiny_device_tiles_and_large_viewports_remain_bounded() {
    let info = ImageInfo::new(30000, 20000, 64);
    let viewport = Rect::from_min_size(Pos2::ZERO, vec2(8000.0, 6000.0));
    let mut view = View::default();
    view.actual(1.0);
    assert!(info.visible(view, viewport, 1.0).is_none());
    let viewport = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
    let tiles = info.visible(view, viewport, 1.0).unwrap();
    assert!(tiles.len() > 128, "Small device textures must not force detail reduction");
    assert!(tiles.iter().all(|tile| tile.level == info.levels));
}

#[test]
fn image_viewer_disk_budget_accounts_for_pyramid_files_and_overflow() {
    assert!(ImageInfo::new(12000, 8000, 512).disk_bytes(1024) < 4 * 1024 * 1024 * 1024);
    assert!(ImageInfo::new(12000, 8000, 1).disk_bytes(1024) > 4 * 1024 * 1024 * 1024);
    assert_eq!(ImageInfo::new(u32::MAX, u32::MAX, 512).disk_bytes(1024), u64::MAX);
}

#[test]
fn image_viewer_libvips_preserves_far_original_pixels_losslessly() {
    use base64::Engine;
    let mut source = image::RgbaImage::from_pixel(10001, 7, image::Rgba([1, 2, 3, 255]));
    source.put_pixel(9999, 3, image::Rgba([219, 17, 91, 123]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(source).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    let image = factory_core::PromptImage {
        name: "original.png".into(), mime: "image/png".into(),
        data: base64::engine::general_purpose::STANDARD.encode(bytes.into_inner()),
    };
    let pyramid = Pyramid::prepare(&super::Source::Attachment(image), 64, &AtomicBool::new(false)).unwrap();
    assert_eq!(pyramid.info.width, 10001);
    assert_eq!(pyramid.info.height, 7);
    let tile = Tile { level: pyramid.info.levels, x: 9999 / 64, y: 0 };
    let pixels = pyramid.read(tile).unwrap();
    assert_eq!(pixels.size, [64, 64]);
    // egui stores premultiplied colours. Compare with its conversion of the exact source.
    assert_eq!(pixels.pixels[3 * 64 + 9999 % 64],
        egui::Color32::from_rgba_unmultiplied(219, 17, 91, 123));
}

#[test]
fn image_viewer_controls_wheel_and_drag_change_the_actual_view() {
    let ctx = egui::Context::default();
    let mut viewer = super::ImageViewer {
        info: Some(ImageInfo::new(12000, 8000, 256)),
        worker: Some(super::worker::Worker::idle_fixture()),
        ..Default::default()
    };
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
    let draw = |viewer: &mut super::ImageViewer, events| {
        let _ = ctx.run(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| viewer.show(ui, vec2(760.0, 450.0)));
        });
    };
    draw(&mut viewer, vec![]);
    let fitted = viewer.view.scale;
    let rect = |name| ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(name))).unwrap();
    let click = |position| vec![
        egui::Event::PointerMoved(position),
        egui::Event::PointerButton { pos: position, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() },
        egui::Event::PointerButton { pos: position, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() },
    ];
    draw(&mut viewer, click(rect("test-image-actual").center()));
    assert_eq!(viewer.view.scale, 1.0);
    let center = rect("test-original-image-surface").center();
    draw(&mut viewer, vec![
        egui::Event::PointerMoved(center),
        egui::Event::PointerButton { pos: center, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() },
    ]);
    draw(&mut viewer, vec![egui::Event::PointerMoved(center + vec2(70.0, 40.0))]);
    assert_eq!(viewer.view.pan, vec2(70.0, 40.0));
    draw(&mut viewer, vec![
        egui::Event::PointerButton { pos: center, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() },
        egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(20.0, 30.0), modifiers: Default::default() },
    ]);
    assert!(viewer.view.pan.x > 70.0 && viewer.view.pan.y > 40.0);
    draw(&mut viewer, vec![egui::Event::Zoom(2.0)]);
    assert_eq!(viewer.view.scale, 2.0);
    draw(&mut viewer, click(rect("test-image-actual").center()));
    assert_eq!(viewer.view.pan, egui::Vec2::ZERO);
    assert_eq!(viewer.view.scale, 1.0);
    draw(&mut viewer, click(rect("test-image-fit").center()));
    assert_eq!(viewer.view.scale, fitted);
    assert_eq!(viewer.view.pan, egui::Vec2::ZERO);
}
