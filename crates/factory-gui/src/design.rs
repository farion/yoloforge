//! Shared interaction geometry, following the user rules in ../AGENTS.md.
use egui::{self, Color32, RichText, emath::GuiRounding as _};

mod action_state;
mod info_tooltip;
pub(crate) use info_tooltip::{InfoTooltip, tooltip_heading, tooltip_section, tooltip_title};
pub use action_state::{
    action_scope, action_tooltip, action_widget, button, disabled_tooltip, incompatible, no_project,
    offline, pending, picking, saving,
};

pub const INPUT_MARGIN: egui::Margin = egui::Margin::symmetric(13, 11);
/// Chat and Intent composers share the transcript surface, without a panel divider.
pub(crate) fn session_prompt_panel(id: egui::Id) -> egui::TopBottomPanel {
    egui::TopBottomPanel::bottom(id)
        .show_separator_line(false)
        .frame(egui::Frame::new().inner_margin(egui::Margin { bottom: 8, ..egui::Margin::ZERO }))
}

pub const ICON_BUTTON_SIZE: f32 = 36.0;
pub const DIALOG_PADDING: i8 = 24;
pub const DIALOG_OUTER_GAP: f32 = 32.0;
const DIALOG_LOADING_SCRIM: Color32 = Color32::from_black_alpha(200);
pub const LIST_ROW_HEIGHT: f32 = 44.0;
pub const PICKER_ROW_HEIGHT: f32 = 38.0;
pub const MAIN_MENU_ITEM_GAP: f32 = 4.0;
pub const RUNNER_ICON: &str = egui_phosphor::regular::CPU;
pub(crate) fn runner_icon(no_intents: bool) -> &'static str {
    if no_intents { egui_phosphor::regular::CHAT_CIRCLE_TEXT } else { RUNNER_ICON }
}

pub(crate) fn runner_role_label(no_intents: bool) -> &'static str {
    if no_intents { crate::tr!("Nur Chats") } else { crate::tr!("Chats & Intents") }
}
pub(crate) const WORK_INDICATOR_DOT: Color32 = Color32::from_rgb(48, 64, 102);
pub(crate) const WORK_INDICATOR_COLORS: [Color32; 6] = [
    Color32::from_rgb(117, 151, 244),
    Color32::from_rgb(86, 114, 193),
    Color32::from_rgb(62, 83, 145),
    Color32::from_rgb(44, 60, 106),
    Color32::from_rgb(32, 44, 77),
    Color32::from_rgb(27, 36, 61),
];
pub const HOVER_FILL: Color32 = Color32::from_rgb(54, 65, 81);
pub(crate) const NESTED_ACTION_HOVER_FILL: Color32 = Color32::from_rgb(70, 81, 97);
pub const SELECTED_FILL: Color32 = Color32::from_rgb(30, 48, 69);
/// Twice the main panel's RGB values: lighter, with the same blue-black hue.
pub const SEPARATOR_COLOR: Color32 = Color32::from_rgb(44, 50, 62);
pub(crate) const IDLE_AGENT_BORDER: Color32 = Color32::from_rgb(132, 144, 165);
pub const PAGE_TITLE_FONT_SIZE: f32 = 20.0;
pub const FLOW_CARD_SIZE: egui::Vec2 = egui::vec2(244.0, 106.0);
pub const FLOW_MIN_CARD_WIDTH: f32 = 204.0;
pub const FLOW_CARD_GAP: f32 = 14.0;
pub const FLOW_COLUMN_GAP: f32 = 12.0;
pub const FLOW_VISIBLE_CARDS: usize = 20;
pub const FLOW_TRANSITION_MS: f32 = 650.0;
pub const FLOW_HEADER_FILL: Color32 = Color32::from_rgb(29, 34, 43);
pub const FLOW_HEADER_BUSY_LOW: Color32 = Color32::from_rgb(25, 39, 58);
pub const FLOW_HEADER_BUSY_HIGH: Color32 = Color32::from_rgb(32, 55, 83);
pub const FLOW_TASK_FILL: Color32 = Color32::from_rgb(32, 51, 75);
pub(crate) const FLOW_ACTION_FILL: Color32 = Color32::from_rgb(36, 77, 121);
pub(crate) const FLOW_ACTION_TEXT: Color32 = Color32::WHITE;
pub const FLOW_STATUS_TEXT: Color32 = Color32::WHITE;

