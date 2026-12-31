use super::*;

#[test]
fn selects_glb_links_without_treating_other_formats_as_models() {
    for path in [
        "model.glb",
        "assets/My Model.GLB",
        "file:///tmp/model.glb#scene",
        "model.glb?x=1",
    ] {
        assert!(is_glb(path), "{path}");
    }
    for path in ["model.gltf", "model.glb.png", "model.zip", "notes.md"] {
        assert!(!is_glb(path), "{path}");
    }
}

#[test]
fn invalid_or_empty_glb_is_an_error_not_an_empty_view() {
    for bytes in [vec![], b"not a model".to_vec(), b"glTFbroken".to_vec()] {
        assert!(decode(bytes).is_err());
    }
    let (send, receive) = tokio::sync::oneshot::channel();
    let handle = Handle::loading(receive);
    drop(send);
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| handle.show(ui, egui::vec2(400., 300.)));
    });
    assert!(handle
        .0
        .lock()
        .unwrap()
        .error
        .as_ref()
        .unwrap()
        .contains(crate::tr!("Das 3D-Modell konnte nicht geladen werden.")));
}

pub(crate) fn triangle() -> Vec<u8> {
    let json = r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],
        "nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0},"material":0}]}],
        "materials":[{"pbrMetallicRoughness":{"baseColorFactor":[1,0.2,0.1,1],"metallicFactor":0}}],
        "buffers":[{"byteLength":36}],"bufferViews":[{"buffer":0,"byteLength":36}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3",
        "min":[-1,-1,0],"max":[1,1,0]}]}"#;
    let mut json = json.as_bytes().to_vec();
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    let positions = [-1f32, -1., 0., 1., -1., 0., 0., 1., 0.];
    let bin: Vec<u8> = positions.into_iter().flat_map(f32::to_le_bytes).collect();
    let mut bytes = b"glTF".to_vec();
    bytes.extend(2u32.to_le_bytes());
    bytes.extend((12u32 + 8 + json.len() as u32 + 8 + bin.len() as u32).to_le_bytes());
    bytes.extend((json.len() as u32).to_le_bytes());
    bytes.extend(b"JSON");
    bytes.extend(json);
    bytes.extend((bin.len() as u32).to_le_bytes());
    bytes.extend(b"BIN\0");
    bytes.extend(bin);
    bytes
}

#[test]
fn decodes_a_self_contained_model_and_generates_missing_normals() {
    let model = decode(triangle()).unwrap();
    assert_eq!(model.geometries.len(), 1);
    let CpuGeometry::Triangles(mesh) = &model.geometries[0].geometry else {
        panic!("triangle");
    };
    assert_eq!(mesh.normals.as_ref().unwrap().len(), 3);
}

