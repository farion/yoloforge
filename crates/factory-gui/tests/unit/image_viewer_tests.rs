use super::{geometry::*, worker::Pyramid};
use egui::{vec2, Pos2, Rect};
use libviprs::CancelToken;

fn attachment(bytes: &[u8]) -> super::Source {
    super::Source::Attachment(
        factory_core::PromptImage::from_bytes("Zwischenablage.png".into(), bytes).unwrap(),
    )
}

#[test]
fn image_viewer_small_clipboard_and_first_frame_formats_keep_edge_pixels() {
    use image::ImageFormat::{Gif, Png, WebP};
    let original = image::RgbaImage::from_pixel(17, 9, image::Rgba([255, 0, 0, 255]));
    for format in [Png, Gif, WebP] {
        let mut bytes = std::io::Cursor::new(Vec::new());
        original.write_to(&mut bytes, format).unwrap();
        let source = attachment(bytes.get_ref());
        let pyramid = Pyramid::prepare(&source, 512, &CancelToken::new()).unwrap();
        let tile = pyramid
            .read(Tile {
                level: 0,
                x: 0,
                y: 0,
            })
            .unwrap();
        assert_eq!(tile[(16, 8)], egui::Color32::RED, "{format:?}");
    }
}

#[test]
fn image_viewer_rotates_jpeg_before_planning_tiles() {
    use image::ImageEncoder;
    let mut bytes = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new(&mut bytes);
    // TIFF little-endian IFD with a single orientation entry, rotate 90° clockwise.
    encoder
        .set_exif_metadata(
            b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec(),
        )
        .unwrap();
    encoder.encode_image(&image::RgbImage::new(73, 11)).unwrap();
    let pyramid = Pyramid::prepare(&attachment(&bytes), 64, &CancelToken::new()).unwrap();
    assert_eq!((pyramid.info.width, pyramid.info.height), (11, 73));
    assert_eq!(
        pyramid
            .read(Tile {
                level: 1,
                x: 0,
                y: 1
            })
            .unwrap()[(10, 8)],
        egui::Color32::BLACK
    );
}

#[test]
fn image_viewer_dark_original_tiles_preserve_single_pixel_contrast() {
    let mut original = image::RgbImage::new(2048, 512);
    original.put_pixel(1888, 50, image::Rgb([1, 2, 3]));
    let mut png = std::io::Cursor::new(Vec::new());
    original
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let source = super::Source::Attachment(
        factory_core::PromptImage::from_bytes("dark.png".into(), png.get_ref()).unwrap(),
    );
    let pyramid = Pyramid::prepare(&source, 512, &CancelToken::new()).unwrap();
    let tile = pyramid
        .read(Tile {
            level: pyramid.info.levels,
            x: 3,
            y: 0,
        })
        .unwrap();
    assert_eq!(tile[(1888 % 512, 50)], egui::Color32::from_rgb(1, 2, 3));
    assert_eq!(tile[(1889 % 512, 50)], egui::Color32::BLACK);
}

#[test]
fn image_viewer_drops_late_fit_tiles_before_painting_actual_size() {
    let ctx = egui::Context::default();
    let info = ImageInfo::new(10001, 1024, 512);
    let mut viewer = super::ImageViewer {
        info: Some(info),
        worker: Some(super::worker::Worker::idle_fixture()),
        ..Default::default()
    };
    let coarse = Tile {
        level: 0,
        x: 0,
        y: 0,
    };
    let pixels = egui::ColorImage::filled([512, 512], egui::Color32::RED);
    viewer.textures.insert(
        coarse,
        ctx.load_texture("fit", pixels.clone(), egui::TextureOptions::NEAREST),
    );
    viewer.decoded.push((coarse, pixels));
    viewer.view.actual(1.0);
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| viewer.show(ui, vec2(600., 400.)));
    });
    assert!(viewer.textures.is_empty());
}

#[test]
#[ignore = "Requires an isolated SDL offscreen OpenGL context; run with SDL_VIDEODRIVER=offscreen"]
fn image_viewer_framebuffer_matches_original_after_fit_at_fractional_dpi() {
    let original = image::RgbImage::from_fn(9217, 1025, |x, y| {
        if !(4096..5120).contains(&x) {
            return image::Rgb([32, 64, 96]);
        }
        image::Rgb([
            ((x & 1) * 255) as u8,
            ((y & 1) * 255) as u8,
            (x * 37 + y * 11) as u8,
        ])
    });
    let mut png = std::io::Cursor::new(Vec::new());
    original
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let source = super::Source::Attachment(
        factory_core::PromptImage::from_bytes("detail.png".into(), png.get_ref()).unwrap(),
    );
    let sdl = sdl3::init().unwrap();
    let video = sdl.video().unwrap();
    video
        .gl_attr()
        .set_context_profile(sdl3::video::GLProfile::Core);
    video.gl_attr().set_context_version(3, 3);
    let window = video
        .window("Image pixels", 900, 600)
        .hidden()
        .opengl()
        .build()
        .unwrap();
    let _context = window.gl_create_context().unwrap();
    let gl = std::sync::Arc::new(unsafe {
        egui_glow::glow::Context::from_loader_function(|name| {
            video
                .gl_get_proc_address(name)
                .map_or(std::ptr::null(), |f| f as *const _)
        })
    });
    let mut painter = egui_glow::Painter::new(gl, "", None, false).unwrap();
    let ctx = egui::Context::default();
    let mut viewer = super::ImageViewer::default();
    let ppp = 1.5;
    for zoom in [0, 1, 2] {
        if zoom == 1 {
            viewer.view.actual(ppp);
        }
        if zoom == 2 {
            viewer.view.scale *= 2.;
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let mut input = crate::tests::frame_input(vec2(600., 400.), vec![]);
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(ppp);
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert_eq!(viewer.prepare(ui, &source), None);
                    viewer.show(ui, vec2(557., 351.));
                });
            });
            assert_eq!(output.pixels_per_point, ppp);
            painter.paint_and_update_textures(
                [900, 600],
                ppp,
                &ctx.tessellate(output.shapes, ppp),
                &output.textures_delta,
            );
            if !viewer.loading && !viewer.textures.is_empty() {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if zoom == 0 {
            continue;
        }
        let screen = painter.read_screen_rgba([900, 600]);
        let rect = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new("test-original-image-surface")))
            .unwrap();
        let origin = (rect.center() * ppp - vec2(9217., 1025.) * (zoom as f32 / 2.)).round();
        for y in 120..400 {
            for x in 120..720 {
                let sx = (x as i32 - origin.x as i32) as u32 / zoom;
                let sy = (y as i32 - origin.y as i32) as u32 / zoom;
                assert_eq!(
                    screen[(x, y)].to_array()[..3],
                    original.get_pixel(sx, sy).0,
                    "zoom {zoom}, screen {x},{y}, source {sx},{sy}"
                );
            }
        }
    }
    painter.destroy();
}

