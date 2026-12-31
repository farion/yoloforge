#[test]
fn agent_card_pill_sits_below_the_title_and_icon_only_pulses_for_work() {
    use factory_protocol::project_agents::Assignment;

    let ctx = egui::Context::default();
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
    let mut view = View {
        data: Some(ProjectAgents {
            implementer: vec![Assignment {
                id: TicketId::new(),
                title: "Intent".into(),
                key: String::new(),
                working: true,
            }],
            ..Default::default()
        }),
        ..Default::default()
    };
    let render = |view: &View, width, time, expect_elision| {
        let mut card = egui::Rect::NOTHING;
        let frame = ctx.run(
            egui::RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    card = show_card(ui, width, ROLES[1], view, true).rect;
                });
            },
        );
        let text = |name| {
            frame
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == name => Some(text),
                    _ => None,
                })
                .unwrap()
        };
        let icon = text(icons::PENCIL_SIMPLE);
        let title = text("Implementer");
        let keyboard = text(icons::KEYBOARD);
        let pill = frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill == crate::design::pill_fill(BLUE) => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .unwrap();
        let icon_center = icon.pos + icon.galley.mesh_bounds.center().to_vec2();
        let inset = f32::from(design::FLOW_CARD_INSET);
        assert!((pill.left() - (card.left() + inset)).abs() < 1.0);
        assert!(pill.right() <= card.right() - inset + 1.0);
        assert!((icon_center.y - (title.pos.y + title.galley.rect.center().y)).abs() < 1.0);
        assert!(icon.visual_bounding_rect().right() <= title.pos.x);
        assert!(title.pos.x + title.galley.rect.right() <= keyboard.visual_bounding_rect().left());
        assert!(keyboard.visual_bounding_rect().right() <= card.right() - inset + 1.0);
        assert_eq!(title.galley.rows.len(), 1);
        assert_eq!(title.galley.elided, expect_elision, "card width: {width}");
        if expect_elision {
            assert_eq!(title.galley.rows[0].glyphs.last().unwrap().chr, '…');
        }
        assert!(pill.top() >= title.pos.y + title.galley.rect.bottom());
        assert!(text(ROLES[1].3()).pos.y >= pill.bottom());
        assert!(title.galley.job.sections[0].format.font_id.size > design::LIST_CARD_TITLE_SIZE);
        assert!(!frame.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.fill == design::SELECTED_FILL && rect.rect.contains(icon_center))));
        icon.galley.job.sections[0].format.color
    };

    assert_eq!(render(&view, 390.0, 0.0, false), BLUE);
    // On a narrow card the keyboard keeps its slot and the title is elided.
    assert_eq!(render(&view, 148.0, 0.7, true), BLUE.gamma_multiply(0.44));
    ctx.style_mut(|style| style.animation_time = 0.0);
    assert_eq!(render(&view, 258.0, 0.9, false), BLUE);
    ctx.style_mut(|style| style.animation_time = 0.1);
    view.data.as_mut().unwrap().implementer[0].working = false;
    let text_color = ctx.style().visuals.strong_text_color();
    assert_eq!(render(&view, 390.0, 1.4, false), text_color);
    assert_eq!(render(&view, 390.0, 2.1, false), text_color);
}