#[test]
#[ignore = "Requires an isolated SDL offscreen OpenGL context; run with SDL_VIDEODRIVER=offscreen"]
fn glb_offscreen_mouse_render_orbit_pan_zoom_and_reset() {
    let sdl = sdl3::init().unwrap();
    let video = sdl.video().unwrap();
    video
        .gl_attr()
        .set_context_profile(sdl3::video::GLProfile::Core);
    video.gl_attr().set_context_version(3, 3);
    video.gl_attr().set_depth_size(24);
    let window = video
        .window("GLB integration test", 600, 500)
        .hidden()
        .opengl()
        .build()
        .unwrap();
    let _gl_context = window.gl_create_context().unwrap();
    let gl = Arc::new(unsafe {
        three_d::context::Context::from_loader_function(|name| {
            video
                .gl_get_proc_address(name)
                .map_or(std::ptr::null(), |f| f as *const _)
        })
    });
    let mut renderer = Renderer::new(gl.clone(), &decode(triangle()).unwrap()).unwrap();
    let glow = Arc::new(unsafe {
        egui_glow::glow::Context::from_loader_function(|name| {
            video
                .gl_get_proc_address(name)
                .map_or(std::ptr::null(), |f| f as *const _)
        })
    });
    let mut painter = egui_glow::Painter::new(glow, "", None, false).unwrap();
    let info = egui::PaintCallbackInfo {
        viewport: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600., 500.)),
        clip_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600., 500.)),
        pixels_per_point: 1.0,
        screen_size_px: [600, 500],
    };
    renderer.paint(
        &info,
        &painter,
        Input {
            reset: true,
            ..Default::default()
        },
    );
    let home = renderer.camera.position();
    let target = renderer.camera.target();
    let image = RenderTarget::screen(&renderer.context, 600, 500).read_color::<[u8; 4]>();
    assert!(
        image
            .iter()
            .any(|pixel| pixel[0] > 80 && pixel[0] > pixel[1] * 2),
        "The model must produce visible colored pixels, not just a successful load"
    );
    renderer.paint(
        &info,
        &painter,
        Input {
            orbit: egui::vec2(35., 15.),
            ..Default::default()
        },
    );
    assert_ne!(home, renderer.camera.position());
    renderer.paint(
        &info,
        &painter,
        Input {
            pan: egui::vec2(20., 12.),
            ..Default::default()
        },
    );
    assert_ne!(target, renderer.camera.target());
    let distance = renderer
        .camera
        .position()
        .distance(renderer.camera.target());
    renderer.paint(
        &info,
        &painter,
        Input {
            zoom: 100.,
            ..Default::default()
        },
    );
    assert!(
        renderer
            .camera
            .position()
            .distance(renderer.camera.target())
            < distance
    );
    renderer.paint(
        &info,
        &painter,
        Input {
            reset: true,
            ..Default::default()
        },
    );
    assert!((renderer.camera.position() - home).magnitude() < 0.0001);
    assert_eq!(renderer.camera.target(), target);

    // Exercise the real egui mouse event -> native GL callback path, not only camera math.
    let ctx = egui::Context::default();
    ctx.data_mut(|d| d.insert_temp(context_id(), gl));
    drop(renderer);
    let (send, receive) = tokio::sync::oneshot::channel();
    let handle = Handle::loading(receive);
    let frame = |painter: &mut egui_glow::Painter, events| {
        let output = ctx.run(
            crate::tests::frame_input(egui::vec2(600., 500.), events),
            |ctx| {
                egui::CentralPanel::default()
                    .show(ctx, |ui| handle.show(ui, egui::vec2(500., 300.)));
            },
        );
        painter.paint_and_update_textures(
            [600, 500],
            output.pixels_per_point,
            &ctx.tessellate(output.shapes, output.pixels_per_point),
            &output.textures_delta,
        );
    };
    frame(&mut painter, vec![]);
    assert!(handle.0.lock().unwrap().pending.is_some());
    assert!(send.send(decode(triangle())).is_ok());
    frame(&mut painter, vec![]);
    let surface = ctx
        .data(|d| d.get_temp::<egui::Rect>(id().with("surface")))
        .unwrap();
    let reset = ctx
        .data(|d| d.get_temp::<egui::Rect>(id().with("reset")))
        .unwrap();
    let pixels = {
        let state = handle.0.lock().unwrap();
        RenderTarget::screen(&state.renderer.as_ref().unwrap().context, 600, 500)
            .read_color::<[u8; 4]>()
    };
    assert!(
        pixels
            .iter()
            .any(|pixel| pixel[0] > 80 && pixel[0] / 2 > pixel[1]),
        "The first frame after download must show the model"
    );
    assert!(
        (reset.top() as usize..reset.bottom() as usize)
            .any(|y| (reset.left() as usize..reset.right() as usize)
                .any(|x| pixels[y * 600 + x][0] > 100)),
        "The model callback must not clear the reset control above its viewport"
    );
    let position = || {
        handle
            .0
            .lock()
            .unwrap()
            .renderer
            .as_ref()
            .unwrap()
            .camera
            .position()
    };
    let center = || {
        handle
            .0
            .lock()
            .unwrap()
            .renderer
            .as_ref()
            .unwrap()
            .camera
            .target()
    };
    for button in [egui::PointerButton::Primary, egui::PointerButton::Secondary] {
        let pos = surface.center();
        let end = pos + egui::vec2(45., 20.);
        let before = position();
        let before_center = center();
        frame(
            &mut painter,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert_eq!(
            before,
            position(),
            "A press must not include motion before the press"
        );
        frame(&mut painter, vec![egui::Event::PointerMoved(end)]);
        frame(
            &mut painter,
            vec![egui::Event::PointerButton {
                pos: end,
                button,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_ne!(before, position(), "mouse drag must move the camera");
        if button == egui::PointerButton::Secondary {
            assert_ne!(before_center, center());
        }
    }
    let before = position().distance(center());
    frame(
        &mut painter,
        vec![
            egui::Event::PointerMoved(surface.center()),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., 100.),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    assert!(
        position().distance(center()) < before,
        "mouse wheel must zoom"
    );
    let reset = ctx
        .data(|d| d.get_temp::<egui::Rect>(id().with("reset")))
        .unwrap();
    // Let wheel smoothing settle before resetting.
    for _ in 0..30 {
        frame(
            &mut painter,
            vec![egui::Event::PointerMoved(reset.center())],
        );
    }
    frame(&mut painter, crate::tests::click_events(reset.center()));
    assert_eq!(center(), target);
    let expected = Renderer::camera(
        target,
        handle.0.lock().unwrap().renderer.as_ref().unwrap().radius,
        Viewport::new_at_origo(500, 300),
    )
    .position();
    assert!((position() - expected).magnitude() < 0.001);
    drop(handle);
    painter.destroy();
}
