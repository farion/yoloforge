use super::*;

pub fn singleline(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).margin(INPUT_MARGIN)
}

pub fn multiline(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::multiline(text).margin(INPUT_MARGIN)
}

pub fn input_hint(text: &str) -> RichText {
    RichText::new(text)
        .color(Color32::from_rgb(116, 124, 138))
        .italics()
}

pub(super) fn peon_prompt_hints() -> [&'static str; 2] {
    [
        crate::tr!("Arbeit, Arbeit!"),
        crate::tr!("Was soll getan werden?"),
    ]
}

pub(super) fn peon_prompt_hint(ui: &egui::Ui) -> &'static str {
    let id = ui.id().with("peon-prompt-hint");
    ui.ctx().data_mut(|data| {
        *data.get_temp_mut_or_insert_with(id, || {
            let random = egui::Id::new(factory_core::RequestId::new()).value();
            peon_prompt_hints()[random as usize % peon_prompt_hints().len()]
        })
    })
}

/// OpenCode-like composer. The editor grows with its content; the surrounding
/// dialog owns scrolling, so this never creates a second scroll area.
pub fn task_prompt_with_history(
    ui: &mut egui::Ui,
    text: &mut String,
    rows: usize,
    history: &[&str],
) -> (egui::Response, bool) {
    let response = task_prompt_buffer(
        ui,
        text,
        rows,
        peon_prompt_hint(ui),
        egui::Modifiers::SHIFT,
        Some(history),
    );
    prompt_submit(ui, response)
}

pub(super) fn prompt_history_keys(
    ui: &egui::Ui,
    id: egui::Id,
    text: &mut dyn egui::TextBuffer,
    history: &[&str],
) -> bool {
    use egui::{
        text::{CCursor, CCursorRange},
        Event, Key,
    };
    let history_id = id.with("prompt-history");
    let mut changed = false;
    if ui.is_enabled()
        && ui.memory(|m| m.has_focus(id) && m.allows_interaction(ui.layer_id()))
        && !ui.data(|d| {
            d.get_temp::<bool>(id.with("prompt-ime-composing"))
                .unwrap_or(false)
        })
        && !ui.input(|i| i.events.iter().any(|event| matches!(event, Event::Ime(_))))
    {
        let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        let has_selection = state
            .cursor
            .char_range()
            .is_some_and(|range| !range.is_empty());
        let mut cursor = state.cursor.char_range().map_or_else(
            || CCursor::new(text.as_str().chars().count()),
            |r| r.primary,
        );
        let mut recall = ui
            .data(|d| d.get_temp::<PromptHistoryCursor>(history_id))
            .filter(|r| r.recalled == text.as_str() && r.index < history.len());
        let mut moved = false;
        // Use the same width, font and layout as the TextEdit below, including soft wraps.
        let wrap_width = (ui.available_width() - INPUT_MARGIN.sum().x).max(24.0);
        let mut editor_has_input = false;
        let mut events = ui.input_mut(|input| std::mem::take(&mut input.events));
        events.retain(|event| {
            // Once egui needs to process an event, its cursor/text may differ from ours.
            if editor_has_input {
                return true;
            }
            editor_has_input = matches!(
                event,
                Event::Text(_)
                    | Event::Paste(_)
                    | Event::Cut
                    | Event::PointerButton { pressed: true, .. }
                    | Event::Key { pressed: true, .. }
            );
            let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            if modifiers.ctrl && !modifiers.shift && !modifiers.alt && !modifiers.mac_cmd {
                let value = text.as_str();
                let byte = value
                    .char_indices()
                    .nth(cursor.index)
                    .map_or(value.len(), |(i, _)| i);
                let target = match key {
                    // Select-all belongs to TextEdit, including when history is enabled.
                    Key::E => value[byte..].find('\n').map_or(value.len(), |i| byte + i),
                    _ => return true,
                };
                cursor = CCursor::new(text.as_str()[..target].chars().count());
            } else if *modifiers == egui::Modifiers::NONE
                && !history.is_empty()
                && !has_selection
                && (matches!(key, Key::ArrowUp)
                    || matches!(key, Key::ArrowDown) && recall.is_some())
            {
                let job = egui::text::LayoutJob::simple(
                    text.as_str().to_owned(),
                    prompt_font(),
                    ui.visuals()
                        .override_text_color
                        .unwrap_or_else(|| ui.visuals().widgets.inactive.text_color()),
                    wrap_width,
                );
                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                let row = galley.layout_from_cursor(cursor).row;
                match key {
                    Key::ArrowUp if row == 0 => {
                        let index = recall
                            .as_ref()
                            .map_or(history.len(), |r| r.index)
                            .saturating_sub(1);
                        let draft = recall
                            .take()
                            .map_or_else(|| text.as_str().to_owned(), |r| r.draft);
                        text.replace_with(history[index]);
                        recall = Some(PromptHistoryCursor {
                            index,
                            draft,
                            recalled: history[index].to_owned(),
                        });
                    }
                    Key::ArrowDown if row + 1 >= galley.rows.len() => {
                        let mut r = recall.take().unwrap();
                        r.index += 1;
                        if let Some(next) = history.get(r.index) {
                            text.replace_with(next);
                            r.recalled = (*next).to_owned();
                            recall = Some(r);
                        } else {
                            text.replace_with(&r.draft);
                        }
                    }
                    _ => return true,
                }
                cursor = CCursor::new(text.as_str().chars().count());
                changed = true;
            } else {
                return true;
            }
            moved = true;
            editor_has_input = false;
            false
        });
        ui.input_mut(|input| input.events = events);
        if moved {
            state.cursor.set_char_range(Some(CCursorRange::one(cursor)));
            state.store(ui.ctx(), id);
            ui.data_mut(|d| {
                if let Some(recall) = recall {
                    d.insert_temp(history_id, recall);
                } else {
                    d.remove::<PromptHistoryCursor>(history_id);
                }
            });
        }
    }
    changed
}

