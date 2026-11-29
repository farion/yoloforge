//! Keep disabled controls and their localized explanations in sync.

use egui::{Button, InnerResponse, Response, Ui, UiBuilder, UiStackInfo, Widget};

const BLOCKED_ACTION: &str = "factory-blocked-action";

pub fn button(ui: &mut Ui, button: Button<'_>, blocked: Option<&str>) -> Response {
    action_widget(ui, button, blocked)
}

pub fn action_widget(ui: &mut Ui, widget: impl Widget, blocked: Option<&str>) -> Response {
    let response = ui.add_enabled(blocked.is_none(), widget);
    action_tooltip(ui, response, blocked)
}

/// Like `add_enabled_ui`, but children can report why their parent disabled them.
pub fn action_scope<R>(
    ui: &mut Ui,
    blocked: Option<&'static str>,
    draw: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let mut builder = UiBuilder::new();
    if let Some(reason) = blocked {
        builder = builder
            .disabled()
            .ui_stack_info(UiStackInfo::default().with_tag_value(BLOCKED_ACTION, reason));
    }
    ui.scope_builder(builder, draw)
}

/// Attach an explanation to a custom control or a widget in an action scope.
pub fn action_tooltip(ui: &Ui, response: Response, blocked: Option<&str>) -> Response {
    if response.enabled() {
        return response;
    }
    let inherited = ui
        .stack()
        .iter()
        .filter_map(|frame| frame.tags().get_downcast::<&'static str>(BLOCKED_ACTION))
        .last()
        .copied();
    disabled_tooltip(response, inherited.or(blocked))
}

pub fn disabled_tooltip(response: Response, blocked: Option<&str>) -> Response {
    match blocked {
        Some(reason) => response.on_disabled_hover_text(reason),
        None => response,
    }
}

pub fn offline(online: bool) -> Option<&'static str> {
    (!online).then_some(crate::tr!("Keine Verbindung zum Server."))
}

pub fn pending(pending: bool) -> Option<&'static str> {
    pending.then_some(crate::tr!("Eine Anfrage wird noch verarbeitet."))
}

pub fn saving(saving: bool) -> Option<&'static str> {
    saving.then_some(crate::tr!("Änderungen werden gerade gespeichert."))
}

pub fn picking(picking: bool) -> Option<&'static str> {
    picking.then_some(crate::tr!("Ein Auswahldialog ist bereits geöffnet."))
}

pub fn no_project(missing: bool) -> Option<&'static str> {
    missing.then_some(crate::tr!("Wähle zuerst ein Projekt aus."))
}

pub fn incompatible(incompatible: bool) -> Option<&'static str> {
    incompatible.then_some(crate::tr!(
        "Funktion deaktiviert: Serverversion inkompatibel"
    ))
}
