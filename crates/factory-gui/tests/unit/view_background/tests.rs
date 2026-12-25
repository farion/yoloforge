use super::*;
use egui::emath::GuiRounding;

#[test]
fn cover_crops_the_overflow_symmetrically_without_stretching() {
    let source = Vec2::new(400.0, 300.0);
    assert_eq!(
        cover_uv(Vec2::new(200.0, 300.0), source),
        Rect::from_min_max(Pos2::new(0.25, 0.0), Pos2::new(0.75, 1.0))
    );
    assert_eq!(
        cover_uv(Vec2::new(400.0, 150.0), source),
        Rect::from_min_max(Pos2::new(0.0, 0.25), Pos2::new(1.0, 0.75))
    );
}

#[test]
fn menu_artwork_is_clipped_to_the_content_panel_and_log_has_no_image() {
    let ctx = egui::Context::default();
    egui_extras::install_image_loaders(&ctx);
    let pages = [
        Page::Overview,
        Page::Tasks,
        Page::Sessions,
        Page::ProjectActivity,
        Page::Releases,
        Page::Synchronization,
        Page::Infrastructure,
        Page::Diagnostics,
    ];
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(950.0, 600.0));
    for asset in pages.into_iter().filter_map(artwork) {
        Image::new(asset)
            .load_for_size(&ctx, screen.size())
            .unwrap();
    }
    // The native egui loader decodes PNGs in the background.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while ctx.has_pending_images() {
        assert!(
            std::time::Instant::now() < deadline,
            "artwork decoding timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut images = std::collections::HashSet::new();
    for page in pages {
        let mut viewport = Rect::NOTHING;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::TopBottomPanel::top("header").show(ctx, |ui| ui.set_height(40.0));
                egui::SidePanel::left("menu").show(ctx, |ui| ui.set_width(180.0));
                viewport = ctx.available_rect().round_ui();
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().inner_margin(24))
                    .show(ctx, |ui| paint(ui, page));
            },
        );
        let meshes: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Mesh(mesh) => Some((mesh, shape.clip_rect)),
                _ => None,
            })
            .collect();
        if page == Page::Diagnostics {
            assert!(meshes.is_empty());
        } else {
            let [(mesh, clip)] = meshes.as_slice() else {
                panic!("missing artwork for {page:?}")
            };
            assert_eq!(*clip, viewport);
            assert_eq!(mesh.calc_bounds(), viewport);
            assert_eq!(images.insert(mesh.texture_id), true);
        }
    }
}