/// Status semantics only; identity pills, log levels and OpenCode content are independent.
pub fn status_icon(color: Color32) -> &'static str {
    use crate::app::{BLUE, GREEN, AMBER, RED, PURPLE};
    use egui_phosphor::regular as icons;
    if color == GREEN { icons::CHECK_CIRCLE }
    else if color == BLUE { icons::GEAR_SIX }
    else if color == AMBER { icons::CLOCK }
    else if color == PURPLE { icons::QUESTION }
    else if color == RED { icons::WARNING_CIRCLE }
    else { icons::MINUS }
}

const STATUS_ICON_SIZE: f32 = 12.0;
pub(crate) const ACCEPTANCE_ICON: &str = egui_phosphor::regular::CHECK_CIRCLE;

pub(crate) fn labeled_status_icon(label: &str, color: Color32) -> &'static str {
    if color == crate::app::PURPLE && label == crate::tr!("Bereit") {
        return egui_phosphor::regular::CHAT_CIRCLE_TEXT;
    }
    if factory_core::TicketState::ALL.iter().any(|state|
        state.pill_status() == "technical" && [state.label_de(), state.label_en()].contains(&label)) {
        return egui_phosphor::regular::CLOCK;
    }
    let acceptance = factory_core::TicketState::WaitingAcceptance;
    if color == crate::app::PURPLE && [acceptance.label_de(), acceptance.label_en()].contains(&label) {
        ACCEPTANCE_ICON
    } else {
        status_icon(color)
    }
}

const STATUS_ICON_GAP: f32 = 4.0;
const STATUS_ICON_WIDTH: f32 = STATUS_ICON_SIZE + STATUS_ICON_GAP;

