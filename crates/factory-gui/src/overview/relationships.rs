use super::*;

// Color belongs to the relation, not the Intent status. Direction is also
// expressed by arrowheads, line style and the textual legend.
const PREREQUISITE: Color32 = Color32::from_rgb(99, 210, 221);
const DEPENDENT: Color32 = Color32::from_rgb(227, 183, 111);

pub(super) fn direct(s: &Snapshot, selected: TicketId) -> Vec<(TicketId, bool)> {
    let Some(ticket) = s.tickets.iter().find(|ticket| ticket.id == selected) else {
        return Vec::new();
    };
    let mut result: Vec<_> = ticket.depends_on.iter().map(|id| (*id, true)).collect();
    result.extend(
        s.tickets
            .iter()
            .filter(|ticket| ticket.depends_on.contains(&selected))
            .map(|ticket| (ticket.id, false)),
    );
    result
}

pub(super) fn legend(ui: &mut egui::Ui, s: &Snapshot, state: &FlowState) {
    egui::ScrollArea::vertical()
        .id_salt("overview-relation-legend")
        .max_height(72.0)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Reserve a separate strip: edge notices never cover card contents and
            // never request navigation, scrolling or additional data.
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    PREREQUISITE,
                    crate::tr!("Gestrichelt: Voraussetzung → Auswahl"),
                );
                ui.colored_label(DEPENDENT, crate::tr!("Durchgezogen: Auswahl → abhängig"));
                ui.label(crate::tr!("Umsortieren: Alt+↑ / Alt+↓ oder Kontextmenü"));
            });
            if let Some(selected) = state.relations {
                let notices: Vec<_> = direct(s, selected)
                    .into_iter()
                    .filter(|(id, _)| state.relation_offscreen.contains(id))
                    .map(|(id, prerequisite)| {
                        let title = s
                            .tickets
                            .iter()
                            .find(|ticket| ticket.id == id)
                            .map_or_else(|| id.to_string(), task_intent_text);
                        if prerequisite {
                            crate::tr!("Voraussetzung außerhalb der Ansicht: {}", title)
                        } else {
                            crate::tr!("Abhängig außerhalb der Ansicht: {}", title)
                        }
                    })
                    .collect();
                if !notices.is_empty() {
                    ui.label(notices.join(" · "));
                }
            }
        });
}

pub(super) fn paint(
    ui: &mut egui::Ui,
    s: &Snapshot,
    selected: Option<TicketId>,
    rects: &BTreeMap<TicketId, Rect>,
    corridor: f32,
) {
    let Some(selected) = selected else { return };
    let Some(&source) = rects.get(&selected) else {
        return;
    };
    let clip = ui.clip_rect();
    let painter = ui.painter();
    painter.rect_stroke(
        source.expand(3.0),
        8,
        Stroke::new(2.5_f32, Color32::WHITE),
        egui::StrokeKind::Outside,
    );
    let mut notice_y = clip.top() + 4.0;
    for (id, prerequisite) in direct(s, selected) {
        let color = if prerequisite {
            PREREQUISITE
        } else {
            DEPENDENT
        };
        let target = rects.get(&id).copied();
        if let Some(rect) = target.filter(|rect| rect.intersects(clip)) {
            for (inset, alpha) in [(5.0, 0.14), (3.0, 0.3)] {
                painter.rect_stroke(
                    rect.expand(inset),
                    8,
                    Stroke::new(2.0_f32, color.gamma_multiply(alpha)),
                    egui::StrokeKind::Outside,
                );
            }
        }
        let (endpoint, offscreen) = match target {
            Some(rect) if rect.intersects(clip) => (rect.right_center(), false),
            Some(rect) => (
                egui::pos2(
                    rect.right().clamp(clip.left() + 4.0, clip.right() - 4.0),
                    rect.center().y.clamp(clip.top() + 4.0, clip.bottom() - 4.0),
                ),
                true,
            ),
            None => (egui::pos2(source.right(), clip.top() + 4.0), true),
        };
        let start = source.right_center();
        let lane_x = start.x + design::FLOW_COLUMN_GAP * 0.3;
        let end_x = endpoint.x + design::FLOW_COLUMN_GAP * 0.3;
        let route_y = corridor;
        let mut points = vec![
            start,
            egui::pos2(lane_x, start.y),
            egui::pos2(lane_x, route_y),
            egui::pos2(end_x, route_y),
            egui::pos2(end_x, endpoint.y),
            endpoint,
        ];
        if prerequisite {
            points.reverse();
        }
        for pair in points.windows(2) {
            if prerequisite {
                let length = pair[0].distance(pair[1]);
                let direction = (pair[1] - pair[0]).normalized();
                for step in (0..length as usize).step_by(10) {
                    let from = pair[0] + direction * step as f32;
                    let to = pair[0] + direction * (step as f32 + 5.0).min(length);
                    painter.line_segment([from, to], Stroke::new(1.5_f32, color));
                }
            } else {
                painter.line_segment([pair[0], pair[1]], Stroke::new(1.5_f32, color));
            }
        }
        let tip = *points.last().unwrap();
        let direction = (tip - points[points.len() - 2]).normalized();
        let normal = egui::vec2(-direction.y, direction.x);
        painter.add(egui::Shape::convex_polygon(
            vec![
                tip,
                tip - direction * 8.0 + normal * 4.0,
                tip - direction * 8.0 - normal * 4.0,
            ],
            color,
            Stroke::NONE,
        ));
        if offscreen {
            // Text in the edge gutter, with a full accessible hover title.
            let title = s
                .tickets
                .iter()
                .find(|ticket| ticket.id == id)
                .map_or_else(|| id.to_string(), task_intent_text);
            let label = if prerequisite {
                crate::tr!("Voraussetzung: {}", title)
            } else {
                crate::tr!("Abhängig: {}", title)
            };
            let marker =
                Rect::from_min_size(egui::pos2(lane_x - 8.0, notice_y), egui::vec2(16.0, 18.0));
            ui.interact(marker, ui.id().with(("relation-edge", id)), Sense::hover())
                .on_hover_text(label);
            painter.circle_filled(marker.center(), 4.0, color);
            notice_y += 20.0;
        }
    }
}