#[test]
fn image_viewer_failed_preview_keeps_original_download_and_replaces_loading() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut preview = crate::dialogs::ImagePreview::workspace(
        "photo.png".into(),
        factory_core::CommandId::new(),
        "assets/photo.png".into(),
        &app,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let output = ctx.run(
            crate::tests::frame_input(vec2(640.0, 480.0), vec![]),
            |ctx| {
                assert!(!preview.show(ctx, &mut app));
            },
        );
        let text = crate::tests::frame_text(&output);
        if text.iter().any(|s| s == crate::tr!("Nicht verbunden")) {
            assert!(text
                .iter()
                .any(|s| s == crate::tr!("Originaldatei herunterladen …")));
            assert!(!text.iter().any(|s| s == crate::tr!("Bild lädt …")));
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{text:?}");
    }
}

#[test]
fn image_viewer_workspace_image_links_skip_the_reduced_preview() {
    for path in [
        "assets/photo.PNG",
        "file:///tmp/large.jpg#detail",
        r"C:\images\large.webp",
        "scan.gif?view=1",
    ] {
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
    assert!(tiles
        .iter()
        .any(|tile| info.tile_rect(*tile).left() > 8192.0));
    assert!(tiles.len() <= 128);
    view.fit(info.size(), viewport.size(), 2.0);
    assert!(info
        .visible(view, viewport, 2.0)
        .unwrap()
        .iter()
        .all(|tile| tile.level < info.levels));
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
    assert!(
        tiles.len() > 128,
        "Small device textures must not force detail reduction"
    );
    assert!(tiles.iter().all(|tile| tile.level == info.levels));
}

#[test]
fn image_viewer_disk_budget_accounts_for_pyramid_files_and_overflow() {
    assert!(ImageInfo::new(12000, 8000, 512).disk_bytes(1024) < 4 * 1024 * 1024 * 1024);
    assert!(ImageInfo::new(12000, 8000, 1).disk_bytes(1024) > 4 * 1024 * 1024 * 1024);
    assert_eq!(
        ImageInfo::new(u32::MAX, u32::MAX, 512).disk_bytes(1024),
        u64::MAX
    );
}

#[test]
fn image_viewer_preserves_far_original_pixels_losslessly() {
    use base64::Engine;
    let mut source = image::RgbaImage::from_pixel(10001, 7, image::Rgba([1, 2, 3, 255]));
    source.put_pixel(9999, 3, image::Rgba([219, 17, 91, 123]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(source)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let image = factory_core::PromptImage {
        name: "original.png".into(),
        mime: "image/png".into(),
        data: base64::engine::general_purpose::STANDARD.encode(bytes.into_inner()),
    };
    let pyramid =
        Pyramid::prepare(&super::Source::Attachment(image), 64, &CancelToken::new()).unwrap();
    assert_eq!(pyramid.info.width, 10001);
    assert_eq!(pyramid.info.height, 7);
    let tile = Tile {
        level: pyramid.info.levels,
        x: 9999 / 64,
        y: 0,
    };
    let pixels = pyramid.read(tile).unwrap();
    assert_eq!(pixels.size, [64, 64]);
    // egui stores premultiplied colours. Compare with its conversion of the exact source.
    assert_eq!(
        pixels.pixels[3 * 64 + 9999 % 64],
        egui::Color32::from_rgba_unmultiplied(219, 17, 91, 123)
    );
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
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| viewer.show(ui, vec2(760.0, 450.0)));
            },
        );
    };
    draw(&mut viewer, vec![]);
    let fitted = viewer.view.scale;
    let rect = |name| {
        ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(name)))
            .unwrap()
    };
    let click = crate::tests::click_events;
    draw(&mut viewer, click(rect("test-image-actual").center()));
    assert_eq!(viewer.view.scale, 1.0);
    let center = rect("test-original-image-surface").center();
    draw(
        &mut viewer,
        vec![
            egui::Event::PointerMoved(center),
            egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
        ],
    );
    draw(
        &mut viewer,
        vec![egui::Event::PointerMoved(center + vec2(70.0, 40.0))],
    );
    assert_eq!(viewer.view.pan, vec2(70.0, 40.0));
    draw(
        &mut viewer,
        vec![
            egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            },
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(20.0, 30.0),
                modifiers: Default::default(),
            },
        ],
    );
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