fn paint_status_contents(
    painter: &egui::Painter,
    rect: egui::Rect,
    label_inset: f32,
    label: std::sync::Arc<egui::Galley>,
    icon: Option<(f32, Color32, f32, &'static str)>,
    offline: bool,
) {
    let ppp = painter.ctx().pixels_per_point();
    let (round_rect, round_text) = painter.ctx().tessellation_options(|opts| {
        (opts.round_rects_to_pixels, opts.round_text_to_pixels)
    });
    let snap = |p: egui::Pos2| if round_text { p.round_to_pixels(ppp) } else { p };
    let painted_rect = if round_rect { rect.round_to_pixels(ppp) } else { rect };
    let mut center_y = painted_rect.center().y;
    if label.mesh_bounds.is_positive() {
        let ink_y = label.mesh_bounds.center().y;
        let origin = snap(egui::pos2(rect.left() + label_inset, center_y - ink_y));
        center_y = origin.y + ink_y;
        if offline {
            painter.galley_with_override_text_color(origin, label, Color32::from_gray(220));
        } else { painter.galley(origin, label, Color32::WHITE); }
    }
    if let Some((inset, color, angle, glyph)) = icon {
        let angle = if color == crate::app::BLUE && glyph == egui_phosphor::regular::GEAR_SIX { angle } else { 0.0 };
        // The pill already conveys the status color; keep its icon neutral.
        let color = if offline { Color32::from_gray(220) } else { Color32::WHITE };
        let mut glyph = painter.layout_no_wrap(
            glyph.into(), egui::FontId::proportional(STATUS_ICON_SIZE), color,
        );
        let rotate = egui::emath::Rot2::from_angle(angle);
        let origin = egui::pos2(rect.left() + inset, center_y)
            - rotate * glyph.mesh_bounds.center().to_vec2();
        let snapped = snap(origin);
        // Keep the label sharp, but don't independently snap the icon away from its
        // center line. Apply the subpixel remainder inside the galley, before rotation.
        let shift = rotate.inverse() * (origin - snapped);
        if shift != egui::Vec2::ZERO {
            let glyph = std::sync::Arc::make_mut(&mut glyph);
            glyph.mesh_bounds = glyph.mesh_bounds.translate(shift);
            for row in &mut glyph.rows { row.pos += shift; }
        }
        painter.add(egui::epaint::TextShape::new(snapped, glyph, color).with_angle(angle));
    }
}

pub const FLOW_CARD_TITLE_SIZE: f32 = 12.0;
pub const FLOW_CARD_META_SIZE: f32 = 10.5;
pub(crate) const LIST_CARD_TITLE_SIZE: f32 = 14.0;
pub(crate) const LIST_CARD_DETAIL_SIZE: f32 = 13.0;
pub(crate) const SYNC_ITEM_GAP: f32 = 8.0;
pub(crate) const SYNC_SECTION_GAP: f32 = 24.0;
pub(crate) const SYNC_HEADING_SIZE: f32 = 14.0;
pub const FLOW_CARD_INSET: i8 = 12;
pub(crate) const FLOW_PILL_HEIGHT: f32 = 18.0;
pub(crate) const FLOW_PILL_RADIUS: u8 = 6;
pub(crate) const FLOW_PILL_ACTION_SIZE: egui::Vec2 = egui::vec2(26.0, FLOW_PILL_HEIGHT);
pub(crate) const INTENT_ACCEPT_WIDTH: f32 = 48.0;
pub(crate) const INTENT_ACCEPT_GAP: f32 = 8.0;

pub(crate) struct IntentMilestones {
    completed: usize,
    working: bool,
    integration_skipped: bool,
    offline: bool,
    input: Option<usize>,
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/design/support/intent_milestone_active_icon_fades_blue.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/design/support/intent_milestone_input_overrides_gray_and_green_without_pulsing.rs"));

pub(crate) struct IntentCardPill {
    offline: bool,
    galley: std::sync::Arc<egui::Galley>,
    color: Color32,
    icon: Option<&'static str>,
    gear_angle: Option<f32>,
    width: f32,
}

/// egui 0.33 exposes interact_cursor but does not apply it to all controls.
/// Complete that policy centrally, without replacing text or resize cursors.
pub fn install_interact_cursor(ctx:&egui::Context) {
    ctx.on_end_pass("factory-click-cursor",std::sync::Arc::new(|ctx| {
        if ctx.output(|output|output.cursor_icon)!=egui::CursorIcon::Default {return;}
        let hovered=ctx.interaction_snapshot(|interaction|interaction.hovered.iter().copied().collect::<Vec<_>>());
        if hovered.into_iter().any(|id|ctx.read_response(id).is_some_and(|response|
            response.enabled() && response.hovered() && response.sense.senses_click()
                && !response.sense.senses_drag()))
        {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }));
}

pub fn accent_button(
    ui: &mut egui::Ui,
    button: egui::Button<'_>,
    blocked: Option<&str>,
    idle_fill: Color32,
) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.bg_fill = idle_fill;
        widgets.inactive.weak_bg_fill = idle_fill;
        if idle_fill == primary_action_fill() {
            widgets.hovered.bg_fill = primary_action_hover_fill();
            widgets.hovered.weak_bg_fill = primary_action_hover_fill();
        }
        self::button(ui, button, blocked)
    }).inner
}

/// Inline actions are omitted entirely when they are unavailable.
pub(crate) fn action_link(ui: &mut egui::Ui, label: &str, blocked: Option<&str>) -> Option<egui::Response> {
    (blocked.is_none() && ui.is_enabled()).then(|| ui.link(label))
}

