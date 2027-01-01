#[test]
fn clipboard_context_menu_switches_without_reencoding_and_submits_exact_selection() {
    let pixels = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        32,
        24,
        image::Rgba([41, 79, 120, 128]),
    ));
    let mut png = std::io::Cursor::new(Vec::new());
    pixels.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let original = PromptImage::from_bytes("clipboard.png".into(), png.get_ref()).unwrap();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
        .encode_image(&pixels.to_rgb8())
        .unwrap();
    let jpeg = PromptImage::from_bytes("clipboard.jpg".into(), &jpeg).unwrap();
    for send_original in [false, true] {
        let mut app = fixture();
        app.settings.task_as_draft = true;
        app.settings.task_keep_open = false;
        let ctx = app.backend.context().clone();
        let mut dialog = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None);
        let Dialog::Task(task) = &mut dialog else {
            unreachable!()
        };
        let id = task.id;
        task.draft.prompt = "Clipboard test".into();
        task.draft
            .add_clipboard_image(jpeg.clone(), original.clone());
        let draw = |app: &mut App, dialog: &mut Dialog, events| {
            ctx.run(frame_input(egui::vec2(938.0, 700.0), events), |ctx| {
                dialog.show(ctx, app);
            })
        };
        for _ in 0..4 {
            let _ = draw(&mut app, &mut dialog, vec![]);
        }
        let rect = |key| {
            ctx.data_mut(|data| data.get_temp::<egui::Rect>(key))
                .unwrap()
        };
        for selected in [true, false, true, false, send_original] {
            let Dialog::Task(task) = &dialog else {
                unreachable!()
            };
            let name = task.draft.images[0].name.clone();
            let pos = rect(egui::Id::new(("test-attachment-tile", name))).center();
            for pressed in [true, false] {
                let _ = draw(
                    &mut app,
                    &mut dialog,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Secondary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            let output = draw(&mut app, &mut dialog, vec![]);
            let labels = frame_text(&output);
            assert!(labels
                .iter()
                .any(|label| label == crate::tr!("JPEG (komprimiert)")));
            assert!(labels
                .iter()
                .any(|label| label == crate::tr!("Original (PNG etc.)")));
            let choice = rect(egui::Id::new(("test-clipboard-variant", selected))).center();
            let _ = draw(&mut app, &mut dialog, click_events(choice));
            let _ = draw(&mut app, &mut dialog, vec![]);
            let Dialog::Task(task) = &dialog else {
                unreachable!()
            };
            assert_eq!(
                &task.draft.images[0],
                if selected { &original } else { &jpeg }
            );
        }
        let button = rect(egui::Id::new(("test-task-action", id, false))).center();
        let _ = draw(&mut app, &mut dialog, click_events(button));
        let request = app
            .settings
            .pending
            .last()
            .expect("Submit must prepare a request");
        let body = request.body.get("submission").unwrap_or(&request.body);
        assert_eq!(
            body["task"]["images"],
            json!([if send_original { &original } else { &jpeg }])
        );
        assert!(body["task"].get("clipboard_images").is_none());
        let request_id = request.id;
        let mut ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
        ticket.id = TicketId::new();
        ticket.status = TicketState::Draft;
        ticket.draft = true;
        ticket.prompt = Some("Clipboard test".into());
        ticket.images = vec![if send_original {
            original.clone()
        } else {
            jpeg.clone()
        }];
        app.backend.emit_for_test(crate::backend::Event::Request(
            request_id,
            Ok(json!(ticket)),
        ));
        app.receive();
        let saved = app
            .settings
            .task_drafts
            .iter()
            .find(|draft| draft.ticket == Some(ticket.id))
            .expect("A server draft must retain local lossless material");
        assert_eq!(saved.clipboard_images.len(), 1);
        let Dialog::Task(mut reopened) =
            Dialog::task(app.server.clone(), ticket.project_id, Some(&ticket))
        else {
            unreachable!()
        };
        assert!(reopened.restore_local_draft(&mut app));
        reopened.draft.select_clipboard_original(0, true);
        assert_eq!(reopened.draft.images, [original.clone()]);
        reopened.draft.select_clipboard_original(0, false);
        assert_eq!(reopened.draft.images, [jpeg.clone()]);
    }
}
