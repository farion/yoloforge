#[test]
fn order_header_keeps_its_gap_and_prompt_has_only_one_leading_blank_line() {
    fn marker(shape: &egui::Shape) -> Option<egui::Rect> {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().find_map(marker),
            egui::Shape::Rect(r) if r.fill == crate::app::BLUE => Some(r.rect),
            _ => None,
        }
    }
    let (mut app, _, _) = setup();
    let mut ticket = app.tabs[0].intent_history.payload.value.clone().unwrap();
    let ctx = app.backend.context().clone();
    for width in [320.0, 1360.0] {
        for source in [
            "Unique order body",
            "# Unique order body",
            "## Unique order body",
            "Unique order body\n=================",
            "\n\n# Unique order body",
        ] {
            ticket.prompt = Some(source.into());
            let mut line_height = 0.0;
            let output = ctx.run(
                crate::tests::frame_input(egui::vec2(width, 900.0), vec![]),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        conversation::transcript_style(ui);
                        line_height = conversation::line_height(ui);
                        Row::Order(ticket.clone()).show(ui, &mut app, 0, None);
                    });
                },
            );
            let text = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let icon = text
                .iter()
                .find(|t| t.galley.text() == egui_phosphor::regular::USER)
                .unwrap();
            let title = text
                .iter()
                .find(|t| t.galley.text() == crate::tr!("Auftrag"))
                .unwrap();
            assert!(icon.pos.x < title.pos.x);
            assert!((icon.pos.y - title.pos.y).abs() < 2.0);
            let prompt = output.shapes.iter().find_map(|s| marker(&s.shape)).unwrap();
            let heading_bottom = text
                .iter()
                .filter(|t| t.pos.y < prompt.top())
                .map(|t| t.pos.y + t.galley.size().y)
                .fold(0.0, f32::max);
            assert!((prompt.top()-heading_bottom-line_height).abs()<1.0,
             "width {width}: prompt {prompt:?}, heading bottom {heading_bottom}, line {line_height}");
            let body = text
                .iter()
                .find(|t| t.galley.text() == "Unique order body")
                .unwrap();
            assert!((body.pos.y-prompt.top()-line_height).abs()<1.0,
            "width {width}, source {source:?}: body {}, prompt {prompt:?}, line {line_height}: exactly one background-filled blank line",body.pos.y);
        }
    }
}

#[test]
fn order_thumbnail_is_not_requested_again_on_a_status_revision() {
    let (mut app, _, _) = setup();
    let mut ticket = app.tabs[0].intent_history.payload.value.clone().unwrap();
    ticket.images.push(PromptImage {
        name: "screenshot.png".into(),
        mime: "image/png".into(),
        data: "AA==".into(),
    });
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, ticket: &Ticket| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(1000.0, 900.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    Row::Order(ticket.clone()).show(ui, app, 0, None);
                });
            },
        )
    };
    let _ = draw(&mut app, &ticket);
    let (key, _) = app.previews.iter().next().unwrap();
    let key = key.clone();
    let texture = ctx.load_texture(
        "order-test-thumbnail",
        egui::ColorImage::filled([80, 60], egui::Color32::BLUE),
        Default::default(),
    );
    app.previews.insert(key, Some(Ok(texture)));
    ticket.revision.0 += 1;
    ticket.status = TicketState::Done;
    let frame = draw(&mut app, &ticket);
    assert_eq!(app.previews.len(), 1);
    assert!(!crate::tests::frame_text(&frame).contains(&crate::tr!("Bild lädt …").to_owned()));

    ticket.revision.0 += 1;
    ticket.images[0].data = "AQ==".into();
    let frame = draw(&mut app, &ticket);
    assert_eq!(app.previews.len(), 2);
    assert!(crate::tests::frame_text(&frame).contains(&crate::tr!("Bild lädt …").to_owned()));
}