pub(crate) fn choice_tile(ui: &mut egui::Ui, side: f32, icon: &str, label: &str, blocked: Option<&str>) -> egui::Response {
    let response = action_widget(ui, |ui: &mut egui::Ui| {
        let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());
        let active = response.hovered() || response.has_focus() || response.is_pointer_button_down_on();
        ui.painter().rect_filled(rect, 10, if active { HOVER_FILL } else { ui.visuals().widgets.inactive.bg_fill });
        let text_color = ui.visuals().text_color();
        let icon_color = if ui.is_enabled() { crate::app::BLUE } else { text_color };
        let glyph = ui.painter().layout_no_wrap(icon.into(), egui::FontId::proportional(32.0), icon_color);
        let mut job = egui::text::LayoutJob::simple(label.into(),
            egui::TextStyle::Button.resolve(ui.style()), text_color, (side - 40.0).max(1.0));
        job.halign = egui::Align::Center;
        let title = ui.painter().layout_job(job);
        let gap = 16.0;
        let top = rect.center().y - (glyph.mesh_bounds.height() + gap + title.mesh_bounds.height()) / 2.0;
        let icon_pos = egui::pos2(rect.center().x - glyph.mesh_bounds.center().x, top - glyph.mesh_bounds.top());
        let title_pos = egui::pos2(rect.center().x - title.mesh_bounds.center().x,
            top + glyph.mesh_bounds.height() + gap - title.mesh_bounds.top());
        #[cfg(test)]
        ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new(("test-choice-tile-content", label)),
            (rect, glyph.mesh_bounds.translate(icon_pos.to_vec2()), title.mesh_bounds.translate(title_pos.to_vec2()))));
        ui.painter().galley(icon_pos, glyph, icon_color);
        ui.painter().galley(title_pos, title, text_color);
        response
    }, blocked);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub const TASK_METADATA_LINE_GAP: f32 = 6.0;
pub const TASK_ROUTING_NOTE_GAP: f32 = 12.0;

pub fn routing_note_spacing(ui: &mut egui::Ui) {
    ui.add_space((TASK_ROUTING_NOTE_GAP - ui.spacing().item_spacing.y).max(0.0));
}

pub const SECTION_TAB_WIDTH: f32 = 112.0;
pub const SECTION_TAB_HEIGHT: f32 = 36.0;

pub const QUESTION_START_PADDING: i8 = 10;
pub const QUESTION_SECTION_GAP: f32 = 20.0;
pub const QUESTION_HEADING_GAP: f32 = 10.0;
pub const QUESTION_OPTION_GAP: f32 = 14.0;
pub const QUESTION_OPTION_DESCRIPTION_GAP: f32 = 4.0;

pub fn question_heading(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(egui::FontId::new(
        16.0,
        egui::FontFamily::Name("factory-bold".into()),
    )));
}

const BADGE_PADDING: egui::Margin = egui::Margin::symmetric(9, 4);

/// Match the light card pills, independent of the surface underneath.
pub(crate) fn pill_fill(color: Color32) -> Color32 {
    let blend = |foreground: u8, background: u8| {
        ((u16::from(foreground) * 45 + u16::from(background) * 55) / 100) as u8
    };
    Color32::from_rgb(blend(color.r(), FLOW_TASK_FILL.r()),
        blend(color.g(), FLOW_TASK_FILL.g()), blend(color.b(), FLOW_TASK_FILL.b()))
}

pub fn badge_frame(fill: Color32) -> egui::Frame {
    egui::Frame::new()
        .fill(fill)
        .corner_radius(6)
        .inner_margin(BADGE_PADDING)
}

pub(crate) fn status_badge(ui: &mut egui::Ui, text: String, color: Color32, animate: bool) {
    runner_badge(ui, text, color, animate, Default::default());
}

