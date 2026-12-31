use super::*;
use factory_protocol::subagents::SubagentPage;

#[derive(Clone)]
pub(crate) struct NavigationControls {
    pub page: SubagentPage,
    pub selected: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) enum NavigationAction {
    Select(Option<String>),
    Shell(String),
    More(String),
}

pub(crate) fn navigation_key(root: CommandId) -> egui::Id {
    egui::Id::new(("session-navigation", root))
}

pub(crate) fn native_status(status: Option<&str>) -> (&'static str, Color32, &'static str) {
    use egui_phosphor::regular::*;
    match status {
        Some("working") => (crate::tr!("Arbeitet"), BLUE, CIRCLE),
        Some("needs_input") => (crate::tr!("Antwort benötigt"), PURPLE, CHAT_CIRCLE_TEXT),
        Some("succeeded") => (crate::tr!("Abgeschlossen"), GREEN, CHECK_CIRCLE),
        Some("failed") => (crate::tr!("Fehlgeschlagen"), RED, WARNING_CIRCLE),
        Some("interrupted") => (crate::tr!("Unterbrochen"), MUTED, PAUSE_CIRCLE),
        Some("idle") => (crate::tr!("Fertig"), GREEN, CLOCK),
        Some("removed") => (crate::tr!("Native Session entfernt"), MUTED, ARCHIVE),
        _ => (crate::tr!("Archiviert"), MUTED, ARCHIVE),
    }
}

pub(crate) fn navigation_controls(ui: &mut egui::Ui, root: CommandId) {
    let Some(state) = ui
        .ctx()
        .data(|d| d.get_temp::<NavigationControls>(navigation_key(root)))
    else {
        return;
    };
    let mut action = None;
    if ui.layout().main_dir() == egui::Direction::RightToLeft {
        shell_button(ui, root, &state, &mut action);
        agents_button(ui, root, &state, &mut action);
    } else {
        agents_button(ui, root, &state, &mut action);
        shell_button(ui, root, &state, &mut action);
    }
    if let Some(action) = action {
        ui.ctx()
            .data_mut(|d| d.insert_temp(navigation_key(root).with("action"), action));
    }
}

fn agents_button(
    ui: &mut egui::Ui,
    _root: CommandId,
    state: &NavigationControls,
    action: &mut Option<NavigationAction>,
) {
    let selected = state
        .selected
        .as_ref()
        .and_then(|id| state.page.entries.iter().find(|s| &s.session_id == id));
    let label = format!(
        "{} {}/{}",
        egui_phosphor::regular::ROBOT,
        state.page.working,
        state.page.count
    );
    let button =
        ui.add(egui::Button::new(label).min_size(egui::vec2(0.0, design::ICON_BUTTON_SIZE)));
    button.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, crate::tr!("Subagents"))
    });
    #[cfg(test)]
    ui.data_mut(|d| {
        d.insert_temp(navigation_key(_root).with("agents"), button.rect);
        d.insert_temp(navigation_key(_root).with("agents-popup"), button.id);
    });
    let tooltip = selected.map_or_else(|| crate::tr!("Subagents").to_owned(), |s| s.title.clone());
    let rows = 1 + state.page.entries.len() + usize::from(state.page.next_after.is_some());
    let height = design::PICKER_ROW_HEIGHT
        * (1 + usize::from(state.page.next_after.is_some())) as f32
        + state.page.entries.len() as f32 * design::LIST_ROW_HEIGHT
        + (rows - 1) as f32 * ui.spacing().item_spacing.y;
    design::row_popup(ui, &button, 260.0, height, |ui| {
        let main = design::picker_row(ui, crate::tr!("Hauptsession"), state.selected.is_none());
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(navigation_key(_root).with("main"), main.rect));
        if main.clicked() {
            *action = Some(NavigationAction::Select(None));
            ui.close();
        }
        for child in &state.page.entries {
            let (label, color, glyph) = native_status(child.status.as_deref());
            let title = format!("{} · {label}", child.title);
            let selected = state.selected.as_ref() == Some(&child.session_id);
            let row = if child.status.as_deref() == Some("working") {
                design::navigation_row_with_activity(
                    ui,
                    egui_phosphor::regular::ROBOT,
                    &title,
                    selected,
                    true,
                    color,
                    label,
                )
            } else {
                design::navigation_row_with_status_icon(
                    ui,
                    egui_phosphor::regular::ROBOT,
                    &title,
                    selected,
                    glyph,
                    color,
                    label,
                )
            };
            #[cfg(test)]
            ui.data_mut(|d| d.insert_temp(navigation_key(_root).with(&child.session_id), row.rect));
            if row.on_hover_text(&child.title).clicked() {
                *action = Some(NavigationAction::Select(Some(child.session_id.clone())));
                ui.close();
            }
        }
        if let Some(after) = &state.page.next_after {
            if design::picker_row(ui, crate::tr!("Weitere laden"), false).clicked() {
                *action = Some(NavigationAction::More(after.clone()));
            }
        }
    });
    button
        .on_hover_text(tooltip)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
}

fn shell_button(
    ui: &mut egui::Ui,
    _root: CommandId,
    state: &NavigationControls,
    action: &mut Option<NavigationAction>,
) {
    let button = ui.add(
        egui::Button::new(format!(
            "{} {}",
            egui_phosphor::regular::TERMINAL_WINDOW,
            state.page.shells.len()
        ))
        .min_size(egui::vec2(0.0, design::ICON_BUTTON_SIZE)),
    );
    button.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, crate::tr!("Shells"))
    });
    #[cfg(test)]
    ui.data_mut(|d| {
        d.insert_temp(navigation_key(_root).with("shells"), button.rect);
        d.insert_temp(navigation_key(_root).with("shells-popup"), button.id);
    });
    let rows = state.page.shells.len().max(1);
    let height = if state.page.shells.is_empty() {
        ui.text_style_height(&egui::TextStyle::Body)
    } else {
        rows as f32 * design::PICKER_ROW_HEIGHT
            + rows.saturating_sub(1) as f32 * ui.spacing().item_spacing.y
    };
    design::row_popup(ui, &button, 260.0, height, |ui| {
        for shell in &state.page.shells {
            let origin = state
                .page
                .entries
                .iter()
                .find(|s| s.session_id == shell.session_id)
                .map(|s| s.title.as_str())
                .unwrap_or(crate::tr!("Hauptsession"));
            let text = format!(
                "{origin} · {}",
                shell.command.lines().next().unwrap_or(&shell.command)
            );
            let response = design::picker_row(ui, &text, false).on_hover_text(&shell.command);
            #[cfg(test)]
            ui.data_mut(|d| d.insert_temp(navigation_key(_root).with(&shell.id), response.rect));
            if response.clicked() {
                *action = Some(NavigationAction::Shell(shell.id.clone()));
                ui.close();
            }
        }
        if state.page.shells.is_empty() {
            ui.label(crate::tr!("Keine laufenden Shells"));
        }
    });
    button
        .on_hover_text(crate::tr!("Shells"))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
}