pub fn question_answer_editor(
    ui: &mut egui::Ui,
    text: &mut String,
    blocked: Option<&'static str>,
) -> (egui::Response, bool) {
    answer_prompt(ui, text, 2, blocked)
}

pub(crate) fn answer_prompt(
    ui: &mut egui::Ui,
    text: &mut String,
    rows: usize,
    blocked: Option<&'static str>,
) -> (egui::Response, bool) {
    action_scope(ui, blocked, |ui| {
        let hint = if blocked.is_none() {
            crate::tr!("Antwort eingeben …")
        } else {
            ""
        };
        let response = task_prompt_buffer(ui, text, rows, hint, egui::Modifiers::SHIFT, None);
        let response = action_tooltip(ui, response, None);
        prompt_submit(ui, response)
    })
    .inner
}

pub(super) fn prompt_submit(ui: &mut egui::Ui, response: egui::Response) -> (egui::Response, bool) {
    let ime_id = response.id.with("prompt-ime-composing");
    let was_composing = ui
        .data(|data| data.get_temp::<bool>(ime_id))
        .unwrap_or(false);
    if !response.enabled()
        || !response.has_focus()
        || !ui.memory(|m| m.allows_interaction(ui.layer_id()))
    {
        if was_composing {
            ui.data_mut(|data| data.remove::<bool>(ime_id));
        }
        return (response, false);
    }
    let (composing, submit) = ui.input_mut(|input| {
        let mut composing = was_composing;
        let mut ime_event = false;
        for event in &input.events {
            if let egui::Event::Ime(event) = event {
                ime_event = true;
                composing = matches!(event, egui::ImeEvent::Enabled | egui::ImeEvent::Preedit(_));
            }
        }
        let mut submit = false;
        if !was_composing && !ime_event {
            input.events.retain(|event| {
                if let egui::Event::Key {
                    key: egui::Key::Enter,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } = event
                {
                    if *modifiers == egui::Modifiers::NONE {
                        submit |= !repeat;
                        return false;
                    }
                }
                true
            });
        }
        (composing, submit)
    });
    if was_composing != composing {
        ui.data_mut(|data| data.insert_temp(ime_id, composing));
    }
    (response, submit)
}

pub fn task_prompt_read_only(ui: &mut egui::Ui, text: &str, rows: usize) -> egui::Response {
    let mut buffer = text;
    task_prompt_buffer(
        ui,
        &mut buffer,
        rows,
        peon_prompt_hint(ui),
        egui::Modifiers::NONE,
        None,
    )
}

pub(super) fn prompt_background(rect: egui::Rect) -> egui::Shape {
    egui::Shape::Vec(vec![
        egui::Shape::rect_filled(rect, 0, Color32::from_rgb(30, 35, 43)),
        egui::Shape::rect_filled(
            egui::Rect::from_min_size(rect.left_top(), egui::vec2(6.0, rect.height())),
            0,
            crate::app::BLUE,
        ),
    ])
}

pub fn task_prompt_preview(ui: &mut egui::Ui, text: &str, rows: usize) {
    let background = ui.painter().add(egui::Shape::Noop);
    let width = ui.available_width();
    let panel = egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(16, 8))
        .show(ui, |ui| {
            let width = (width - 32.0).max(1.0);
            ui.set_min_width(width);
            let job = elided_text_job(
                text.to_owned(),
                egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE),
                ui.visuals().text_color(),
                width,
                rows,
            );
            let galley = ui.painter().layout_job(job);
            ui.add(egui::Label::new(galley).selectable(false));
        });
    ui.painter()
        .set(background, prompt_background(panel.response.rect));
}

pub(super) fn prompt_font() -> egui::FontId {
    egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE)
}

pub(super) fn task_prompt_buffer(
    ui: &mut egui::Ui,
    text: &mut dyn egui::TextBuffer,
    rows: usize,
    hint: &str,
    newline_modifiers: egui::Modifiers,
    history: Option<&[&str]>,
) -> egui::Response {
    let background = ui.painter().add(egui::epaint::Shape::Noop);
    let mut editor = None;
    let editor_id = ui.make_persistent_id("task-prompt-editor");
    if !ui.is_enabled() {
        ui.memory_mut(|memory| memory.surrender_focus(editor_id));
    }
    let width = ui.available_width();
    let panel = egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(12, 0))
        .show(ui, |ui| {
            ui.set_min_width((width - 24.0).max(1.0));
            let height = crate::conversation::line_height(ui);
            ui.add_space((height - INPUT_MARGIN.top as f32).max(0.0));
            let changed =
                history.is_some_and(|history| prompt_history_keys(ui, editor_id, text, history));
            let mut response = multiline(text)
                .id(editor_id)
                .interactive(ui.is_enabled())
                .font(prompt_font())
                .frame(false)
                .hint_text(input_hint(hint))
                .desired_rows(rows)
                .desired_width(f32::INFINITY)
                .return_key(egui::KeyboardShortcut::new(
                    newline_modifiers,
                    egui::Key::Enter,
                ))
                .show(ui)
                .response;
            if changed {
                response.mark_changed();
            }
            editor = Some(response);
            ui.add_space(height);
        });
    ui.painter()
        .set(background, prompt_background(panel.response.rect));
    let response = editor.expect("Prompt editor rendered");
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(egui::Id::new("test-task-prompt"), response.rect);
        data.insert_temp(egui::Id::new("test-task-prompt-id"), response.id);
    });
    response
}