pub(crate) fn runner_badge(ui: &mut egui::Ui, text: String, color: Color32, animate: bool, offline: crate::runner_status::Offline) {
    let glyph = labeled_status_icon(&text, color);
    let color = offline.color(color);
    let left = f32::from(BADGE_PADDING.left);
    let label_inset = left + STATUS_ICON_WIDTH;
    let insets = label_inset + f32::from(BADGE_PADDING.right);
    let available = ui.available_width();
    let label = ui.painter().layout_job(elided_text_job(
        text, egui::TextStyle::Body.resolve(ui.style()), Color32::WHITE, (available - insets).max(1.0), 1,
    ));
    let size = egui::vec2((label.size().x + insets).min(available),
        label.size().y.max(STATUS_ICON_SIZE) + BADGE_PADDING.sum().y);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), label.text()));
    if label.elided { response.on_hover_text(label.text()); }
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, 6, pill_fill(color));
        let angle = gear_angle(ui, animate && glyph == egui_phosphor::regular::GEAR_SIX && color == crate::app::BLUE);
        paint_status_contents(&ui.painter().with_clip_rect(rect), rect, label_inset, label,
            Some((left + STATUS_ICON_SIZE / 2.0, color, angle, glyph)), offline.is_offline());
    }
}

pub fn token_label(tokens: Option<u64>) -> Option<String> {
    let tokens = tokens?;
    let digits = tokens.to_string();
    let mut label = String::new();
    for (index, digit) in digits.bytes().enumerate() {
        if index != 0 && (digits.len() - index) % 3 == 0 {
            label.push('.');
        }
        label.push(char::from(digit));
    }
    label.push_str(" Tks");
    Some(label)
}

pub(crate) fn acceptance_stats(ui: &egui::Ui, snapshot: &factory_protocol::Snapshot,
    ticket: &factory_core::Ticket, width: f32) -> Option<std::sync::Arc<egui::Galley>> {
    if !ticket.status.permits("accept") { return None; }
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width.max(1.0);
    let mut append = |text: &str, color| {
        let text = if job.text.is_empty() { text.to_owned() } else { format!("  {text}") };
        job.append(&text, 0.0, egui::TextFormat::simple(egui::FontId::proportional(12.0), color));
    };
    if let Some(lines) = snapshot.intent_line_counts.get(&ticket.id) {
        append(&format!("+{}", lines.added), crate::app::GREEN);
        append(&format!("-{}", lines.removed), crate::app::RED);
    }
    if let Some(tokens) = token_label(crate::model::task_tokens(snapshot, ticket)) {
        append(&tokens, crate::app::MUTED);
    }
    (!job.text.is_empty()).then(|| ui.painter().layout_job(job))
}

pub fn token_pill(ui: &mut egui::Ui, label: Option<&str>) {
    let Some(label) = label else { return; };
    ui.scope(|ui| crate::app::badge(ui, label, crate::app::MUTED))
        .response
        .on_hover_text(crate::tr!("Gemeldete Eingabe- und Ausgabetokens. Nicht erfasste Nutzung ist nicht enthalten."));
}

pub fn badge_width(ui: &egui::Ui, text: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(text.into(), egui::TextStyle::Body.resolve(ui.style()), ui.visuals().text_color())
        .size().x + 18.0 + ui.spacing().item_spacing.x
}

pub fn history_color(level: factory_protocol::TaskHistoryLevel, info: Color32) -> Color32 {
    use factory_protocol::TaskHistoryLevel::*;
    match level {
        Info => info,
        Success => crate::app::GREEN,
        Warning => crate::app::AMBER,
        Error => crate::app::RED,
        UserAction => crate::app::PURPLE,
    }
}

pub fn ticket_pill(ui: &mut egui::Ui, key: &str) -> egui::Response {
    // Size the badge to its label, not the minimum height of a horizontal control.
    ui.vertical(|ui| {
        badge_frame(Color32::from_rgb(42, 47, 56))
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(RichText::new(key).color(Color32::WHITE))
                        .extend(),
                );
            })
            .response
            .on_hover_text(key)
    })
    .inner
}

#[derive(Clone, Copy)]
pub enum ListEntryKind {
    #[cfg(test)]
    Intent,
    #[cfg(test)]
    Question,
    Session,
    Memorizer,
    Supervisor,
}

