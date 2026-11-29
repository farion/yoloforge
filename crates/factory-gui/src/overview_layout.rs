use crate::{app::App, design};
use egui::{Shape, Ui, layers::ShapeIdx, vec2};

/// Lay out the tile contents on the Overview paint layer without changing the
/// tile renderer's hit targets, status labels, animation or clipping. Remove
/// this adapter when the tile renderer itself emits the new layout.
pub(crate) fn show(ui: &mut Ui, app: &mut App) {
    let layer = ui.layer_id();
    let start = ui
        .ctx()
        .graphics(|layers| layers.get(layer).map_or(0, |list| list.next_idx().0));
    crate::overview::show(ui, app);
    ui.ctx().graphics_mut(|layers| {
        let Some(list) = layers.get_mut(layer) else {
            return;
        };
        let moves = card_content_moves(list.all_entries().skip(start).map(|entry| &entry.shape));
        for (index, dy) in moves {
            list.mutate_shape(ShapeIdx(start + index), |entry| {
                entry.shape.translate(vec2(0.0, dy))
            });
        }
    });
}

fn card_content_moves<'a>(shapes: impl Iterator<Item = &'a Shape>) -> Vec<(usize, f32)> {
    const GAP: f32 = 4.0;
    let mut moves = Vec::new();
    let mut shapes = shapes.enumerate().peekable();
    while let Some((_, shape)) = shapes.next() {
        let Shape::Rect(reference) = shape else {
            continue;
        };
        if reference.fill != design::FLOW_ID_FILL || (reference.rect.height() - 18.0).abs() > 0.01 {
            continue;
        }
        // Recognize the legacy tile sequence, not the wording of the status.
        // Leave paint from other widgets (or an already reordered tile) alone.
        let content = &mut shapes;
        let Some((_, Shape::Text(id))) = content.next() else {
            continue;
        };
        let Some((pill_index, Shape::Rect(status))) = content.next() else {
            continue;
        };
        let Some((label_index, Shape::Text(label))) = content.next() else {
            continue;
        };
        if id.fallback_color != design::FLOW_ID_TEXT
            || label.fallback_color != design::FLOW_STATUS_TEXT
            || (status.rect.height() - 18.0).abs() > 0.01
            || status.rect.left() != reference.rect.left()
            || (status.rect.top() - reference.rect.bottom() - 2.0).abs() > 0.01
        {
            continue;
        }
        let gear = match content.peek() {
            Some((_, Shape::Text(text)))
                if text.fallback_color == design::FLOW_STATUS_TEXT
                    && text.galley.job.text == egui_phosphor::regular::GEAR_SIX =>
            {
                content.next().map(|(i, _)| i)
            }
            _ => None,
        };
        let Some((prompt_index, Shape::Text(prompt))) = content.next() else {
            continue;
        };
        if prompt.galley.job.wrap.max_rows != 3
            || prompt.pos.x != reference.rect.left()
            || (prompt.pos.y - status.rect.bottom() - 2.0).abs() > 0.01
        {
            continue;
        }
        let prompt_top = reference.rect.bottom() + GAP;
        let status_dy = prompt_top + prompt.galley.size().y + GAP - status.rect.top();
        moves.extend([
            (prompt_index, prompt_top - prompt.pos.y),
            (pill_index, status_dy),
            (label_index, status_dy),
        ]);
        if let Some(index) = gear {
            moves.push((index, status_dy));
        }
    }
    moves
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        i18n::{Language, set_language},
        model::Page,
    };
    use egui::{Color32, Pos2, RawInput, Rect};
    use factory_core::AgentPhase;
    use std::sync::Arc;

    #[test]
    fn overview_places_status_below_the_rendered_prompt() {
        for (width, language) in [(800.0, Language::German), (1680.0, Language::English)] {
            set_language(language);
            for (rows, wraps_and_elides) in [(1, false), (2, false), (3, false), (3, true)] {
                let mut app = crate::tests::fixture();
                app.settings.page = Page::Overview;
                let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
                let working = rows != 3;
                if working {
                    snapshot.questions.clear();
                    snapshot.commands[0].agent_progress.as_mut().unwrap().phase =
                        AgentPhase::Running;
                }
                let ticket = &mut snapshot.tickets[0];
                let reference = "YOLO-1234";
                let prompt = if wraps_and_elides {
                    "A long prompt wraps naturally at the tile width. ".repeat(20)
                } else {
                    ["First line", "Second line", "Third line"][..rows].join("\n")
                };
                ticket.key = reference.into();
                ticket.title = prompt.clone();
                let ticket_id = ticket.id;
                let ctx = app.backend.context().clone();
                let output = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 900.0))),
                        ..Default::default()
                    },
                    |ctx| app.draw_shell(ctx),
                );
                let tile: Rect = ctx
                    .data(|d| d.get_temp(egui::Id::new(("test-flow-task", ticket_id))))
                    .unwrap();
                let text = |color: Color32, label: Option<&str>| {
                    output
                        .shapes
                        .iter()
                        .find_map(|entry| match &entry.shape {
                            Shape::Text(text)
                                if text.fallback_color == color
                                    && tile.contains(text.pos)
                                    && label.is_none_or(|label| label == text.galley.job.text) =>
                            {
                                Some(text)
                            }
                            _ => None,
                        })
                        .unwrap()
                };
                let prompt = output
                    .shapes
                    .iter()
                    .find_map(|entry| match &entry.shape {
                        Shape::Text(text)
                            if text.galley.job.text == prompt && tile.contains(text.pos) =>
                        {
                            Some(text)
                        }
                        _ => None,
                    })
                    .unwrap();
                let id = text(design::FLOW_ID_TEXT, Some(reference));
                let label = text(design::FLOW_STATUS_TEXT, None);
                let pill = |pos| {
                    output
                        .shapes
                        .iter()
                        .find_map(|entry| match &entry.shape {
                            Shape::Rect(rect)
                                if rect.rect.height() == 18.0
                                    && tile.contains_rect(rect.rect)
                                    && rect.rect.contains(pos) =>
                            {
                                Some(rect.rect)
                            }
                            _ => None,
                        })
                        .unwrap()
                };
                let id_pill = pill(id.pos);
                let status_pill = pill(label.pos);
                assert_eq!(prompt.galley.rows.len(), rows);
                assert_eq!(prompt.galley.elided, wraps_and_elides);
                assert_eq!(prompt.pos.x, id_pill.left());
                assert_eq!(status_pill.left(), id_pill.left());
                assert!((prompt.pos.y - id_pill.bottom() - 4.0).abs() < 0.01);
                assert!(
                    (status_pill.top() - prompt.pos.y - prompt.galley.size().y - 4.0).abs() < 0.01
                );
                assert!(!label.galley.elided);
                if working {
                    let gear = text(
                        design::FLOW_STATUS_TEXT,
                        Some(egui_phosphor::regular::GEAR_SIX),
                    );
                    assert!(status_pill.contains(gear.visual_bounding_rect().center()));
                }
            }
        }
    }
}
