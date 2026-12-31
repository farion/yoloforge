#[test]
fn media_link_menu_routes_only_the_chosen_file_and_action() {
    for (label, action) in [
        (
            crate::tr!("Im Standardprogramm öffnen"),
            FileAction::External,
        ),
        (crate::tr!("Speichern unter …"), FileAction::Save),
    ] {
        let ctx = egui::Context::default();
        let mut cache = CommonMarkCache::default();
        let mut calls = Vec::new();
        let mut draw = |events| {
            ctx.run(
                crate::tests::frame_input(egui::vec2(900., 700.), events),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_markdown_links(
                            ui,
                            &mut cache,
                            "[Bild](first.png) und [Modell](assets/model.GLB#scene)",
                            false,
                            &mut |path, action| calls.push((path.to_owned(), action)),
                        );
                    });
                },
            )
        };
        let pos = |frame: egui::FullOutput, text: &str| {
            frame
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => Some(
                        t.pos
                            + t.galley.rows[0]
                                .rect_without_leading_space()
                                .center()
                                .to_vec2(),
                    ),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {text}"))
        };
        let mut events = crate::tests::click_events(pos(draw(vec![]), "Modell"));
        for event in &mut events {
            if let egui::Event::PointerButton { button, .. } = event {
                *button = egui::PointerButton::Secondary;
            }
        }
        draw(events);
        draw(vec![]);
        let item = pos(draw(vec![]), label);
        draw(crate::tests::click_events(item));
        assert_eq!(calls, [("assets/model.GLB#scene".into(), action)]);
    }
}

#[test]
fn media_link_external_open_only_uses_known_media_suffixes() {
    use crate::backend::workspace_file::{filename, media_extension};
    assert_eq!(filename(r"assets\My Model.GLB#scene"), "My Model.GLB");
    assert_eq!(media_extension("image.JPG?v=2"), Some("jpg"));
    for path in [
        "a.png.exe",
        "x.bat#image.png",
        "x.lnk",
        "unknown",
        "a.glb:run.cmd",
    ] {
        assert_eq!(media_extension(path), None);
    }
}

#[test]
fn glb_file_preview_live_download_reaches_the_renderer() {
    use base64::Engine;
    use factory_protocol::file_preview::{Preview, Request};
    use std::io::{BufRead, Read, Write};
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    app.backend
        .preview_server_for_test(&format!("http://{}", listener.local_addr().unwrap()));
    let worker = std::thread::spawn(move || {
        let model = crate::glb_preview::tests::triangle();
        let bytes = model.len() as u64;
        let mut offsets = vec![];
        for connection in listener.incoming().take(3) {
            let mut socket = connection.unwrap();
            let mut reader = std::io::BufReader::new(&mut socket);
            let mut length = 0;
            for line in reader.by_ref().lines() {
                let line = line.unwrap();
                if line.is_empty() {
                    break;
                }
                if let Some(value) = line.to_lowercase().strip_prefix("content-length: ") {
                    length = value.parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let request: Request = serde_json::from_slice(&body).unwrap();
            assert_eq!(request.target, "assets/example.glb");
            offsets.push(request.offset);
            let reply = match request.offset {
                None => Preview::File {
                    name: "example.glb".into(),
                    bytes,
                },
                Some(offset) => {
                    let chunk = if offset == 0 {
                        &model[..128]
                    } else {
                        assert_eq!(request.version.as_deref(), Some("v1"));
                        &model[offset as usize..]
                    };
                    Preview::Download {
                        data: base64::engine::general_purpose::STANDARD.encode(chunk),
                        bytes,
                        version: "v1".into(),
                    }
                }
            };
            let body = serde_json::to_string(&reply).unwrap();
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            if request.offset == Some(128) {
                break;
            }
        }
        offsets
    });
    super::open_file_preview(
        &ctx,
        &mut app,
        CommandId::new(),
        "assets/example.glb".into(),
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let output = ctx.run(
            crate::tests::frame_input(egui::vec2(900., 700.), vec![]),
            |ctx| super::show_file_preview(ctx, &mut app),
        );
        let text = crate::tests::frame_text(&output);
        // A headless window has no GL context: this message is reachable only after decoding.
        if text.iter().any(|s| {
            s.contains(crate::tr!(
                "Die 3D-Vorschau benötigt einen verfügbaren Grafiktreiber."
            ))
        }) {
            assert!(text
                .iter()
                .any(|s| s == crate::tr!("Originaldatei herunterladen …")));
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{text:?}");
    }
    assert_eq!(worker.join().unwrap(), [Some(0), Some(128)]);
}

#[test]
fn glb_file_preview_markdown_click_opens_a_dialog_and_keeps_download_after_decode_failure() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut cache = CommonMarkCache::default();
    let mut target = None;
    let mut draw = |events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(900., 700.), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_markdown_links(
                        ui,
                        &mut cache,
                        "[3D model](assets/model.GLB#scene)",
                        false,
                        &mut |path, action| {
                            assert_eq!(action, FileAction::Preview);
                            target = Some(path.to_owned());
                        },
                    );
                });
            },
        )
    };
    let output = draw(vec![]);
    let pos = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "3D model" => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            _ => None,
        })
        .unwrap();
    let clicked = draw(crate::tests::click_events(pos));
    assert!(!clicked
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::OpenUrl(_))));
    let target = target.unwrap();
    super::open_file_preview(&ctx, &mut app, CommandId::new(), target.clone());
    let dialog = ctx
        .data(|d| d.get_temp::<super::FilePreviewDialog>(egui::Id::new("opencode-file-preview")))
        .unwrap();
    assert_eq!(dialog.target, target);
    let (send, receive) = tokio::sync::oneshot::channel();
    let handle = crate::glb_preview::Handle::loading(receive);
    assert!(send
        .send(crate::glb_preview::decode(b"broken GLB".to_vec()))
        .is_ok());
    ctx.data_mut(|d| d.insert_temp(crate::glb_preview::id(), handle));
    for _ in 0..3 {
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            super::show_file_preview(ctx, &mut app)
        });
        let text = crate::tests::frame_text(&output);
        if text.is_empty() {
            continue;
        }
        assert!(
            text.iter()
                .any(|s| s.contains(crate::tr!("Das 3D-Modell konnte nicht geladen werden."))),
            "{text:?}"
        );
        assert!(
            text.iter()
                .any(|s| s == crate::tr!("Originaldatei herunterladen …")),
            "{text:?}"
        );
    }
}

#[test]
fn glb_file_preview_replacing_the_dialog_cancels_the_download() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    super::open_file_preview(&ctx, &mut app, CommandId::new(), "private.glb".into());
    let (send, receive) = tokio::sync::oneshot::channel();
    ctx.data_mut(|d| {
        d.insert_temp(
            crate::glb_preview::id(),
            crate::glb_preview::Handle::loading(receive),
        )
    });
    for _ in 0..3 {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            super::show_file_preview(ctx, &mut app)
        });
    }
    assert!(!send.is_closed());
    super::open_file_preview(&ctx, &mut app, CommandId::new(), "readme.txt".into());
    assert!(send.is_closed());
}