impl ListEntryKind {
    fn show(self, ui: &mut egui::Ui) {
        use egui_phosphor::regular::{BRAIN, EYE, TERMINAL_WINDOW};
        let (icon, label) = match self {
            #[cfg(test)]
            Self::Intent => (egui_phosphor::regular::TARGET, crate::tr!("Intent")),
            #[cfg(test)]
            Self::Question => (egui_phosphor::regular::QUESTION, crate::tr!("Frage")),
            Self::Session => (TERMINAL_WINDOW, "Session"),
            Self::Memorizer => (BRAIN, "Memorizer"),
            Self::Supervisor => (EYE, "Supervisor"),
        };
        let response = ui.label(RichText::new(icon).size(18.0).color(crate::app::MUTED));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), label));
        response.on_hover_text(label);
    }
}

/// The caller supplies the full-text tooltip; `text` may already be a summary.
pub fn ticket_title(
    ui: &mut egui::Ui,
    kind: impl Into<Option<ListEntryKind>>,
    key: &str,
    text: &str,
    font: egui::FontId,
    width: f32,
) -> egui::Response {
    // This is a text row, not a row of controls. Let the pill set the row height
    // so the title centers on it rather than on the taller button minimum.
    ui.allocate_ui_with_layout(
        egui::vec2(width.min(ui.available_width()), 0.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            if let Some(kind) = kind.into() {
                kind.show(ui);
            }
            if !key.is_empty() {
                ticket_pill(ui, key);
            }
            let galley = ui.painter().layout_job(elided_text_job(
                text.to_owned(),
                font,
                ui.visuals().text_color(),
                ui.available_width().max(1.0),
                1,
            ));
            ui.add(egui::Label::new(galley).show_tooltip_when_elided(false))
        },
    )
    .inner
}

const COMPACT_STATUS_PADDING: egui::Margin = egui::Margin::symmetric(6, 3);
const COMPACT_STATUS_FONT_SIZE: f32 = 11.0;

fn compact_status_galley(
    ui: &egui::Ui,
    text: &str,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout_job(elided_text_job(
        text.to_owned(),
        egui::FontId::proportional(COMPACT_STATUS_FONT_SIZE),
        Color32::WHITE,
        (max_width - COMPACT_STATUS_PADDING.sum().x - STATUS_ICON_WIDTH).max(1.0),
        1,
    ))
}

/// Small, bounded status pill; full status remains available on hover.
pub fn compact_status_pill(
    ui: &mut egui::Ui,
    text: &str,
    color: Color32,
    max_width: f32,
) -> egui::Response {
    let galley = compact_status_galley(ui, text, max_width);
    show_compact_status_pill(ui, text, color, galley, Default::default())
}

fn show_compact_status_pill(
    ui: &mut egui::Ui,
    text: &str,
    color: Color32,
    galley: std::sync::Arc<egui::Galley>,
    offline: crate::runner_status::Offline,
) -> egui::Response {
    let glyph = labeled_status_icon(text, color);
    let color = offline.color(color);
    let (rect, response) = ui.allocate_exact_size(compact_status_size(&galley), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), text));
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, 6, pill_fill(color));
        let left = f32::from(COMPACT_STATUS_PADDING.left);
        let angle = gear_angle(ui, color == crate::app::BLUE &&
            labeled_status_icon(text, color) == egui_phosphor::regular::GEAR_SIX);
        paint_status_contents(ui.painter(), rect, left + STATUS_ICON_WIDTH, galley,
            Some((left + STATUS_ICON_SIZE / 2.0, color, angle, glyph)), offline.is_offline());
    }
    response.on_hover_text(text)
}

fn compact_status_size(galley: &egui::Galley) -> egui::Vec2 {
    egui::vec2(galley.size().x + STATUS_ICON_WIDTH,
        galley.size().y.max(STATUS_ICON_SIZE)) + COMPACT_STATUS_PADDING.sum()
}

pub(crate) const SECTION_FILTER_WIDTH: f32 = 140.0;

const TAB_PADDING_X: f32 = 8.0;
const TAB_ICON_SPACE: f32 = 28.0;
const SESSION_TITLE_FONT_SIZE: f32 = 14.0;

