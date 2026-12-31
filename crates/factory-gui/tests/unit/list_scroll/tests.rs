use super::*;

#[test]
fn lazy_scroll_anchor_preserves_variable_height_rows_when_newer_pages_return() {
    for size in [egui::vec2(760.0, 460.0), egui::vec2(1440.0, 900.0)] {
        let ctx = egui::Context::default();
        let draw = |high: usize| {
            let mut positions = BTreeMap::new();
            let _ = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let keys = (high - 49..=high)
                        .rev()
                        .map(|n| n.to_string())
                        .collect::<Vec<_>>();
                    let mut scroll = Scroll::prepare(ui, 42, keys.clone());
                    let mut area = egui::ScrollArea::vertical()
                        .id_salt("anchor-test")
                        .animated(false);
                    if let Some(offset) = scroll.offset {
                        area = area.vertical_scroll_offset(offset);
                    }
                    let output = area.show(ui, |ui| {
                        for key in &keys {
                            let start = ui.next_widget_position().y;
                            let number = key.parse::<usize>().unwrap();
                            ui.allocate_space(egui::vec2(
                                ui.available_width(),
                                40.0 + (number % 3) as f32 * 20.0,
                            ));
                            scroll.record(key, start, ui.next_widget_position().y - start);
                            positions.insert(key.clone(), start);
                        }
                    });
                    scroll.finish(ui, &output);
                });
            });
            positions
        };
        let before = draw(75)["75"];
        let after = draw(100)["75"];
        assert!(
            (before - after).abs() < 1.0,
            "{size:?}: anchor moved {before} -> {after}"
        );
        let memory = ctx.data(|d| {
            d.get_temp::<Memory>(egui::Id::new("desktop-list-scroll"))
                .unwrap()
        });
        assert_eq!(memory.keys.len(), 50);
        assert!(memory.heights.len() <= 50);
    }
}
