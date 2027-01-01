#[test]
fn orchestrator_log_uses_collapsible_factory_rows_and_centers_only_initial_loading() {
    use factory_protocol::{TaskHistoryEntry, TaskHistoryLevel};

    for width in [360.0, 840.0] {
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        ctx.style_mut(|style| style.animation_time = 0.0);
        let spinner = egui::Id::new("test-transcript-spinner");
        let mut log = Log {
            ticket: TicketId::new(),
            role: "orchestrator",
            page: None,
            pending: None,
            error: Some("Previous request timed out".into()),
            refresh: Instant::now(),
        };
        log.begin_request(1);
        assert_eq!(log.pending, Some(1));
        assert!(
            log.error.is_none(),
            "a retry must show loading instead of the previous failure"
        );
        let render = |log: &Log, events| {
            let mut bounds = egui::Rect::NOTHING;
            ctx.data_mut(|d| d.remove::<(egui::Rect, egui::Rect)>(spinner));
            let output = ctx.run(
                crate::tests::frame_input(egui::vec2(width, 420.0), events),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add_space(65.0); // header and phase tabs
                        bounds = ui.available_rect_before_wrap();
                        show_log(ui, log, true);
                    });
                },
            );
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(rect) if rect.fill == egui::Color32::BLACK && rect.rect == bounds)));
            (output, bounds)
        };
        let (_, bounds) = render(&log, vec![]);
        let (visible, indicator) = ctx
            .data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(spinner))
            .unwrap();
        assert_eq!(visible, bounds);
        assert_eq!(indicator.center(), bounds.center());

        let message = "Titel erzeugt: Build reparieren";
        let details = "Titel: Build reparieren\nRunner: Büro-Runner";
        log.page = Some(TaskHistoryPage {
            entries: vec![TaskHistoryEntry {
                sequence: 1,
                created_unix_ms: 0,
                message: message.into(),
                level: TaskHistoryLevel::Info,
                command_id: None,
                factory_order: None,
                review_rework: false,
                log: Some(details.into()),
                command_state: None,
            }],
            next_before: Some(1),
        });
        // Retrying a failed refresh must keep the visible entries and clear
        // the obsolete error, without replacing the log with a spinner.
        log.error = Some("Refresh timed out".into());
        log.begin_request(2);
        assert!(log.error.is_none());
        assert_eq!(log.page.as_ref().unwrap().entries.len(), 1);
        let (output, bounds) = render(&log, vec![]);
        assert!(ctx
            .data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(spinner))
            .is_none());
        let title = message.to_owned();
        let collapsed_title = format!("+ {title}");
        let text = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == collapsed_title => Some(text),
                _ => None,
            })
            .expect("collapsed row shows the action without a date");
        assert!(text.pos.x >= bounds.left() + f32::from(conversation::SURFACE_INSET.left));
        assert!(text
            .galley
            .job
            .sections
            .iter()
            .all(|section| section.format.font_id
                == egui::FontId::monospace(conversation::CLI_FONT_SIZE)));
        let block = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-factory-step-block")))
            .unwrap();
        assert!(block.width() >= bounds.width() - 24.0);
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(background) if background.fill == egui::Color32::from_rgb(33, 36, 42)
                && background.rect == block)));
        let shows_details = |output: &egui::FullOutput| {
            output.shapes.iter().any(|shape|
            matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == details))
        };
        assert!(!shows_details(&output));
        let pos = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-factory-step-header")))
            .unwrap()
            .center();
        for expected in [true, false] {
            for pressed in [true, false] {
                render(
                    &log,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            let output = render(&log, vec![]).0;
            assert_eq!(shows_details(&output), expected);
            let heading = format!("{} {title}", if expected { "-" } else { "+" });
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.text() == heading)));
        }
        // A log line without extra detail doesn't offer a disclosure control.
        let header_id = egui::Id::new("test-factory-step-header");
        for repeated_log in [None, Some(message.into())] {
            log.page.as_mut().unwrap().entries[0].log = repeated_log;
            ctx.data_mut(|d| d.remove::<egui::Rect>(header_id));
            let (output, _) = render(&log, vec![]);
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.text() == title)));
            assert!(ctx.data(|d| d.get_temp::<egui::Rect>(header_id)).is_none());
        }
    }
}