#[derive(Clone)]
pub struct SessionTabStatus {
    pub label: Option<std::borrow::Cow<'static, str>>,
    pub glyph: &'static str,
    pub color: Color32,
    pub working: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunTabStatus {
    Working(Color32),
    Glyph(&'static str, Color32, &'static str),
    Promptable,
    Idle,
}

enum TabIcon<'a> {
    Glyph(&'a str),
    Session(SessionTabStatus, bool),
    Status(RunTabStatus, bool),
}

#[derive(Clone, Copy)]
enum TabAction {
    Close,
    Attempts,
}

/// Quiet, nearly square task cells; no card border.
pub fn task_row_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgb(27, 31, 39))
        .corner_radius(2)
        .inner_margin(egui::Margin::symmetric(16, 14))
}

/// Paint above the modal, without intercepting the native file-drop events.
pub fn file_drop_overlay(ctx: &egui::Context, accepts_files: bool) {
    if ctx.input(|i| i.raw.hovered_files.is_empty()) {
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::new("native-file-drop-target"),
    ));
    let rect = ctx.content_rect().shrink(16.0);
    painter.rect_filled(rect, 8, Color32::from_black_alpha(175));
    painter.rect_stroke(
        rect,
        8,
        egui::Stroke::new(3.0_f32, crate::app::BLUE),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        if accepts_files {
            crate::tr!("Bilder und Dateien hier loslassen zum Anpinnen")
        } else {
            crate::tr!("Zum Anhängen zuerst eine neue Aufgabe öffnen")
        },
        egui::FontId::proportional(22.0),
        Color32::WHITE,
    );
}

#[derive(Clone)]
struct PromptHistoryCursor {
    index: usize,
    draft: String,
    recalled: String,
}

pub const ATTACHMENT_SIZE: egui::Vec2 = egui::vec2(112.0, 84.0);

pub(crate) enum RowIndicator {
    Activity(Color32, &'static str),
    Status(&'static str, Color32, &'static str),
}

pub(crate) const RAIL_BUTTON_SIZE: egui::Vec2 = egui::vec2(44.0, 44.0);

const NAVIGATION_ACTION_SIZE: egui::Vec2 = egui::Vec2::splat(ICON_BUTTON_SIZE);
const NAVIGATION_TEXT_PADDING: f32 = 14.0;
const NAVIGATION_GLYPH_WIDTH: f32 = 28.0;

enum RowIcon<'a> {
    Glyph(&'a str),
    Logo(Option<&'a factory_core::ProjectLogo>),
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/design/support/session_choice.rs"));

pub const SETTINGS_FOOTER_TOP_GAP: f32 = 12.0;
const SETTINGS_FOOTER_ACTION_HEIGHT: f32 = 40.0;
pub const SETTINGS_FOOTER_HEIGHT: f32 = SETTINGS_FOOTER_TOP_GAP + SETTINGS_FOOTER_ACTION_HEIGHT;
pub const SETTINGS_FIELD_GAP: f32 = 8.0;

const HEADER_LOGO_SIZE: f32 = 28.0;

// Let the available width, not a line break in an intent title, decide where to elide.

#[cfg(test)]
#[path = "../tests/unit/design/tests.rs"]
mod tests;
pub(crate) struct SyncTile<'a> {
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub status: &'a str,
    pub icon: &'a str,
    pub color: Color32,
    pub working: bool,
    pub clickable: bool,
    pub commit: Option<&'a str>,
    pub distance: Option<&'a str>,
}

#[path = "design/intent_cards.rs"]
mod intent_cards;
#[path = "design/tabs.rs"]
mod tabs;
#[path = "design/prompt_inputs.rs"]
mod prompt_inputs;
#[path = "design/attachments.rs"]
mod attachments;
#[path = "design/navigation.rs"]
mod navigation;
#[path = "design/dialogs.rs"]
mod dialogs;
pub(crate) use intent_cards::intent_card_action_rects;
pub(crate) use intent_cards::intent_card_accept_action;
pub(crate) use intent_cards::tile_fill;
pub(crate) use intent_cards::intent_card_shapes;
pub(crate) use intent_cards::intent_list_card;
use intent_cards::list_card;
pub(crate) use intent_cards::intent_list_title;
pub(crate) use intent_cards::intent_list_header;
pub(crate) use intent_cards::intent_list_preview;
pub(crate) use intent_cards::intent_list_metadata;
pub(crate) use intent_cards::intent_footer_height;
pub(crate) use intent_cards::intent_list_footer;
#[cfg(test)]
pub(crate) use intent_cards::flow_status_text;
pub(crate) use intent_cards::intent_card_pill_action;
pub use tabs::section_toolbar;
pub(crate) use tabs::section_filter;
pub use tabs::section_toolbar_action;
pub use tabs::tab;
pub use tabs::tab_with_icon;
pub use tabs::session_tab;
pub use tabs::run_tab;
pub(crate) use tabs::faded_single_line;
use tabs::paint_opencode_mark;
pub use tabs::elide;
pub use tabs::elide_first_line;
pub use tabs::elided_text_job;
pub use prompt_inputs::singleline;
pub use prompt_inputs::multiline;
pub use prompt_inputs::input_hint;
#[cfg(test)]
use prompt_inputs::peon_prompt_hints;
#[cfg(test)]
use prompt_inputs::peon_prompt_hint;
pub use prompt_inputs::task_prompt_with_history;
pub use prompt_inputs::question_answer_editor;
pub(crate) use prompt_inputs::answer_prompt;
pub use prompt_inputs::task_prompt_read_only;
pub use prompt_inputs::task_prompt_preview;
pub use attachments::attachment_tile;
pub use attachments::attachment_preview_tile;
pub use attachments::file_thumbnail;
#[cfg(test)]
use attachments::attachment_text;
pub use attachments::attachment_details;
pub(crate) use attachments::image_loading_bar;
pub use attachments::number;
pub(crate) use navigation::row_dropdown;
pub(crate) use navigation::row_dropdown_with_popup_width;
pub use navigation::navigation_row;
pub use navigation::picker_row;
pub(crate) use navigation::row_popup;
pub(crate) use navigation::paint_centered_icon;
pub(crate) use navigation::navigation_icon;
pub(crate) use navigation::rail_popup;
pub(crate) use navigation::picker_row_with_logo;
pub use navigation::navigation_row_with_icon;
pub use navigation::navigation_row_with_badges;
pub use navigation::navigation_row_with_activity;
pub(crate) use navigation::gear_angle;

/// Decorative animation belongs to the active native window. Data updates
/// remain independent and can repaint an unfocused window when necessary.
pub(crate) fn animations_enabled(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.focused) && ctx.style().animation_time > 0.0
}

pub use navigation::navigation_row_with_status_icon;
pub(crate) use navigation::navigation_row_with_trailing_action;
#[cfg(test)]
use navigation::navigation_row_content;
pub use navigation::paint_gear;
pub(crate) use navigation::opencode_activity_toggle;
pub use navigation::icon_button;
pub(crate) use navigation::status_icon_button;
pub(crate) use navigation::primary_action_fill;
pub(crate) use navigation::primary_action_hover_fill;
pub(crate) use navigation::project_menu_button;
pub(crate) use navigation::navigation_action_button;
pub use navigation::flat_icon_button;
pub use dialogs::dialog_loading_overlay;
pub(crate) use dialogs::window_loading_overlay;
pub use dialogs::dialog_content_size;
pub use dialogs::wide_dialog_content_size;
pub use dialogs::section_heading;
pub use dialogs::list_empty_state;
pub use dialogs::list_empty_state_with_hint;
pub use dialogs::settings_field;
pub use dialogs::settings_body_height;
pub use dialogs::settings_footer;
pub use dialogs::dialog_footer;
pub use dialogs::settings_save_button;
pub use dialogs::dialog_header;
pub use dialogs::dialog_header_with_logo;
pub(crate) use dialogs::single_line_title;
pub use dialogs::content_header;
pub use dialogs::intent_content_header;
pub use dialogs::intent_history_content_header;
pub use dialogs::session_content_header;
pub(crate) use dialogs::sync_status_tile;
