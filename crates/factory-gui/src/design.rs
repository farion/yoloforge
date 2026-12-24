//! Shared interaction geometry, following the user rules in ../AGENTS.md.
use egui::{self, Color32, RichText, emath::GuiRounding as _};

mod action_state;
mod info_tooltip;
pub(crate) use info_tooltip::{InfoTooltip, tooltip_section, tooltip_title};
pub use action_state::{
    action_scope, action_tooltip, action_widget, button, disabled_tooltip, incompatible, no_project,
    offline, pending, picking, saving,
};

pub const INPUT_MARGIN: egui::Margin = egui::Margin::symmetric(13, 11);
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
        painter.galley(origin, label, Color32::WHITE);
    }
    if let Some((inset, color, angle, glyph)) = icon {
        let angle = if color == crate::app::BLUE && glyph == egui_phosphor::regular::GEAR_SIX { angle } else { 0.0 };
        // The pill already conveys the status color; keep its icon neutral.
        let color = Color32::WHITE;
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

/// Keep the action outside the card, within the original row/lane bounds.
pub(crate) fn intent_card_action_rects(row: egui::Rect, has_action: bool) -> (egui::Rect, Option<egui::Rect>) {
    if !has_action { return (row, None); }
    let action = egui::Rect::from_min_max(egui::pos2(row.right() - INTENT_ACCEPT_WIDTH, row.top()), row.max);
    let card = egui::Rect::from_min_max(row.min, egui::pos2(action.left() - INTENT_ACCEPT_GAP, row.bottom()));
    (card, Some(action))
}

pub(crate) fn intent_card_accept_action(ui: &mut egui::Ui, icon: &str, label: &str, blocked: Option<&str>) -> egui::Response {
    let size = ui.available_size();
    let response = ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(6.0, 6.0);
        accent_button(ui, egui::Button::new("")
            .min_size(size).corner_radius(10), blocked, crate::app::PURPLE)
    }).inner;
    let color = Color32::WHITE;
    let glyph = ui.painter().layout_no_wrap(icon.into(), egui::FontId::proportional(24.0), color);
    ui.painter().galley(response.rect.center() - glyph.mesh_bounds.center().to_vec2(), glyph, color);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label));
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(label)
}

/// Tile backgrounds use 80% opacity; borders and interaction fills are separate.
pub(crate) fn tile_fill(color: Color32) -> Color32 {
    color.gamma_multiply(0.8)
}

pub(crate) fn intent_card_shapes(rect: egui::Rect, border: Color32, fill: Color32) -> [egui::Shape; 3] {
    [
        egui::Shape::rect_filled(rect, 10, fill),
        egui::Shape::rect_stroke(rect, 10, egui::Stroke::new(1.0_f32, border), egui::StrokeKind::Inside),
        egui::Shape::rect_filled(egui::Rect::from_min_size(
            rect.min + egui::vec2(0.0, 12.0), egui::vec2(3.0, (rect.height() - 24.0).max(0.0)),
        ), 2, border),
    ]
}

pub(crate) fn intent_list_card(ui: &mut egui::Ui, border: Color32, clickable: bool,
    content: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    list_card(ui, border, clickable, false, content)
}

fn list_card(ui: &mut egui::Ui, border: Color32, clickable: bool, working: bool,
    content: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let slots = [(); 3].map(|_| ui.painter().add(egui::Shape::Noop));
    // The parent receives clicks on the background; child controls take priority.
    let response = ui.scope_builder(egui::UiBuilder::new().sense(
        if clickable { egui::Sense::click() } else { egui::Sense::hover() }), |ui| {
        egui::Frame::new().inner_margin(egui::Margin::same(FLOW_CARD_INSET)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            content(ui);
        });
    }).response;
    let fill = if working {
        tile_fill(FLOW_TASK_FILL.lerp_to_gamma(crate::app::BLUE, 0.19))
    } else if clickable && (response.contains_pointer() || response.has_focus()) {
        HOVER_FILL
    } else {
        tile_fill(FLOW_TASK_FILL)
    };
    for (slot, shape) in slots.into_iter().zip(intent_card_shapes(response.rect, border, fill)) {
        ui.painter().set(slot, shape);
    }
    if clickable { response.on_hover_cursor(egui::CursorIcon::PointingHand) } else { response }
}

pub(crate) fn intent_list_title(ui: &mut egui::Ui, title: &str, width: f32) -> egui::Response {
    let size = egui::vec2(width.max(1.0), FLOW_PILL_HEIGHT);
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_size(size);
        ui.add(egui::Label::new(RichText::new(title).size(LIST_CARD_TITLE_SIZE))
            .truncate().selectable(false).show_tooltip_when_elided(false)).on_hover_text(title)
    }).inner
}

pub(crate) fn intent_list_header(
    ui: &mut egui::Ui,
    title: &str,
    tokens: Option<u64>,
    has_action: bool,
    status: impl FnOnce(&egui::Ui, f32) -> IntentCardPill,
    action: impl FnOnce(&mut egui::Ui),
) -> (egui::Response, Option<egui::Response>) {
    let tokens = IntentCardPill::tokens(ui, tokens);
    ui.horizontal_top(|ui| {
        let spacing = ui.spacing().item_spacing.x;
        let trailing_width = tokens.as_ref().map_or(0.0, |pill| pill.width() + spacing)
            + if has_action { FLOW_PILL_ACTION_SIZE.x + spacing } else { 0.0 };
        let max_width = ((ui.available_width() - trailing_width) * 0.5).max(0.0);
        status(ui, max_width).show(ui);
        let title = intent_list_title(ui, title, ui.available_width() - trailing_width);
        let trailing = (tokens.is_some() || has_action).then(|| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if has_action { action(ui); }
                if let Some(tokens) = tokens { tokens.show(ui); }
            }).response
        });
        (title, trailing)
    }).inner
}

pub(crate) fn intent_list_preview(ui: &mut egui::Ui, prompt: &str, rows: usize) -> Option<egui::Response> {
    let preview = prompt.lines().filter(|line| !line.trim().is_empty()).collect::<Vec<_>>().join("\n");
    if preview.is_empty() { return None; }
    let mut job = elided_text_job(preview, egui::FontId::proportional(LIST_CARD_DETAIL_SIZE),
        ui.visuals().text_color(), ui.available_width(), rows);
    job.wrap.break_anywhere = false;
    let galley = ui.painter().layout_job(job);
    Some(ui.add(egui::Label::new(galley).selectable(false).show_tooltip_when_elided(false)).on_hover_text(prompt))
}

pub(crate) fn intent_list_metadata(ui: &mut egui::Ui, text: String) -> egui::Response {
    ui.add(egui::Label::new(RichText::new(text).size(FLOW_CARD_META_SIZE).color(crate::app::MUTED))
        .truncate().selectable(false))
}

pub(crate) struct IntentMilestones {
    completed: usize,
    working: bool,
    integration_skipped: bool,
    input: Option<usize>,
}

impl IntentMilestones {
    const SIZE: f32 = 14.0;
    const STEP: f32 = 18.0;
    pub(crate) const WIDTH: f32 = 4.0 * Self::STEP + Self::SIZE;

    pub(crate) fn new(status: factory_core::TicketState, merging: bool) -> Self {
        let input = status.milestone_input();
        Self {
            completed: status.completed_milestones(),
            working: input.is_none() && (status.milestone_working()
                || (status == factory_core::TicketState::IntegrationQueued && merging)),
            integration_skipped: status == factory_core::TicketState::WaitingAcceptance,
            input,
        }
    }

    fn stages() -> [(&'static str, &'static str); 5] {
        use egui_phosphor::regular as icons;
        [
            (icons::CLOCK, crate::tr!("Eingereiht")),
            (icons::GEAR_SIX, crate::tr!("Implementiert")),
            (icons::SHIELD_CHECK, crate::tr!("Gereviewed")),
            (icons::PLUGS_CONNECTED, crate::tr!("Integriert")),
            (icons::CHECK_CIRCLE, crate::tr!("Abgenommen")),
        ]
    }

    pub(crate) fn summary(&self) -> String {
        Self::stages().into_iter().enumerate().map(|(index, (_, label))| {
            let state = if self.input == Some(index) { crate::tr!("Nutzeraktion erforderlich") }
                else if index == 3 && self.integration_skipped { crate::tr!("Nicht nötig") }
                else if index < self.completed { crate::tr!("Erfüllt") }
                else if self.working && index == self.completed { crate::tr!("In Bearbeitung") }
                else { crate::tr!("Offen") };
            format!("{label}: {state}")
        }).collect::<Vec<_>>().join(" · ")
    }

    pub(crate) fn rect(right: f32, center_y: f32) -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(right - Self::WIDTH, center_y - Self::SIZE / 2.0),
            egui::vec2(Self::WIDTH, Self::SIZE))
    }

    fn color(&self, index: usize, pulse: f32) -> Color32 {
        if self.input == Some(index) { crate::app::PURPLE }
        else if index < self.completed { crate::app::GREEN }
        else if index == self.completed && self.working { crate::app::BLUE.gamma_multiply(pulse) }
        else { Color32::from_gray(128) }
    }

    pub(crate) fn paint(&self, ui: &egui::Ui, rect: egui::Rect, animate: bool) {
        if !ui.is_rect_visible(rect) { return; }
        let pulse = if animate && self.working {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
            let time = ui.input(|input| input.time);
            (0.675 + 0.325 * (time * std::f64::consts::TAU / 1.6).cos()) as f32
        } else { 1.0 };
        for (index, (icon, _)) in Self::stages().into_iter().enumerate() {
            ui.painter().text(rect.left_center() + egui::vec2(Self::SIZE / 2.0 + index as f32 * Self::STEP, 0.0),
                egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(Self::SIZE), self.color(index, pulse));
        }
    }
}

#[cfg(test)]
#[test]
fn intent_milestone_active_icon_fades_blue() {
    use crate::app::{BLUE, GREEN};
    use factory_core::TicketState::*;
    for (state, merging) in [(InProgress, false), (Validating, false),
        (IntegrationQueued, true), (TargetMainPending, false)] {
        let milestones = IntentMilestones::new(state, merging);
        assert!(milestones.working, "{state:?}");
        for pulse in [0.35, 0.675, 1.0] {
            for index in 0..5 {
                let expected = if index < milestones.completed { GREEN }
                    else if index == milestones.completed { BLUE.gamma_multiply(pulse) }
                    else { Color32::from_gray(128) };
                assert_eq!(milestones.color(index, pulse), expected, "{state:?}, {index}, {pulse}");
            }
        }
    }
}

#[cfg(test)]
#[test]
fn intent_milestone_input_overrides_gray_and_green_without_pulsing() {
    use crate::app::{PURPLE, GREEN};
    use factory_core::TicketState::*;
    let gray = Color32::from_gray(128);
    for (state, colors) in [
        (DispatchBlocked, [PURPLE, gray, gray, gray, gray]),
        (ImplementationNeedsReply, [GREEN, PURPLE, gray, gray, gray]),
        (ValidationNeedsReply, [GREEN, GREEN, PURPLE, gray, gray]),
        (MergerExhausted, [GREEN, GREEN, GREEN, PURPLE, gray]),
        (WaitingAcceptance, [GREEN, GREEN, GREEN, GREEN, PURPLE]),
        (TargetMainConfirmed, [GREEN, GREEN, GREEN, GREEN, PURPLE]),
        (Accepted, [GREEN; 5]),
        (ImplementationWaitingRunner, [GREEN, gray, gray, gray, gray]),
        (ValidationQueued, [GREEN, GREEN, gray, gray, gray]),
    ] {
        let milestones = IntentMilestones::new(state, false);
        assert_eq!(std::array::from_fn(|i| milestones.color(i, 0.35)), colors, "{state:?}");
        assert_eq!(milestones.summary().matches(crate::tr!("Nutzeraktion erforderlich")).count(),
            usize::from(colors.contains(&PURPLE)), "{state:?}");
    }
    assert!(IntentMilestones::new(WaitingAcceptance, false).summary().contains(crate::tr!("Nicht nötig")));
}

pub(crate) fn intent_footer_height(ui: &egui::Ui) -> f32 {
    ui.fonts_mut(|fonts| fonts.row_height(&egui::FontId::proportional(FLOW_CARD_META_SIZE)))
        .max(IntentMilestones::SIZE)
}

pub(crate) fn intent_list_footer(ui: &mut egui::Ui, text: String, milestones: IntentMilestones, animate: bool) {
    let height = intent_footer_height(ui);
    let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::hover());
    let rect = IntentMilestones::rect(row.right(), row.center().y);
    let text = ui.painter().layout_job(elided_text_job(text, egui::FontId::proportional(FLOW_CARD_META_SIZE),
        crate::app::MUTED, (rect.left() - row.left() - 8.0).max(0.0), 1));
    ui.painter().galley(row.left_center() - egui::vec2(0.0, text.size().y / 2.0), text, crate::app::MUTED);
    milestones.paint(ui, rect, animate);
    let summary = milestones.summary();
    InfoTooltip::new(crate::tr!("Intent-Fortschritt"), "")
        .section(crate::tr!("Phasen"), summary.replace(" · ", "\n"))
        .show(ui.interact(rect, ui.id().with("intent-milestones"), egui::Sense::hover()))
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &summary));
}

pub(crate) fn flow_status_text(status: &str) -> &str {
    if status == crate::tr!("In Bearbeitung") { crate::tr!("Bearbeitung") } else { status }
}

pub(crate) struct IntentCardPill {
    galley: std::sync::Arc<egui::Galley>,
    color: Color32,
    icon: Option<&'static str>,
    gear_angle: Option<f32>,
    width: f32,
}

impl IntentCardPill {
    pub(crate) fn status(ui: &egui::Ui, reference: &str, status: &str, color: Color32, gear_angle: Option<f32>, max_width: f32) -> Self {
        let status = flow_status_text(status);
        let text = if reference.is_empty() { status.to_owned() } else { format!("{reference}: {status}") };
        let icon = (color != crate::app::MUTED).then(|| labeled_status_icon(status, color));
        Self::new(ui, text, color, icon, gear_angle, max_width)
    }

    pub(crate) fn tokens(ui: &egui::Ui, tokens: Option<u64>) -> Option<Self> {
        token_label(tokens).map(|text| Self::new(ui, text, crate::app::MUTED, None, None, ui.available_width()))
    }

    fn new(ui: &egui::Ui, text: String, color: Color32, icon: Option<&'static str>, gear_angle: Option<f32>, max_width: f32) -> Self {
        let icon = icon.filter(|_| max_width >= 27.0);
        let insets = 12.0 + if icon.is_some() { 15.0 } else { 0.0 };
        let galley = ui.painter().layout_job(elided_text_job(text, egui::FontId::proportional(FLOW_CARD_META_SIZE),
            FLOW_STATUS_TEXT, (max_width - insets).max(1.0), 1));
        let width = (galley.size().x.ceil() + insets).min(max_width);
        Self { galley, color, icon, gear_angle, width }
    }

    pub(crate) fn width(&self) -> f32 { self.width }

    pub(crate) fn show(self, ui: &mut egui::Ui) {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(self.width, FLOW_PILL_HEIGHT), egui::Sense::hover());
        let text = self.galley.text();
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
        if self.galley.elided { response.on_hover_text(text); }
        self.paint(ui, rect.min);
    }

    pub(crate) fn paint(self, ui: &egui::Ui, pos: egui::Pos2) {
        let rect = egui::Rect::from_min_size(pos, egui::vec2(self.width, FLOW_PILL_HEIGHT));
        ui.painter().rect_filled(rect, FLOW_PILL_RADIUS, pill_fill(self.color));
        paint_status_contents(&ui.painter().with_clip_rect(rect), rect,
            if self.icon.is_some() { 21.0 } else { 6.0 }, self.galley,
            self.icon.map(|glyph| (12.0, self.color, self.gear_angle.unwrap_or(0.0), glyph)));
    }
}

pub(crate) fn intent_card_pill_action(ui: &mut egui::Ui, icon: &str, label: &str, blocked: Option<&str>) -> egui::Response {
    let response = action_widget(ui, |ui: &mut egui::Ui| {
        let (rect, response) = ui.allocate_exact_size(FLOW_PILL_ACTION_SIZE, egui::Sense::click());
        let fill = if response.hovered() || response.has_focus() || response.is_pointer_button_down_on() {
            NESTED_ACTION_HOVER_FILL
        } else {
            FLOW_ACTION_FILL
        };
        ui.painter().rect_filled(rect, FLOW_PILL_RADIUS, fill);
        let glyph = ui.painter().layout_no_wrap(icon.into(), egui::FontId::proportional(14.0), FLOW_ACTION_TEXT);
        ui.painter().galley(rect.center() - glyph.mesh_bounds.center().to_vec2(), glyph, FLOW_ACTION_TEXT);
        response
    }, blocked);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label));
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(label)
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
    let glyph = labeled_status_icon(&text, color);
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
            Some((left + STATUS_ICON_SIZE / 2.0, color, angle, glyph)));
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
    show_compact_status_pill(ui, text, color, galley)
}

fn show_compact_status_pill(
    ui: &mut egui::Ui,
    text: &str,
    color: Color32,
    galley: std::sync::Arc<egui::Galley>,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(compact_status_size(&galley), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), text));
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, 6, pill_fill(color));
        let left = f32::from(COMPACT_STATUS_PADDING.left);
        let angle = gear_angle(ui, color == crate::app::BLUE &&
            labeled_status_icon(text, color) == egui_phosphor::regular::GEAR_SIX);
        paint_status_contents(ui.painter(), rect, left + STATUS_ICON_WIDTH, galley,
            Some((left + STATUS_ICON_SIZE / 2.0, color, angle, labeled_status_icon(text, color))));
    }
    response.on_hover_text(text)
}

fn compact_status_size(galley: &egui::Galley) -> egui::Vec2 {
    egui::vec2(galley.size().x + STATUS_ICON_WIDTH,
        galley.size().y.max(STATUS_ICON_SIZE)) + COMPACT_STATUS_PADDING.sum()
}

/// Shared search-left / tabs-right toolbar, with an optional leading action.
pub fn section_toolbar(
    ui: &mut egui::Ui,
    id: &str,
    query: &mut String,
    hint: &str,
    tabs: &[(&str, usize)],
    selected: &mut usize,
) {
    section_toolbar_with(ui, id, query, hint, tabs, selected, |_| {});
}

pub fn section_toolbar_with(
    ui: &mut egui::Ui,
    id: &str,
    query: &mut String,
    hint: &str,
    tabs: &[(&str, usize)],
    selected: &mut usize,
    leading: impl FnOnce(&mut egui::Ui),
) {
    section_toolbar_extras(ui, id, query, hint, tabs, selected, leading, 0.0, |_| {});
}

pub(crate) const SECTION_FILTER_WIDTH: f32 = 140.0;

pub(crate) fn section_filter<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    label: &str,
    selected: &mut T,
    options: &[(T, &str)],
) -> egui::Response {
    let text = options.iter().find(|(value, _)| value == selected).map_or("", |(_, text)| *text);
    let response = egui::ComboBox::from_id_salt("section-filter")
        .selected_text(text)
        .width(SECTION_FILTER_WIDTH)
        .show_ui(ui, |ui| {
            for &(value, text) in options {
                let option = navigation_row(ui, text, *selected == value, None);
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-section-filter-option", label, text)), option.rect));
                if option.clicked() {
                    *selected = value;
                    ui.close();
                }
            }
        }).response;
    response.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(crate) fn section_toolbar_extras(
    ui: &mut egui::Ui,
    id: &str,
    query: &mut String,
    hint: &str,
    tabs: &[(&str, usize)],
    selected: &mut usize,
    leading: impl FnOnce(&mut egui::Ui),
    filter_width: f32,
    filter: impl FnOnce(&mut egui::Ui),
) {
    section_toolbar_action(ui, id, query, hint, tabs, selected, leading, filter_width, filter, None);
}

pub fn section_toolbar_action<C: Copy + Into<Option<usize>>>(
    ui: &mut egui::Ui, id: &str, query: &mut String, hint: &str,
    tabs: &[(&str, C)], selected: &mut usize, leading: impl FnOnce(&mut egui::Ui),
    filter_width: f32, filter: impl FnOnce(&mut egui::Ui),
    action: Option<(&str, Option<&str>)>,
) -> bool {
    let labels: Vec<_> = tabs.iter().map(|&(title, count)| {
        let count = count.into();
        (count.map_or_else(|| title.to_owned(), |count| format!("{title} ({count})")), count)
    }).collect();
    ui.push_id(id, |ui| {
        let tab_width = section_tab_width(ui, labels.iter().map(|(label, _)| label.as_str()));
        let reserved = tabs.len() as f32 * (tab_width + ui.spacing().item_spacing.x)
            + if filter_width > 0.0 { filter_width + ui.spacing().item_spacing.x } else { 0.0 };
        let action_fits = action.is_some_and(|(label, _)| {
            let width = ui
                .painter()
                .layout_no_wrap(
                    label.to_owned(),
                    egui::TextStyle::Button.resolve(ui.style()),
                    Color32::WHITE,
                )
                .size()
                .x;
            ui.available_width()
                >= reserved + 80.0 + width + 2.0 * ui.spacing().button_padding.x
                    + ui.spacing().item_spacing.x
        });
        let show_action = |ui: &mut egui::Ui| {
            action.is_some_and(|(label, blocked)| {
                let button = self::button(ui, egui::Button::new(label), blocked);
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new(format!("test-{id}-action")), button.rect)
                });
                button.clicked()
            })
        };
        let clicked_above = !action_fits && show_action(ui);
        let _row = ui.horizontal(|ui| {
            leading(ui);
            let clicked_inline = action_fits && show_action(ui);
            let width = (ui.available_width() - reserved).clamp(80.0, 280.0)
                - f32::from(INPUT_MARGIN.left + INPUT_MARGIN.right);
            let _search = ui.add(singleline(query).hint_text(input_hint(hint)).desired_width(width));
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new(format!("test-{id}-search")), _search.rect)
            });
            filter(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (index, (label, _count)) in labels.iter().enumerate().rev() {
                    let active = *selected == index;
                    let tab = tab(ui, label, active, tab_width, false).0;
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(
                            egui::Id::new((format!("test-{id}-bucket-tab"), index)),
                            (tab.rect, active, *_count),
                        )
                    });
                    if tab.clicked() {
                        *selected = index;
                    }
                }
            });
            clicked_inline
        });
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                egui::Id::new(format!("test-{id}-controls-row")),
                _row.response.rect,
            )
        });
        clicked_above || _row.inner
    })
    .inner
}

pub(crate) fn section_tab_width<'a>(ui: &egui::Ui, labels: impl IntoIterator<Item = &'a str>) -> f32 {
    labels.into_iter().map(|label| {
        ui.painter().layout_no_wrap(label.to_owned(), egui::FontId::proportional(16.0), Color32::WHITE)
            .size().x + 24.0
    }).fold(SECTION_TAB_WIDTH, f32::max)
}

/// Shared tab appearance for list sections and the global session header.
/// Closing a header tab only removes the view, never the underlying session.
pub fn tab(
    ui: &mut egui::Ui,
    text: &str,
    selected: bool,
    width: f32,
    closable: bool,
) -> (egui::Response, bool) {
    tab_with_icon(ui, None, text, selected, width, closable)
}

const TAB_PADDING_X: f32 = 8.0;
const TAB_ICON_SPACE: f32 = 28.0;
const SESSION_TITLE_FONT_SIZE: f32 = 14.0;

pub fn tab_with_icon(
    ui: &mut egui::Ui,
    icon: Option<&str>,
    text: &str,
    selected: bool,
    width: f32,
    closable: bool,
) -> (egui::Response, bool) {
    tab_with_icon_blocked(ui, icon, text, selected, width, closable, None)
}

pub fn tab_with_icon_blocked(
    ui: &mut egui::Ui, icon: Option<&str>, text: &str, selected: bool,
    width: f32, closable: bool, blocked: Option<&str>,
) -> (egui::Response, bool) {
    let (tab, close) = tab_control(ui, icon.map(TabIcon::Glyph), text, selected, width,
        closable.then_some(TabAction::Close), None, blocked);
    (tab, close.is_some_and(|close| close.clicked()))
}

#[derive(Clone)]
pub struct SessionTabStatus {
    pub label: Option<std::borrow::Cow<'static, str>>,
    pub glyph: &'static str,
    pub color: Color32,
    pub working: bool,
}

pub fn session_tab(ui: &mut egui::Ui, status: SessionTabStatus, text: &str,
    selected: bool, width: f32, blocked: Option<&str>, animate: bool,
) -> (egui::Response, bool) {
    let (tab, close) = tab_control(ui, Some(TabIcon::Session(status, animate)),
        text, selected, width, Some(TabAction::Close), None, blocked);
    (tab, close.is_some_and(|close| close.clicked()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunTabStatus {
    Working(Color32),
    Glyph(&'static str, Color32, &'static str),
    Promptable,
    Idle,
}

impl RunTabStatus {
    pub(crate) fn waiting(label: &'static str) -> Self {
        let color = crate::app::AMBER;
        Self::Glyph(status_icon(color), color, label)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Working(_) => crate::tr!("Ausführung läuft"),
            Self::Glyph(_, _, label) => label,
            Self::Promptable => crate::tr!("OpenCode: Prompt möglich"),
            Self::Idle => crate::tr!("Inaktiv · kein Prompt möglich"),
        }
    }
}

pub fn run_tab(
    ui: &mut egui::Ui, id: egui::Id, title: &str, selected: bool, status: RunTabStatus, attempts: bool, animate: bool,
) -> (egui::Response, Option<egui::Response>) {
    let width = ui.fonts_mut(|fonts| fonts.layout_no_wrap(title.into(), egui::FontId::proportional(16.0),
        Color32::WHITE).size().x.ceil()) + 2.0 * TAB_PADDING_X + TAB_ICON_SPACE
        + if attempts { 32.0 } else { 0.0 };
    tab_control(ui, Some(TabIcon::Status(status, animate)), title, selected, width.min(ui.max_rect().width()),
        attempts.then_some(TabAction::Attempts), Some(id), None)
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

fn tab_control(
    ui: &mut egui::Ui, icon: Option<TabIcon<'_>>, text: &str, selected: bool,
    width: f32, action: Option<TabAction>, id: Option<egui::Id>, blocked: Option<&str>,
) -> (egui::Response, Option<egui::Response>) {
    let size = egui::vec2(width, SECTION_TAB_HEIGHT);
    let (rect, response) = if let Some(id) = id {
        let (_, rect) = ui.allocate_space(size);
        (rect, ui.interact(rect, id, egui::Sense::click()))
    } else {
        ui.allocate_exact_size(size, egui::Sense::click())
    };
    let close_rect = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 18.0, rect.center().y),
        egui::vec2(28.0, 28.0),
    );
    let action_button = action.map(|action| {
        let (id, icon, label) = match action {
            TabAction::Close => ("close", egui_phosphor::regular::X, crate::tr!("Tab schließen — Session läuft weiter")),
            TabAction::Attempts => ("attempts", egui_phosphor::regular::CARET_DOWN, crate::tr!("Session auswählen")),
        };
        let button = action_tooltip(ui, ui.interact(close_rect, response.id.with(id), egui::Sense::click()), blocked)
            .on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand);
        button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label));
        (action, button, icon)
    });
    // A child action takes hovered() away from its parent, but the whole tab
    // must stay highlighted while the pointer is over that action.
    let hovered = ui.is_enabled() && ui.rect_contains_pointer(rect);
    let label = match &icon {
        Some(TabIcon::Status(status, _)) => std::borrow::Cow::Owned(format!("{text} — {}", status.label())),
        Some(TabIcon::Session(SessionTabStatus { label: Some(status), .. }, _)) =>
            std::borrow::Cow::Owned(format!("{text} — {status}")),
        _ => std::borrow::Cow::Borrowed(text),
    };
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label.as_ref(),
        )
    });
    if selected || hovered || response.has_focus() {
        ui.painter().rect_filled(
            rect,
            2,
            if selected {
                SELECTED_FILL
            } else {
                HOVER_FILL
            },
        );
    }
    if selected {
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.left(), rect.bottom() - 3.0),
                rect.right_bottom(),
            ),
            0,
            crate::app::BLUE,
        );
    }
    let color = if selected || hovered {
        ui.visuals().text_color()
    } else {
        crate::app::MUTED
    };
    let compact_session = matches!(icon, Some(TabIcon::Session(..)));
    let icon_space = if compact_session { 24.0 } else if icon.is_some() { TAB_ICON_SPACE } else { 0.0 };
    let close_space = if action.is_some() { 32.0 } else { 0.0 };
    let session_title = matches!(action, Some(TabAction::Close));
    let content_rect = egui::Rect::from_min_max(
        rect.min + egui::vec2(TAB_PADDING_X + icon_space, 0.0),
        rect.max - egui::vec2(TAB_PADDING_X + close_space, 0.0),
    );
    let font = egui::FontId::proportional(if session_title { SESSION_TITLE_FONT_SIZE } else { 16.0 });
    let text = if session_title { single_line_title(text) } else { text.to_owned() };
    let width = content_rect.width().max(0.0);
    let galley = if compact_session {
        faded_single_line(ui, text, font, color, width)
    } else {
        ui.painter().layout_job(elided_text_job(text, font, color, width, 1))
    };
    let text_rect = if compact_session {
        egui::Rect::from_min_size(egui::pos2(content_rect.left(), content_rect.center().y - galley.size().y / 2.0), galley.size())
    } else { egui::Rect::from_center_size(content_rect.center(), galley.size()) };
    let position = text_rect.min;
    let _text_center = position+galley.size()/2.0;
    #[cfg(test)]
    ui.ctx().data_mut(|d| d.insert_temp(response.id.with("test-tab-alignment"),
        (text_rect.left(),text_rect.right(),rect)));
    ui.painter().galley(position, galley, color);
    match icon {
        Some(TabIcon::Session(status, animate)) => {
            let center = egui::pos2(rect.left() + TAB_PADDING_X + 9.0, rect.center().y);
            if status.working {
                paint_gear(ui, center, 18.0, status.color, gear_angle(ui, animate && ui.is_enabled() && ui.is_rect_visible(rect)));
            } else {
                ui.painter().text(center, egui::Align2::CENTER_CENTER, status.glyph,
                    egui::FontId::proportional(18.0), status.color);
            }
        }
        Some(TabIcon::Glyph(icon)) => { ui.painter().text(
            egui::pos2(text_rect.left() - 8.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,icon,egui::FontId::proportional(20.0),color,
        ); }
        Some(TabIcon::Status(status, animate)) => {
            let center = egui::pos2(rect.left() + TAB_PADDING_X + 10.0, rect.center().y);
            match status {
                RunTabStatus::Working(color) => paint_gear(ui, center, 18.0, color, gear_angle(ui, animate)),
                RunTabStatus::Promptable => paint_opencode_mark(ui, center),
                status => {
                    let (glyph, color) = match status {
                        RunTabStatus::Glyph(glyph, color, _) => (glyph, color),
                        _ => (egui_phosphor::regular::MOON_STARS, crate::app::MUTED),
                    };
                    ui.painter().text(center, egui::Align2::CENTER_CENTER, glyph,
                        egui::FontId::proportional(18.0), color);
                }
            }
        }
        None => {}
    }
    let action_button = action_button.map(|(_action, button, glyph)| {
        // Paint inside the exact hit rectangle: a Button would expand to the
        // global minimum control height and shift the icon below the title.
        let icon = ui.painter().layout_no_wrap(
            glyph.to_string(),
            egui::FontId::proportional(18.0),
            color,
        );
        let icon_position = close_rect.center() - icon.size() / 2.0;
        #[cfg(test)]
        if matches!(_action, TabAction::Close) { ui.ctx().data_mut(|d| d.insert_temp(
            response.id.with("test-tab-content"),
            (rect, _text_center, icon_position + icon.size() / 2.0, close_rect, hovered),
        )); }
        ui.painter().galley(icon_position, icon, color);
        button
    });
    (
        action_tooltip(ui, response, blocked)
            .on_hover_text(label)
            .on_hover_cursor(egui::CursorIcon::PointingHand),
        action_button,
    )
}

pub(crate) fn faded_single_line(ui: &egui::Ui, text: String, font: egui::FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let whole = ui.painter().layout_no_wrap(text, font.clone(), color);
    if whole.size().x <= width { return whole; }

    // Measure complete glyphs, then fade only the last five visible characters.
    // Alpha blends against the actual background, including on hover and selection.
    let count = whole.rows.first().map_or(0, |row| row.glyphs.iter()
        .take_while(|glyph| glyph.max_x() <= width).count());
    let visible: String = whole.job.text.chars().take(count).collect();
    let visible = visible.trim_end();
    let count = visible.chars().count();
    let fade = [0.83, 0.64, 0.44, 0.24, 0.06];
    let start = visible.char_indices().nth(count.saturating_sub(fade.len()))
        .map_or(0, |(start, _)| start);
    let mut job = egui::text::LayoutJob::default();
    job.append(&visible[..start], 0.0, egui::TextFormat::simple(font.clone(), color));
    for (ch, opacity) in visible[start..].chars().zip(fade.into_iter().skip(fade.len().saturating_sub(count))) {
        let mut bytes = [0; 4];
        job.append(ch.encode_utf8(&mut bytes), 0.0, egui::TextFormat::simple(font.clone(), color.gamma_multiply(opacity)));
    }
    ui.painter().layout_job(job)
}

fn paint_opencode_mark(ui: &egui::Ui, center: egui::Pos2) {
    // Official transparent dark mark, scaled to 16×20 pt:
    // https://opencode.ai/brand/files/opencode-logo-transparent-dark.svg
    let origin = center - egui::vec2(8.0, 10.0);
    let paint = |x, y, w, h, color| {
        ui.painter().rect_filled(egui::Rect::from_min_size(origin + egui::vec2(x, y), egui::vec2(w, h)), 0, color);
    };
    let ink = Color32::from_gray(238);
    paint(0.0, 0.0, 16.0, 4.0, ink);
    paint(0.0, 16.0, 16.0, 4.0, ink);
    paint(0.0, 4.0, 4.0, 12.0, ink);
    paint(12.0, 4.0, 4.0, 12.0, ink);
    paint(4.0, 8.0, 8.0, 8.0, Color32::from_rgba_unmultiplied(238, 238, 238, 71));
}

/// Unicode-safe display elision. Never use this to mutate stored content.
pub fn elide(text: &str, max: usize) -> String {
    let mut chars = text.chars();
    let mut result = chars.by_ref().take(max).collect::<String>();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}

pub fn elide_first_line(text: &str, max: usize) -> String {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("");
    let mut result = elide(first, max);
    if lines.next().is_some() && !result.ends_with('…') {
        result.push('…');
    }
    result
}

pub fn elided_text_job(
    text: String,
    font: egui::FontId,
    color: Color32,
    width: f32,
    rows: usize,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple(text, font, color, width);
    job.wrap.max_rows = rows.max(1);
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    job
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

pub fn singleline(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).margin(INPUT_MARGIN)
}
pub fn multiline(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::multiline(text).margin(INPUT_MARGIN)
}

pub fn input_hint(text: &str) -> RichText {
    RichText::new(text).color(Color32::from_rgb(116, 124, 138)).italics()
}

fn peon_prompt_hints() -> [&'static str; 2] {
    [crate::tr!("Arbeit, Arbeit!"), crate::tr!("Was soll getan werden?")]
}

fn peon_prompt_hint(ui: &egui::Ui) -> &'static str {
    let id = ui.id().with("peon-prompt-hint");
    ui.ctx().data_mut(|data| {
        *data.get_temp_mut_or_insert_with(id, || {
            let random = egui::Id::new(factory_core::RequestId::new()).value();
            peon_prompt_hints()[random as usize % peon_prompt_hints().len()]
        })
    })
}

#[derive(Clone)]
struct PromptHistoryCursor {
    index: usize,
    draft: String,
    recalled: String,
}

/// OpenCode-like composer. The editor grows with its content; the surrounding
/// dialog owns scrolling, so this never creates a second scroll area.
pub fn task_prompt_with_history(ui: &mut egui::Ui, text: &mut String, rows: usize, history: &[&str]) -> (egui::Response, bool) {
    let response = task_prompt_buffer(ui, text, rows, peon_prompt_hint(ui), egui::Modifiers::SHIFT, Some(history));
    prompt_submit(ui, response)
}

fn prompt_history_keys(ui: &egui::Ui, id: egui::Id, text: &mut dyn egui::TextBuffer, history: &[&str]) -> bool {
    use egui::{text::{CCursor, CCursorRange}, Event, Key};
    let history_id = id.with("prompt-history");
    let mut changed = false;
    if ui.is_enabled() && ui.memory(|m| m.has_focus(id) && m.allows_interaction(ui.layer_id()))
        && !ui.data(|d| d.get_temp::<bool>(id.with("prompt-ime-composing")).unwrap_or(false))
        && !ui.input(|i| i.events.iter().any(|event| matches!(event, Event::Ime(_))))
    {
        let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        let has_selection = state.cursor.char_range().is_some_and(|range| !range.is_empty());
        let mut cursor = state.cursor.char_range().map_or_else(|| CCursor::new(text.as_str().chars().count()), |r| r.primary);
        let mut recall = ui.data(|d| d.get_temp::<PromptHistoryCursor>(history_id))
            .filter(|r| r.recalled == text.as_str() && r.index < history.len());
        let mut moved = false;
        // Use the same width, font and layout as the TextEdit below, including soft wraps.
        let wrap_width = (ui.available_width() - INPUT_MARGIN.sum().x).max(24.0);
        let mut editor_has_input = false;
        let mut events = ui.input_mut(|input| std::mem::take(&mut input.events));
        events.retain(|event| {
            // Once egui needs to process an event, its cursor/text may differ from ours.
            if editor_has_input { return true; }
            editor_has_input = matches!(event, Event::Text(_) | Event::Paste(_) | Event::Cut
                | Event::PointerButton { pressed: true, .. } | Event::Key { pressed: true, .. });
            let Event::Key { key, pressed: true, modifiers, .. } = event else { return true; };
            if modifiers.ctrl && !modifiers.shift && !modifiers.alt && !modifiers.mac_cmd {
                let value = text.as_str();
                let byte = value.char_indices().nth(cursor.index).map_or(value.len(), |(i, _)| i);
                let target = match key {
                    // Select-all belongs to TextEdit, including when history is enabled.
                    Key::E => value[byte..].find('\n').map_or(value.len(), |i| byte + i),
                    _ => return true,
                };
                cursor = CCursor::new(text.as_str()[..target].chars().count());
            } else if *modifiers == egui::Modifiers::NONE && !history.is_empty() && !has_selection
                && (matches!(key, Key::ArrowUp) || matches!(key, Key::ArrowDown) && recall.is_some())
            {
                let job = egui::text::LayoutJob::simple(
                    text.as_str().to_owned(), prompt_font(),
                    ui.visuals().override_text_color.unwrap_or_else(|| ui.visuals().widgets.inactive.text_color()),
                    wrap_width,
                );
                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                let row = galley.layout_from_cursor(cursor).row;
                match key {
                    Key::ArrowUp if row == 0 => {
                        let index = recall.as_ref().map_or(history.len(), |r| r.index).saturating_sub(1);
                        let draft = recall.take().map_or_else(|| text.as_str().to_owned(), |r| r.draft);
                        text.replace_with(history[index]);
                        recall = Some(PromptHistoryCursor { index, draft, recalled: history[index].to_owned() });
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
            } else { return true; }
            moved = true;
            editor_has_input = false;
            false
        });
        ui.input_mut(|input| input.events = events);
        if moved {
            state.cursor.set_char_range(Some(CCursorRange::one(cursor)));
            state.store(ui.ctx(), id);
            ui.data_mut(|d| {
                if let Some(recall) = recall { d.insert_temp(history_id, recall); }
                else { d.remove::<PromptHistoryCursor>(history_id); }
            });
        }
    }
    changed
}

pub fn question_answer_editor(ui: &mut egui::Ui, text: &mut String, blocked: Option<&'static str>) -> (egui::Response, bool) {
    answer_prompt(ui, text, 2, blocked)
}

pub(crate) fn answer_prompt(ui: &mut egui::Ui, text: &mut String, rows: usize, blocked: Option<&'static str>) -> (egui::Response, bool) {
    action_scope(ui, blocked, |ui| {
        let hint = if blocked.is_none() { crate::tr!("Antwort eingeben …") } else { "" };
        let response = task_prompt_buffer(ui, text, rows, hint, egui::Modifiers::SHIFT, None);
        let response = action_tooltip(ui, response, None);
        prompt_submit(ui, response)
    }).inner
}

fn prompt_submit(ui: &mut egui::Ui, response: egui::Response) -> (egui::Response, bool) {
    let ime_id = response.id.with("prompt-ime-composing");
    let was_composing = ui.data(|data| data.get_temp::<bool>(ime_id)).unwrap_or(false);
    if !response.enabled() || !response.has_focus() || !ui.memory(|m| m.allows_interaction(ui.layer_id())) {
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
                if let egui::Event::Key { key: egui::Key::Enter, pressed: true, repeat, modifiers, .. } = event {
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
    task_prompt_buffer(ui, &mut buffer, rows, peon_prompt_hint(ui), egui::Modifiers::NONE, None)
}

fn prompt_background(rect: egui::Rect) -> egui::Shape {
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
    ui.painter().set(background, prompt_background(panel.response.rect));
}

fn prompt_font() -> egui::FontId {
    egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE)
}

fn task_prompt_buffer(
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
            let changed = history.is_some_and(|history| prompt_history_keys(ui, editor_id, text, history));
            let mut response = multiline(text)
                .id(editor_id)
                .interactive(ui.is_enabled())
                .font(prompt_font())
                .frame(false)
                .hint_text(input_hint(hint))
                .desired_rows(rows)
                .desired_width(f32::INFINITY)
                .return_key(egui::KeyboardShortcut::new(newline_modifiers, egui::Key::Enter))
                .show(ui)
                .response;
            if changed { response.mark_changed(); }
            editor = Some(response);
            ui.add_space(height);
        });
    ui.painter().set(background, prompt_background(panel.response.rect));
    let response = editor.expect("Prompt editor rendered");
    #[cfg(test)]
    ui.ctx()
        .data_mut(|data| {
            data.insert_temp(egui::Id::new("test-task-prompt"), response.rect);
            data.insert_temp(egui::Id::new("test-task-prompt-id"), response.id);
        });
    response
}

pub const ATTACHMENT_SIZE: egui::Vec2 = egui::vec2(112.0, 84.0);

/// Compact preview with metadata only on hover and a separate remove action.
pub fn attachment_tile(
    ui: &mut egui::Ui,
    name: &str,
    detail: &str,
    blocked: Option<&str>,
    preview: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> bool {
    attachment_tile_mode(ui, name, detail, true, blocked, preview)
}

pub fn attachment_preview_tile(
    ui: &mut egui::Ui,
    name: &str,
    detail: &str,
    preview: impl FnOnce(&mut egui::Ui) -> egui::Response,
) {
    attachment_tile_mode(ui, name, detail, false, None, preview);
}

fn attachment_tile_mode(
    ui: &mut egui::Ui,
    name: &str,
    detail: &str,
    removable: bool,
    blocked: Option<&str>,
    preview: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(ATTACHMENT_SIZE, egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, 4, Color32::from_rgb(36, 40, 48));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(4.0)).layout(
        egui::Layout::centered_and_justified(egui::Direction::TopDown),
    ));
    child.set_clip_rect(rect.shrink(4.0).intersect(ui.clip_rect()));
    let content = preview(&mut child);
    InfoTooltip::new(name, "").section(crate::tr!("Datei"), detail).show(response.union(content));
    if !removable {
        return false;
    }
    let close_rect = egui::Rect::from_min_size(
        rect.right_top() + egui::vec2(-26.0, 2.0),
        egui::vec2(24.0, 24.0),
    );
    let mut overlay = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(response.id.with("remove"))
            .max_rect(close_rect)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    overlay.spacing_mut().button_padding = egui::vec2(2.0, 2.0);
    overlay.spacing_mut().interact_size = egui::vec2(24.0, 24.0);
    let close = overlay.add_enabled(
        blocked.is_none(),
        egui::Button::new(RichText::new(egui_phosphor::regular::X).size(16.0))
            .min_size(close_rect.size())
            .fill(Color32::from_black_alpha(190))
            .corner_radius(4),
    );
    let close = action_tooltip(ui, close, blocked);
    let label = crate::tr!("Anhang {name} entfernen", name = name);
    close.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &label)
    });
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(egui::Id::new(("test-attachment-remove", name)), close.rect);
        data.insert_temp(egui::Id::new(("test-attachment-tile", name)), rect);
    });
    close.on_hover_text(label).clicked()
}

/// Render captured text as text, never as HTML/Markdown or a local file URL.
pub fn file_thumbnail(ui: &mut egui::Ui, file: &factory_core::PromptFile) -> egui::Response {
    let rect = ui.max_rect();
    let response = ui.allocate_rect(rect, egui::Sense::hover());
    if let Some(text) = attachment_text(file) {
        let font = egui::FontId::monospace(8.0);
        let line_height = ui.fonts_mut(|fonts| fonts.row_height(&font));
        let rows = (rect.height() / line_height).floor().max(1.0) as usize;
        let galley = ui.painter().layout_job(elided_text_job(
            text,
            font,
            crate::app::MUTED,
            rect.width(),
            rows,
        ));
        ui.painter().galley(rect.min, galley, crate::app::MUTED);
    } else {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            egui_phosphor::regular::FILE,
            egui::FontId::proportional(32.0),
            crate::app::MUTED,
        );
    }
    response
}

fn attachment_text(file: &factory_core::PromptFile) -> Option<String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let extension = file
        .name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let textual = file.mime.starts_with("text/")
        || matches!(
            file.mime.as_str(),
            "application/json" | "application/xml" | "application/javascript"
        )
        || matches!(
            extension.as_str(),
            "html"
                | "htm"
                | "xml"
                | "svg"
                | "json"
                | "css"
                | "scss"
                | "js"
                | "jsx"
                | "ts"
                | "tsx"
                | "rs"
                | "py"
                | "txt"
                | "md"
                | "csv"
                | "toml"
                | "yaml"
                | "yml"
                | "log"
                | "sh"
                | "sql"
        );
    if !textual {
        return None;
    }
    // Only decode a bounded prefix, even for a multi-megabyte attachment.
    let prefix = file.data.as_bytes().get(..file.data.len().min(2048))?;
    let bytes = STANDARD.decode(prefix).ok()?;
    let text = match std::str::from_utf8(&bytes) {
        Ok(text) => text,
        Err(error) if error.error_len().is_none() => {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).ok()?
        }
        Err(_) => return None,
    };
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return None;
    }
    let mut preview = text.lines().take(12).collect::<Vec<_>>().join("\n");
    if prefix.len() < file.data.len() || text.len() < bytes.len() || text.lines().count() > 12 {
        preview.push('…');
    }
    Some(preview)
}

pub fn attachment_details(mime: &str, data: &str) -> String {
    let bytes = data.len() / 4 * 3
        - data
            .bytes()
            .rev()
            .take_while(|b| *b == b'=')
            .count()
            .min(data.len() / 4 * 3);
    if bytes < 1024 {
        format!("{mime} · {bytes} B")
    } else {
        format!("{mime} · {:.1} KiB", bytes as f64 / 1024.0)
    }
}
pub fn number(ui: &mut egui::Ui, value: &mut u64) -> egui::Response {
    ui.scope(|ui| {
        // DragValue reuses button padding for its internal text editor.
        ui.spacing_mut().button_padding = egui::vec2(10.0, 8.0);
        ui.add(egui::DragValue::new(value).range(0..=u64::MAX))
    })
    .inner
}

/// A row picker uses the content height, not a ScrollArea's cached popup size.
/// Only lists that exceed the space above/below the control need scrolling.
pub(crate) fn row_dropdown(
    ui: &mut egui::Ui, id: impl std::hash::Hash, selected: &str, width: f32,
    rows: usize, contents: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let response = ui.push_id(id, |ui| {
        ui.add_sized(egui::vec2(width, ui.spacing().interact_size.y),
            egui::Button::new(selected).right_text(egui_phosphor::regular::CARET_DOWN).truncate())
    }).inner.on_hover_text(selected).on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::new(egui::WidgetType::ComboBox);
        info.enabled = ui.is_enabled();
        info.current_text_value = Some(selected.to_owned());
        info
    });
    let frame = egui::Frame::popup(ui.style());
    let margins = frame.total_margin().sum();
    let screen = ui.ctx().content_rect();
    let height = rows as f32 * LIST_ROW_HEIGHT
        + rows.saturating_sub(1) as f32 * ui.spacing().item_spacing.y;
    let below = (screen.bottom() - response.rect.bottom() - margins.y).max(0.0);
    let above = (response.rect.top() - screen.top() - margins.y).max(0.0);
    let down = height <= below || below >= above;
    let available = if down { below } else { above };
    egui::Popup::menu(&response).frame(frame).gap(0.0)
        .width(response.rect.width())
        .align(if down { egui::RectAlign::BOTTOM_START } else { egui::RectAlign::TOP_START })
        .align_alternatives(&[])
        .show(|ui| {
            ui.set_width((width - margins.x).max(0.0));
            // An Area remembers its last size. Recalculate the viewport on every
            // frame so expanding the window or changing the options can grow it.
            ui.set_max_height(available);
            if height > available {
                egui::ScrollArea::vertical().max_height(available)
                    .min_scrolled_height(0.0).show(ui, contents);
            } else {
                contents(ui);
            }
            #[cfg(test)]
            ui.data_mut(|d| d.insert_temp(
                egui::Id::new(("test-row-dropdown", response.id)), (height > available, ui.min_rect())));
        });
    response
}

/// Same-width, flat navigation rows. Badge space is inside the hit target.
pub fn navigation_row(
    ui: &mut egui::Ui,
    title: &str,
    selected: bool,
    count: Option<(usize, Color32)>,
) -> egui::Response {
    navigation_row_with_icon(ui, None, title, selected, count)
}

pub fn picker_row(ui: &mut egui::Ui, title: &str, selected: bool) -> egui::Response {
    navigation_row_content(ui, None, title, selected, &[], None, None, PICKER_ROW_HEIGHT, 0.0)
        .on_hover_text(title)
}

pub(crate) enum RowIndicator {
    Activity(Color32, &'static str),
    Status(&'static str, Color32, &'static str),
}

pub(crate) const RAIL_BUTTON_SIZE: egui::Vec2 = egui::vec2(44.0, 44.0);

/// Center the visible glyph, not the font's advance or line box.
pub(crate) fn paint_centered_icon(ui: &egui::Ui, center: egui::Pos2, icon: &str, size: f32, color: Color32) -> egui::Rect {
    let glyph = ui.painter().layout_no_wrap(icon.into(), egui::FontId::proportional(size), color);
    let pos = center - glyph.mesh_bounds.center().to_vec2();
    let bounds = glyph.mesh_bounds.translate(pos.to_vec2());
    ui.painter().galley(pos, glyph, color);
    bounds
}

/// Fixed rail target; badges are overlays and never affect its geometry.
pub(crate) fn navigation_icon(
    ui: &mut egui::Ui, icon: &str, title: &str, selected: bool,
    counts: &[(usize, Color32)], indicator: Option<RowIndicator>, hint: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(RAIL_BUTTON_SIZE, egui::Sense::click());
    if selected || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 5, if selected { SELECTED_FILL } else { HOVER_FILL });
    }
    if selected {
        ui.painter().rect_filled(egui::Rect::from_min_size(
            rect.left_top() + egui::vec2(0.0, 10.0), egui::vec2(2.0, 28.0)), 1, crate::app::BLUE);
    }
    let glyph = paint_centered_icon(ui, rect.center(), icon, 20.0,
        if selected { Color32::WHITE } else { crate::app::MUTED });
    let total = counts.iter().fold(0usize, |total, (n, _)| total.saturating_add(*n));
    let badge = (total > 0).then(|| if total > 99 { "99+".into() } else { total.to_string() });
    if let Some(text) = &badge {
        ui.painter().text(rect.right_top() + egui::vec2(-1.0, 1.0), egui::Align2::RIGHT_TOP,
            text, egui::FontId::proportional(10.0), Color32::WHITE);
    }
    // Error > input > prolonged wait > work > ready. Color is accompanied by a glyph.
    let priority = |color| if color == crate::app::RED { 5 } else if color == crate::app::PURPLE { 4 }
        else if color == crate::app::AMBER { 3 } else if color == crate::app::BLUE { 2 }
        else if color == crate::app::GREEN { 1 } else { 0 };
    let count_status = counts.iter().filter(|(n, _)| *n > 0)
        .max_by_key(|(_, color)| priority(*color)).filter(|(_, color)| priority(*color) > 0)
        .map(|(_, color)| (labeled_status_icon("", *color), *color, ""));
    let status = indicator.map(|indicator| match indicator {
        RowIndicator::Status(icon, color, label) => (icon, color, label),
        RowIndicator::Activity(color, label) => (
            if color == crate::app::PURPLE { egui_phosphor::regular::QUESTION }
            else { egui_phosphor::regular::GEAR_SIX }, color, label),
    });
    let shown = match (count_status, status) {
        (Some(count), Some(status)) if priority(count.1) > priority(status.1) => Some(count),
        (_, Some(status)) => Some(status),
        (count, None) => count,
    };
    if let Some((icon, color, _)) = shown {
        ui.painter().text(rect.right_bottom() - egui::vec2(1.0, 2.0), egui::Align2::RIGHT_BOTTOM,
            icon, egui::FontId::proportional(13.0), color);
    }
    let mut details = title.to_owned();
    if !hint.is_empty() { details.push_str(&format!("\n{hint}")); }
    if let Some((_, _, label)) = status.filter(|(_, _, label)| !label.is_empty()) {
        details.push_str(&format!("\n{label}"));
    }
    if hint.is_empty() {
        for (count, color) in counts.iter().filter(|(n, _)| *n > 0) {
            details.push_str(&format!("\n{count}: {}", rail_count_label(*color)));
        }
    }
    response.widget_info(|| egui::WidgetInfo::selected(
        egui::WidgetType::SelectableLabel, ui.is_enabled(), selected, &details));
    #[cfg(test)]
    ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-rail-icon", title)),
        (rect, glyph, selected, badge, shown.map(|(icon, color, _)| (icon.to_owned(), color)), details.clone())));
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(details)
}

fn rail_count_label(color: Color32) -> &'static str {
    if color == crate::app::RED { crate::tr!("Fehler") }
    else if color == crate::app::PURPLE { crate::tr!("Antwort oder Entscheidung erforderlich") }
    else if color == crate::app::AMBER { crate::tr!("Wartende Intents") }
    else if color == crate::app::BLUE { crate::tr!("Arbeitende Sessions") }
    else if color == crate::app::GREEN { crate::tr!("Erledigt") }
    else { crate::tr!("Anzahl") }
}

/// Side-anchored cached-data panels; egui constrains the Area to the viewport.
pub(crate) fn rail_popup(response: &egui::Response) -> egui::Popup<'_> {
    let width = (response.ctx.content_rect().right() - response.rect.right() - 24.0)
        .clamp(1.0, 320.0);
    egui::Popup::menu(response).align(egui::RectAlign::RIGHT_START)
        .align_alternatives(&[egui::RectAlign::RIGHT_END])
        .width(width)
}

pub(crate) fn picker_row_with_logo(
    ui: &mut egui::Ui, title: &str, selected: bool, logo: Option<&factory_core::ProjectLogo>,
    indicator: Option<RowIndicator>, motion: bool,
) -> egui::Response {
    let (activity, status, hint) = match indicator {
        Some(RowIndicator::Activity(color, hint)) => (Some((gear_angle(ui, motion), color, hint)), None, Some(hint)),
        Some(RowIndicator::Status(icon, color, hint)) => (None, Some((icon, color, hint)), Some(hint)),
        None => (None, None, None),
    };
    navigation_row_content(ui, Some(RowIcon::Logo(logo)), title, selected, &[], activity, status, PICKER_ROW_HEIGHT, 0.0)
        .on_hover_text(hint.map_or_else(|| title.to_owned(), |hint| format!("{title} · {hint}")))
}

pub fn navigation_row_with_icon(
    ui: &mut egui::Ui,
    icon: Option<&str>,
    title: &str,
    selected: bool,
    count: Option<(usize, Color32)>,
) -> egui::Response {
    navigation_row_with_badges(ui, icon, title, selected, count.as_slice()).on_hover_text(title)
}

pub fn navigation_row_with_badges(
    ui: &mut egui::Ui, icon: Option<&str>, title: &str, selected: bool, counts: &[(usize, Color32)],
) -> egui::Response {
    navigation_row_content(ui, icon.map(RowIcon::Glyph), title, selected, counts, None, None, LIST_ROW_HEIGHT, 0.0)
}

pub fn navigation_row_with_activity(
    ui: &mut egui::Ui, icon: &str, title: &str, selected: bool, animate: bool, color: Color32, activity_label: &str,
) -> egui::Response {
    let angle = gear_angle(ui, animate);
    navigation_row_content(ui, Some(RowIcon::Glyph(icon)), title, selected, &[], Some((angle, color, activity_label)), None, LIST_ROW_HEIGHT, 0.0)
        .on_hover_text(activity_label)
}

pub(crate) fn gear_angle(ui: &egui::Ui, animate: bool) -> f32 {
    if animate {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        (ui.input(|i| i.time) % 2.4 / 2.4) as f32 * std::f32::consts::TAU
    } else {
        0.0
    }
}

pub fn navigation_row_with_status_icon(
    ui: &mut egui::Ui,
    icon: &str,
    title: &str,
    selected: bool,
    status_icon: &str,
    status_color: Color32,
    status_label: &str,
) -> egui::Response {
    navigation_row_content(
        ui,
        Some(RowIcon::Glyph(icon)),
        title,
        selected,
        &[],
        None,
        Some((status_icon, status_color, status_label)),
        LIST_ROW_HEIGHT,
        0.0,
    )
    .on_hover_text(status_label)
}

const NAVIGATION_ACTION_SIZE: egui::Vec2 = egui::Vec2::splat(ICON_BUTTON_SIZE);
const NAVIGATION_TEXT_PADDING: f32 = 14.0;
const NAVIGATION_GLYPH_WIDTH: f32 = 28.0;
pub(crate) fn navigation_row_with_trailing_action(
    ui: &mut egui::Ui, icon: &str, title: &str, selected: bool,
    counts: &[(usize, Color32)], indicator: Option<RowIndicator>, animate: bool,
) -> (egui::Response, egui::Rect) {
    let (activity, status, hint) = match indicator {
        Some(RowIndicator::Activity(color, hint)) => (Some((gear_angle(ui, animate), color, hint)), None, Some(hint)),
        Some(RowIndicator::Status(icon, color, hint)) => (None, Some((icon, color, hint)), Some(hint)),
        None => (None, None, None),
    };
    let row = navigation_row_content(ui, Some(RowIcon::Glyph(icon)), title, selected, counts,
        activity, status, LIST_ROW_HEIGHT, NAVIGATION_ACTION_SIZE.x);
    let action = egui::Rect::from_center_size(
        egui::pos2(row.rect.right() - 5.0 - NAVIGATION_ACTION_SIZE.x / 2.0, row.rect.center().y),
        NAVIGATION_ACTION_SIZE);
    (if let Some(hint) = hint { row.on_hover_text(hint) } else { row }, action)
}

enum RowIcon<'a> {
    Glyph(&'a str),
    Logo(Option<&'a factory_core::ProjectLogo>),
}

fn navigation_row_content(
    ui: &mut egui::Ui, icon: Option<RowIcon<'_>>, title: &str, selected: bool,
    counts: &[(usize, Color32)], activity: Option<(f32, Color32, &str)>,
    status_icon: Option<(&str, Color32, &str)>,
    height: f32, trailing_width: f32,
) -> egui::Response {
    const BADGE_MIN_WIDTH: f32 = 24.0;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            activity.map(|(_, _, label)| label).or(status_icon.map(|(_, _, label)| label))
                .map_or_else(|| title.to_owned(), |text| format!("{title} · {text}")),
        )
    });
    let hovered = ui.is_enabled() && ui.rect_contains_pointer(rect);
    if selected || hovered || response.has_focus() {
        let fill = if selected {
            SELECTED_FILL
        } else {
            HOVER_FILL
        };
        ui.painter().rect_filled(rect, 5, fill);
    }
    if selected {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(
                rect.left_top() + egui::vec2(0.0, 10.0),
                egui::vec2(3.0, rect.height() - 20.0),
            ),
            2,
            crate::app::BLUE,
        );
    }
    let color = if selected || hovered || response.has_focus() {
        Color32::from_rgb(241, 244, 249)
    } else {
        crate::app::MUTED
    };
    let badges: Vec<_> = counts.iter().copied().filter(|(n, _)| *n > 0).map(|(n, color)| {
        let text = ui.painter().layout_no_wrap(n.to_string(), egui::FontId::proportional(14.0), Color32::WHITE);
        let size = egui::vec2((text.size().x + 14.0).max(BADGE_MIN_WIDTH), 22.0);
        (text, size, color)
    }).collect();
    let badge_width = badges.iter().map(|(_, size, _)| size.x + 6.0).sum::<f32>()
        + if activity.is_some() || status_icon.is_some() { BADGE_MIN_WIDTH + 6.0 } else { 0.0 };
    let icon_width = match icon {
        Some(RowIcon::Glyph(icon)) => {
            paint_centered_icon(ui, egui::pos2(rect.left() + 23.0, rect.center().y), icon, 20.0, color);
            NAVIGATION_GLYPH_WIDTH
        }
        Some(RowIcon::Logo(logo)) => {
            const SIDE: f32 = 24.0;
            if ui.is_rect_visible(rect) {
                let center = egui::pos2(rect.left() + 14.0 + SIDE / 2.0, rect.center().y);
                crate::project_logo::paint_logo(ui, egui::Rect::from_center_size(center, egui::Vec2::splat(SIDE)), logo, title);
            }
            SIDE + 8.0
        }
        None => 0.0,
    };
    let job = elided_text_job(
        title.to_owned(),
        egui::FontId::proportional(16.0),
        color,
        (rect.width() - 28.0 - badge_width - icon_width - trailing_width).max(1.0),
        1,
    );
    let galley = ui.painter().layout_job(job);
    let text_pos = egui::pos2(rect.left() + NAVIGATION_TEXT_PADDING + icon_width,
        rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(text_pos, galley, color);
    let mut right = rect.right() - 14.0 - trailing_width;
    for (text, size, color) in badges.into_iter().rev() {
        let center = egui::pos2(right - size.x / 2.0, rect.center().y);
        let pill = egui::Rect::from_center_size(center, size);
        ui.painter().rect_filled(pill, 11, pill_fill(color));
        ui.painter().galley(center - text.mesh_bounds.center().to_vec2(), text, Color32::WHITE);
        right -= size.x + 6.0;
    }
    if let Some((angle, color, _)) = activity {
        paint_gear(ui, egui::pos2(right - BADGE_MIN_WIDTH / 2.0, rect.center().y),
            18.0, color, angle);
    } else if let Some((icon, color, _)) = status_icon {
        ui.painter().text(
            egui::pos2(right - BADGE_MIN_WIDTH / 2.0, rect.center().y),
            egui::Align2::CENTER_CENTER,
            icon,
            egui::FontId::proportional(20.0),
            color,
        );
    }
    action_tooltip(ui, response, None).on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn paint_gear(ui: &egui::Ui, center: egui::Pos2, size: f32, color: Color32, angle: f32) {
    let gear = ui.painter().layout_no_wrap(
        egui_phosphor::regular::GEAR_SIX.into(), egui::FontId::proportional(size), color,
    );
    let offset = egui::emath::Rot2::from_angle(angle) * gear.mesh_bounds.center().to_vec2();
    ui.painter().add(egui::epaint::TextShape::new(center - offset, gear, color).with_angle(angle));
}

/// Flat full-width session choice, with a wrapping title and a separate status.
#[cfg(test)]
pub fn session_choice(
    ui: &mut egui::Ui,
    title: &str,
    status: Option<(&str, Color32)>,
    selected: bool,
) -> egui::Response {
    let padding = 10.0;
    let width = ui.available_width();
    let pill = status.map(|(text, color)| {
        let galley =
            ui.painter()
                .layout_no_wrap(text.to_string(), egui::FontId::proportional(11.5), Color32::WHITE);
        let size = galley.size() + egui::vec2(32.0, 8.0);
        (galley, size, color, labeled_status_icon(text, color))
    });
    let title_width =
        (width - 2.0 * padding - pill.as_ref().map_or(0.0, |(_, size, _, _)| size.x + 12.0)).max(1.0);
    let galley = ui.painter().layout(
        title.to_string(),
        egui::TextStyle::Body.resolve(ui.style()),
        ui.visuals().text_color(),
        title_width,
    );
    let content_height = galley
        .size()
        .y
        .max(pill.as_ref().map_or(0.0, |(_, size, _, _)| size.y));
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, (content_height + 2.0 * padding).max(36.0)),
        egui::Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            status.map_or_else(
                || title.to_string(),
                |(text, _)| format!("{title} · {text}"),
            ),
        )
    });
    if selected || response.hovered() || response.has_focus() {
        let color = if selected {
            ui.visuals().selection.bg_fill
        } else {
            ui.visuals().widgets.hovered.bg_fill
        };
        ui.painter().rect_filled(rect, 4, color);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            4,
            egui::Stroke::new(1.0_f32, crate::app::BLUE),
            egui::StrokeKind::Inside,
        );
    }
    let title_lines = galley.rows.len();
    let ink = galley.mesh_bounds;
    let title_y = if title_lines == 1 && ink.is_positive() {
        rect.center().y - ink.center().y
    } else {
        rect.top() + padding
    };
    let title_rect =
        egui::Rect::from_min_size(egui::pos2(rect.left() + padding, title_y), galley.size());
    ui.painter()
        .galley(title_rect.min, galley, ui.visuals().text_color());
    let _pill_rect = pill.map(|(galley, size, color, glyph)| {
        let pill_rect = egui::Rect::from_min_size(
            egui::pos2(rect.right() - padding - size.x, if title_lines == 1 {
                rect.center().y - size.y / 2.0
            } else {
                rect.top() + padding
            }),
            size,
        );
        ui.painter().rect_filled(
            pill_rect,
            (size.y / 2.0).round() as u8,
            pill_fill(color),
        );
        paint_status_contents(ui.painter(), pill_rect, 24.0, galley, Some((14.0, color, 0.0, glyph)));
        pill_rect
    });
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            egui::Id::new(("test-session-choice", title)),
            (rect, title_rect, _pill_rect, title_lines),
        )
    });
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(crate) fn opencode_activity_toggle(ui: &mut egui::Ui, selected: bool) -> egui::Response {
    let response = ui.add(
        egui::Button::new(())
            .min_size(egui::Vec2::splat(ICON_BUTTON_SIZE))
            .selected(selected),
    );
    if ui.is_rect_visible(response.rect) {
        paint_opencode_mark(ui, response.rect.center());
    }
    response.widget_info(|| egui::WidgetInfo::selected(
        egui::WidgetType::Button, response.enabled(), selected, crate::tr!("OpenCode-Aktivität"),
    ));
    response
        .on_hover_text(format!("{}\n{}", crate::tr!("OpenCode-Aktivität"),
            crate::tr!("Aktuellen Session-Text in den Kacheln anzeigen")))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn icon_button(ui: &mut egui::Ui, icon: &str, label: &str, blocked: Option<&str>) -> egui::Response {
    icon_button_impl(ui, icon, label, blocked, false, None)
}

pub(crate) fn status_icon_button(
    ui: &mut egui::Ui, icon: &str, label: &str, blocked: Option<&str>, color: Option<Color32>,
) -> egui::Response {
    icon_button_impl(ui, icon, label, blocked, false, color)
}

pub(crate) fn primary_action_fill() -> Color32 {
    crate::app::BLUE.gamma_multiply(0.7)
}

pub(crate) fn primary_action_hover_fill() -> Color32 {
    crate::app::BLUE.gamma_multiply(0.8)
}

/// Use the same neutral button surface as the adjacent project picker.
pub(crate) fn project_menu_button(ui: &mut egui::Ui) -> egui::Response {
    let response = ui.add(egui::Button::new(()).min_size(RAIL_BUTTON_SIZE));
    paint_centered_icon(ui, response.rect.center(), egui_phosphor::regular::DOTS_THREE_VERTICAL,
        20.0, ui.style().interact(&response).text_color());
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(crate) fn navigation_action_button(ui: &mut egui::Ui, icon: &str, label: &str, blocked: Option<&str>, rail: bool) -> egui::Response {
    let response = accent_button(ui, egui::Button::new(()).min_size(
        if rail { RAIL_BUTTON_SIZE } else { NAVIGATION_ACTION_SIZE }), blocked, primary_action_fill());
    paint_centered_icon(ui, response.rect.center(), icon, 20.0, ui.style().interact(&response).text_color());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label));
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(egui::Id::new(("test-navigation-action", label)), response.rect)
    });
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(label)
}

pub fn flat_icon_button(ui: &mut egui::Ui, icon: &str, label: &str, blocked: Option<&str>) -> egui::Response {
    icon_button_impl(ui, icon, label, blocked, true, None)
}

fn icon_button_impl(ui: &mut egui::Ui, icon: &str, label: &str, blocked: Option<&str>, flat: bool, color: Option<Color32>) -> egui::Response {
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(6.0, 6.0);
            if flat {
                ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            }
            action_widget(ui, |ui: &mut egui::Ui| {
                let response = ui.add(egui::Button::new(()).min_size(egui::Vec2::splat(ICON_BUTTON_SIZE)));
                if ui.is_rect_visible(response.rect) {
                    let color = color.unwrap_or_else(|| ui.style().interact(&response).text_color());
                    paint_centered_icon(ui, response.rect.center(), icon, 20.0, color);
                }
                response
            }, blocked)
        })
        .inner;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label));
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(egui::Id::new(("test-icon-button", label)), response.rect)
    });
    response.on_hover_text(label)
}

/// Paint on the dialog's layer without affecting its size or position.
pub fn dialog_loading_overlay(dialog: &egui::Response, corner_radius: egui::CornerRadius) {
    #[cfg(test)]
    dialog.ctx.data_mut(|data| data.insert_temp(egui::Id::new("test-dialog-loading-overlay"), dialog.rect));
    paint_loading_overlay(&dialog.ctx, dialog.id, dialog.layer_id, dialog.rect, corner_radius);
}

/// Block the window without opening a visible intermediate dialog.
pub(crate) fn window_loading_overlay(ctx: &egui::Context, id: egui::Id, reason: &str) {
    let response = egui::Modal::new(id)
        .frame(egui::Frame::NONE)
        .backdrop_color(Color32::TRANSPARENT)
        .show(ctx, |_| ());
    // Paint independently of Area's initial invisible sizing pass.
    paint_loading_overlay(ctx, id, response.response.layer_id, ctx.content_rect(), egui::CornerRadius::ZERO);
    response.backdrop_response.on_hover_text(reason);
}

fn paint_loading_overlay(
    ctx: &egui::Context,
    id: egui::Id,
    layer_id: egui::LayerId,
    rect: egui::Rect,
    corner_radius: egui::CornerRadius,
) {
    const SPINNER_SIZE: f32 = 32.0;
    let mut ui = egui::Ui::new(
        ctx.clone(),
        id.with("loading-overlay"),
        egui::UiBuilder::new().layer_id(layer_id).max_rect(rect),
    );
    ui.painter().rect_filled(rect, corner_radius, DIALOG_LOADING_SCRIM);
    let spinner = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(SPINNER_SIZE));
    ui.put(spinner, egui::Spinner::new().size(SPINNER_SIZE));
}

pub fn dialog_content_size(viewport: egui::Vec2) -> egui::Vec2 {
    wide_dialog_content_size(viewport).min(egui::vec2(780.0, f32::INFINITY))
}

pub fn wide_dialog_content_size(viewport: egui::Vec2) -> egui::Vec2 {
    (viewport - egui::Vec2::splat(2.0 * (DIALOG_OUTER_GAP + DIALOG_PADDING as f32)))
        .max(egui::vec2(80.0, 80.0))
}

pub fn section_heading(ui: &mut egui::Ui, title: &str) -> egui::Response {
    ui.label(RichText::new(title).size(20.0).strong())
}

/// Center a single empty-list message in the content area below the toolbar.
pub fn list_empty_state(ui: &mut egui::Ui, icon: &str, message: &str) {
    list_empty_state_with_hint(ui, icon, message, None);
}

pub fn list_empty_state_with_hint(ui: &mut egui::Ui, icon: &str, message: &str, hint: Option<&str>) {
    let bounds = ui.available_rect_before_wrap();
    if !bounds.is_positive() || !bounds.is_finite() {
        return;
    }
    ui.allocate_rect(bounds, egui::Sense::hover());
    let color = crate::app::MUTED;
    let glyph = ui.painter().layout_no_wrap(icon.to_owned(), egui::FontId::proportional(32.0), color);
    let text = ui.painter().layout(
        message.to_owned(), egui::TextStyle::Body.resolve(ui.style()), color, bounds.width(),
    );
    let gap = 8.0;
    let hint = hint.map(|hint| egui::WidgetText::from(RichText::new(hint).strong()).into_galley(
        ui, Some(egui::TextWrapMode::Wrap), bounds.width(), egui::TextStyle::Body,
    ));
    let hint_height = hint.as_ref().map_or(0.0, |hint| gap + hint.size().y);
    let top = bounds.center().y - (glyph.size().y + gap + text.size().y + hint_height) / 2.0;
    let icon_pos = egui::pos2(bounds.center().x - glyph.size().x / 2.0, top);
    let label_rect = egui::Rect::from_min_size(
        egui::pos2(bounds.center().x - text.size().x / 2.0, top + glyph.size().y + gap),
        text.size(),
    );
    ui.painter().with_clip_rect(bounds).galley(icon_pos, glyph, color);
    let _label = ui.put(label_rect, egui::Label::new(text).selectable(false));
    if let Some(hint) = hint {
        let rect = egui::Rect::from_min_size(
            egui::pos2(bounds.center().x - hint.size().x / 2.0, label_rect.bottom() + gap),
            hint.size(),
        );
        ui.put(rect, egui::Label::new(hint).selectable(false));
    }
    #[cfg(test)]
    ui.ctx().data_mut(|d| d.insert_temp(
        egui::Id::new("test-list-empty-state"),
        (bounds, egui::Rect::from_min_max(egui::pos2(_label.rect.left(), top), _label.rect.right_bottom())),
    ));
}

pub const SETTINGS_FOOTER_TOP_GAP: f32 = 12.0;
const SETTINGS_FOOTER_ACTION_HEIGHT: f32 = 40.0;
pub const SETTINGS_FOOTER_HEIGHT: f32 = SETTINGS_FOOTER_TOP_GAP + SETTINGS_FOOTER_ACTION_HEIGHT;
pub const SETTINGS_FIELD_GAP: f32 = 8.0;

/// Keep the label and its input together; separate this field from the next one.
pub fn settings_field<R>(ui: &mut egui::Ui, label: &str, input: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.label(label);
    let result = input(ui);
    ui.add_space(SETTINGS_FIELD_GAP);
    result
}

pub fn settings_body_height(ui: &egui::Ui, bottom: f32) -> f32 {
    (bottom - ui.cursor().top() - SETTINGS_FOOTER_HEIGHT - 12.0).max(0.0)
}

pub fn settings_footer<R>(ui: &mut egui::Ui, bottom: f32, draw: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let gap = bottom - ui.cursor().top() - SETTINGS_FOOTER_HEIGHT - ui.spacing().item_spacing.y;
    if gap > 0.0 {
        ui.add_space(gap);
    }
    dialog_footer(ui, draw)
}

/// Draw a right-aligned action row without filling unused vertical space.
pub fn dialog_footer<R>(ui: &mut egui::Ui, draw: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.add_space(SETTINGS_FOOTER_TOP_GAP);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), SETTINGS_FOOTER_ACTION_HEIGHT),
        egui::Layout::right_to_left(egui::Align::Center),
        draw,
    ).inner
}

pub fn settings_save_button(ui: &mut egui::Ui, blocked: Option<&str>) -> egui::Response {
    let response = accent_button(
        ui, egui::Button::new(crate::tr!("Speichern")), blocked, crate::app::BLUE.gamma_multiply(0.7),
    );
    #[cfg(test)]
    ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-settings-save"), response.rect));
    response
}

pub fn dialog_header(ui: &mut egui::Ui, title: &str) -> egui::Response {
    dialog_header_with_logo(ui, title, None)
}

pub fn dialog_header_with_logo(ui: &mut egui::Ui, title: &str, project: Option<&factory_core::Project>) -> egui::Response {
    content_header_impl(ui, title, [], None, None, false, true, project, 0).0.expect("dialog close button")
}

const HEADER_LOGO_SIZE: f32 = 28.0;

// Let the available width, not a line break in an intent title, decide where to elide.
pub(crate) fn single_line_title(title: &str) -> String {
    if title.contains(['\n', '\r']) {
        title.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        title.to_owned()
    }
}

/// Header actions are ordered from the right edge (or close button) toward the title.
/// A status pill and its optional compact action sit to the left of those actions.
pub fn content_header<const N: usize>(
    ui: &mut egui::Ui, title: &str, actions: [(&str, &str); N],
    status: Option<(&str, Color32)>, pill_action: Option<(&str, &str, Option<&str>)>,
    single_line: bool, with_close: bool,
) -> (Option<egui::Response>, [egui::Response; N], Option<egui::Response>) {
    content_header_impl(ui, title, actions.map(|(glyph, label)| (glyph, label, None)), status, pill_action, single_line, with_close, None, 0)
}

pub fn intent_content_header<const N: usize>(
    ui: &mut egui::Ui, title: &str, actions: [(&str, &str, Option<&str>); N],
    status: Option<(&str, Color32)>, pill_action: Option<(&str, &str, Option<&str>)>,
) -> ([egui::Response; N], Option<egui::Response>) {
    let (_, actions, accept) = content_header_impl(ui, title, actions, status, pill_action, true, false, None, 0);
    (actions, accept)
}

/// Keep navigation immediately after the status, ahead of the optional
/// acceptance action, while sharing title elision and compact header geometry.
pub fn intent_history_content_header<const N: usize>(
    ui: &mut egui::Ui, title: &str, actions: [(&str, &str, Option<&str>); N],
    status: Option<(&str, Color32)>, pill_action: Option<(&str, &str, Option<&str>)>,
) -> ([egui::Response; N], Option<egui::Response>) {
    let (_, actions, accept) = content_header_impl(ui, title, actions, status, pill_action, true, false, None, 2.min(N));
    (actions, accept)
}

pub fn session_content_header<const N: usize>(
    ui: &mut egui::Ui, title: &str, actions: [(&str, &str, Option<&str>); N], status: Option<(&str, Color32)>,
) -> [egui::Response; N] {
    content_header_impl(ui, title, actions, status, None, true, false, None, 0).1
}

fn content_header_impl<const N: usize>(
    ui: &mut egui::Ui, title: &str, actions: [(&str, &str, Option<&str>); N],
    status: Option<(&str, Color32)>, pill_action: Option<(&str, &str, Option<&str>)>,
    single_line: bool, with_close: bool, logo: Option<&factory_core::Project>, adjacent_actions: usize,
) -> (Option<egui::Response>, [egui::Response; N], Option<egui::Response>) {
    let width = ui.available_width();
    let logo_width = logo.as_ref().map_or(0.0, |_| HEADER_LOGO_SIZE + 8.0);
    let control_step = ICON_BUTTON_SIZE + ui.spacing().item_spacing.x;
    let close_slot = usize::from(with_close);
    let controls_width = (N + close_slot) as f32 * control_step;
    let pill_action_width = pill_action.map_or(0.0, |_| ICON_BUTTON_SIZE + ui.spacing().item_spacing.x);
    let available = (width - logo_width - controls_width - pill_action_width).max(1.0);
    let status = status.map(|(text, color)| {
        (text, color, compact_status_galley(ui, text, available * 0.45))
    });
    let status_width = status.as_ref().map_or(0.0, |(_, _, galley)| {
        compact_status_size(galley).x + 10.0
    });
    let title_width = (available - status_width).max(1.0);
    let galley = if single_line {
        ui.painter().layout_job(elided_text_job(single_line_title(title), egui::FontId::proportional(PAGE_TITLE_FONT_SIZE),
            ui.visuals().text_color(), title_width, 1))
    } else { egui::WidgetText::from(RichText::new(title).heading().strong()).into_galley(
        ui, Some(egui::TextWrapMode::Wrap), title_width, egui::TextStyle::Heading,
    ) };
    // The visible X ends at the content edge, not at the center of an
    // inset button. Keep the larger click target independently of the glyph.
    let icon = ui.painter().layout_no_wrap(
        egui_phosphor::regular::X.into(),
        egui::FontId::proportional(20.0),
        Color32::PLACEHOLDER,
    );
    let icon_half = icon.mesh_bounds.size() / 2.0;
    // Align to the body of the first title line. Descenders (g, j, …)
    // shouldn't pull the X down.
    let line_center = galley.rows.first().map_or(0.0, |line| {
        let ink = line.visuals.mesh_bounds;
        if !ink.is_positive() {
            return line.rect().center().y;
        }
        let baseline = line.glyphs.iter().find(|glyph| !glyph.chr.is_whitespace())
            .map_or(ink.bottom(), |glyph| glyph.pos.y.clamp(ink.top(), ink.bottom()));
        line.pos.y + (ink.top() + baseline) / 2.0
    });
    let title_y = if with_close { icon_half.y - line_center }
        else { (30.0 - galley.size().y).max(0.0) / 2.0 };
    let min_height = if with_close { 30.0 } else { ICON_BUTTON_SIZE };
    let height = min_height.max(title_y + galley.size().y);
    let (id, row) = ui.allocate_space(egui::vec2(width, height));
    let icon_center = row.right_top() + egui::vec2(-icon_half.x, icon_half.y);
    let close_rect = egui::Rect::from_center_size(
        icon_center,
        egui::Vec2::splat(ICON_BUTTON_SIZE),
    );
    let title_pos = row.left_top() + egui::vec2(logo_width, if with_close { title_y } else { (height - galley.size().y) / 2.0 });
    if let Some(logo) = logo {
        // Center the logo on the title's visual axis without reserving vertical
        // space in the row; the top of the image can use the dialog padding.
        let top = title_pos.y + line_center - HEADER_LOGO_SIZE / 2.0;
        crate::project_logo::paint_tile(ui,
            egui::Rect::from_min_size(egui::pos2(row.left(), top), egui::Vec2::splat(HEADER_LOGO_SIZE)), Some(logo));
    }
    let title_rect = egui::Rect::from_min_size(title_pos, galley.size());
    ui.interact(title_rect, id.with("title"), egui::Sense::hover())
        .on_hover_text(title)
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), title));
    if let Some((text, color, galley)) = status {
        let pill_size = compact_status_size(&galley);
        let origin = egui::pos2(row.right() - controls_width - pill_action_width - pill_size.x,
            title_rect.center().y - pill_size.y / 2.0);
        // The tab header is a horizontal control row. Don't inherit its height for the pill.
        let mut pill = ui.new_child(egui::UiBuilder::new().id_salt("title-status")
            .layout(egui::Layout::top_down(egui::Align::LEFT))
            .max_rect(egui::Rect::from_min_size(origin, pill_size)));
        let _response = show_compact_status_pill(&mut pill, text, color, galley);
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new("test-intent-title-pill"), _response.rect));
    }
    #[cfg(test)]
    if single_line {
        ui.data_mut(|data| data.insert_temp(egui::Id::new("test-intent-title"), title_rect));
    }

    ui.painter().galley(title_pos, galley, ui.visuals().text_color());
    let close = with_close.then(|| {
        let response = ui.interact(close_rect, id.with("close"), egui::Sense::click());
        let label = crate::tr!("Dialog schließen · Entwürfe behalten");
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(close_rect, 4, HOVER_FILL);
        }
        let color = ui.style().interact(&response).text_color();
        let icon_pos = icon_center - icon.mesh_bounds.center().to_vec2();
        ui.painter().galley(icon_pos, icon, color);
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("test-dialog-close-rect"), response.rect));
        action_tooltip(ui, response, None).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(label)
    });
    let extra = std::array::from_fn(|index| {
        let (glyph, label, blocked) = actions[index];
        let rect = if with_close {
            close_rect.translate(egui::vec2(-((index + 1) as f32) * control_step, 0.0))
        } else {
            let shift=if index>=N-adjacent_actions {pill_action_width}else{0.0};
            let center = egui::pos2(row.right() - ICON_BUTTON_SIZE / 2.0 - index as f32 * control_step-shift, row.center().y);
            egui::Rect::from_center_size(center, egui::Vec2::splat(ICON_BUTTON_SIZE))
        };
        let response = if blocked.is_none() {
            ui.interact(rect, id.with(("header-action", index)), egui::Sense::click())
        } else {
            let action_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).disabled());
            action_ui.interact(rect, id.with(("header-action", index)), egui::Sense::click())
        };
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label));
        if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect, 4, HOVER_FILL);
        }
        let icon = ui.painter().layout_no_wrap(glyph.into(), egui::FontId::proportional(20.0), Color32::PLACEHOLDER);
        ui.painter().galley(rect.center() - icon.mesh_bounds.center().to_vec2(), icon, ui.style().interact(&response).text_color());
        if response.enabled() {
            response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(label)
        } else {
            action_tooltip(ui, response, blocked)
        }
    });
    let pill_action = pill_action.map(|(glyph, label, blocked)| {
        let origin = egui::pos2(row.right() - controls_width + adjacent_actions as f32*control_step - ICON_BUTTON_SIZE,
            row.center().y - ICON_BUTTON_SIZE / 2.0);
        let mut action_ui = ui.new_child(egui::UiBuilder::new().id_salt("title-pill-action")
            .layout(egui::Layout::top_down(egui::Align::LEFT))
            .max_rect(egui::Rect::from_min_size(origin, egui::Vec2::splat(ICON_BUTTON_SIZE))));
        flat_icon_button(&mut action_ui, glyph, label, blocked)
    });
    (close, extra, pill_action)
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_button_centers_the_visible_plus() {
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        let icon = egui_phosphor::regular::PLUS;
        let rect = std::cell::Cell::new(egui::Rect::NOTHING);
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                rect.set(super::icon_button(ui, icon, "New chat", None).rect);
            });
        });
        let glyph = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == icon => Some(text),
            _ => None,
        }).expect("visible plus glyph");
        let ink = glyph.galley.mesh_bounds.translate(glyph.pos.to_vec2());
        assert!(ink.center().distance(rect.get().center()) < 0.01);
    }

    #[test]
    fn content_header_keeps_optional_close_and_explains_inherited_blockers() {
        for (with_close, probe_close) in [(true, true), (true, false), (false, false)] {
            let ctx = egui::Context::default();
            let reason = super::saving(true).unwrap();
            let target = std::cell::Cell::new(egui::Rect::NOTHING);
            let draw = |events| ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 480.0))),
                events,
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    super::action_scope(ui, Some(reason), |ui| {
                        let (close, [switch], _) = super::content_header(ui, "OpenCode",
                            [(egui_phosphor::regular::BROWSERS, "Switch view")], None, None, true, with_close);
                        assert_eq!(close.is_some(), with_close);
                        assert!(!switch.enabled());
                        assert!(close.as_ref().is_none_or(|button| !button.enabled()));
                        target.set(if probe_close { close.unwrap().rect } else { switch.rect });
                    });
                });
            });
            let _ = draw(vec![]);
            crate::tests::assert_hover_tooltip(&ctx, target.get().center(), reason, draw);
        }
    }

    #[test]
    fn disabled_buttons_explain_local_and_inherited_blockers_without_activating() {
        use egui::{Event, PointerButton};
        use crate::i18n::{set_language, Language};

        fn contains_text(shape: &egui::epaint::Shape, expected: &str) -> bool {
            match shape {
                egui::epaint::Shape::Text(text) => text.galley.job.text == expected,
                egui::epaint::Shape::Vec(shapes) => shapes.iter().any(|s| contains_text(s, expected)),
                _ => false,
            }
        }

        for (language, offline, saving) in [
            (Language::German, "Keine Verbindung zum Server.", "Änderungen werden gerade gespeichert."),
            (Language::English, "No connection to the server.", "Changes are being saved."),
        ] {
            set_language(language);
            for (local, inherited, expected) in [
                (true, false, offline),
                (true, true, saving),
                (false, false, "Test action"),
            ] {
                let ctx = egui::Context::default();
                ctx.style_mut(|style| style.interaction.tooltip_delay = 0.0);
                let mut activated = false;
                let mut draw = |ctx: &egui::Context| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        super::action_scope(ui, super::saving(inherited), |ui| {
                            let button = super::icon_button(ui, egui_phosphor::regular::CHECK,
                                "Test action", super::offline(!local));
                            assert_eq!(button.enabled(), !local && !inherited);
                            activated |= button.clicked();
                        });
                    });
                };
                // Lay out the control, then hover and finally click it.
                let _ = ctx.run(egui::RawInput { time: Some(0.0), ..Default::default() }, &mut draw);
                let pointer = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-icon-button", "Test action"))).unwrap()).center();
                let mut shapes = vec![];
                for frame in 1..8 {
                    shapes = ctx.run(egui::RawInput { time: Some(f64::from(frame)),
                        events: vec![Event::PointerMoved(pointer)], ..Default::default() }, &mut draw).shapes;
                }
                let has_text = |text| shapes.iter().any(|s| contains_text(&s.shape, text));
                assert!(has_text(expected), "missing tooltip: {expected}");
                assert_eq!(has_text("Test action"), !local && !inherited);
                for (time, pressed) in [(8.0, true), (8.05, false)] {
                    let _ = ctx.run(egui::RawInput { time: Some(time), events: vec![Event::PointerButton {
                        pos: pointer, button: PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
                    }], ..Default::default() }, &mut draw);
                }
                assert_eq!(activated, !local && !inherited);
            }
        }
    }

    #[test]
    fn list_entry_type_icon_precedes_the_reference_or_title() {
        use egui_phosphor::regular::{BRAIN, EYE, QUESTION, TARGET, TERMINAL_WINDOW};
        let ctx = egui::Context::default();
        for (kind, icon, reference) in [
            (super::ListEntryKind::Intent, TARGET, "YOLO-25"),
            (super::ListEntryKind::Question, QUESTION, "YOLO-25"),
            (super::ListEntryKind::Session, TERMINAL_WINDOW, ""),
            (super::ListEntryKind::Memorizer, BRAIN, ""),
            (super::ListEntryKind::Supervisor, EYE, ""),
        ] {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    super::ticket_title(ui, kind, reference, "Beispiel", egui::FontId::proportional(16.0), 300.0);
                });
            });
            let position = |label: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == label => Some(text.pos.x),
                _ => None,
            }).unwrap();
            assert!(position(icon) < position("Beispiel"));
            if !reference.is_empty() {
                assert!(position(icon) < position(reference));
                assert!(position(reference) < position("Beispiel"));
            }
        }
    }

    #[test]
    fn settings_footer_leaves_clearance_below_the_content_divider() {
        let ctx = egui::Context::default();
        let mut geometry = None;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let bottom = ui.cursor().top() + 320.0;
                ui.allocate_space(egui::vec2(ui.available_width(), super::settings_body_height(ui, bottom)));
                let divider = ui.cursor().top();
                super::settings_footer(ui, bottom, |ui| {
                    let button = super::settings_save_button(ui, None);
                    geometry = Some((divider, button.rect, bottom));
                });
            });
        });
        let (divider, button, bottom) = geometry.unwrap();
        assert!(button.top() - divider >= super::SETTINGS_FOOTER_TOP_GAP);
        assert!(button.bottom() <= bottom);
    }

    #[test]
    fn primary_buttons_hover_blue_while_other_controls_keep_neutral_hover() {
        let app=crate::tests::fixture();
        let ctx=app.backend.context().clone();
        let draw=|events| {
            let mut rects=vec![];
            let output=ctx.run(egui::RawInput {
                screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(820.0,560.0))),
                events,..Default::default()
            },|ctx| {
                egui::CentralPanel::default().show(ctx,|ui| {
                    rects.push(ui.button("Anzeigen").rect);
                    rects.push(super::accent_button(ui,egui::Button::new("Einreihen"),None,super::primary_action_fill()).rect);
                    rects.push(ui.add_enabled(false,egui::Button::new("Deaktiviert")).rect);
                    rects.push(egui::ComboBox::from_id_salt("cursor-dropdown")
                        .selected_text("Auswahl").show_ui(ui,|ui|{ui.label("Option");}).response
                        .on_hover_cursor(egui::CursorIcon::PointingHand).rect);
                    rects.push(super::accent_button(ui,egui::Button::new("Löschen"),None,crate::app::RED.gamma_multiply(0.7)).rect);
                    ui.separator();
                    ui.horizontal(|ui| {ui.label("Links");ui.separator();ui.label("Rechts");});
                });
            });
            (output,rects)
        };
        let (_,rects)=draw(vec![]);
        for index in [0,1,3,4] {
            let _=draw(vec![egui::Event::PointerMoved(rects[index].center())]);
            let (output,_)=draw(vec![]);
            assert_eq!(output.platform_output.cursor_icon,egui::CursorIcon::PointingHand,"Control {index}");
            for (button_index,rect) in rects.iter().enumerate() {
                let painted=output.shapes.iter().find_map(|shape|match &shape.shape {
                    egui::epaint::Shape::Rect(r) if r.rect==*rect=>Some(r),
                    _=>None,
                }).unwrap();
                assert_eq!(painted.stroke.width,0.0,"Buttons must not have a border");
                if button_index==1 {
                    assert_eq!(painted.fill, if index==1 {super::primary_action_hover_fill()} else {super::primary_action_fill()});
                } else if button_index==index {
                    assert_eq!(painted.fill,super::HOVER_FILL);
                }
            }
            let lines:Vec<_>=output.shapes.iter().filter_map(|shape|match &shape.shape {
                egui::epaint::Shape::LineSegment{stroke,..}=>Some(stroke.color),
                _=>None,
            }).collect();
            assert!(lines.len()>=2);
            assert!(lines.iter().all(|color|*color==super::SEPARATOR_COLOR));
        }
    }


    #[test]
    fn tab_label_and_leading_icon_share_the_available_space() {
        let app=crate::tests::fixture();
        let ctx=app.backend.context().clone();
        let mut layouts=vec![];
        let _=ctx.run(egui::RawInput::default(),|ctx| {
            egui::CentralPanel::default().show(ctx,|ui| {
                for closable in [false,true] {
                    let (response,_)=super::tab_with_icon(ui,Some(egui_phosphor::regular::FACTORY),
                        "Factory",false,220.0,closable);
                    layouts.push((closable,ctx.data_mut(|d|d.get_temp::<(f32,f32,egui::Rect)>(
                        response.id.with("test-tab-alignment"),
                    )).unwrap()));
                }
            });
        });
        for (closable,(left,right,rect)) in layouts {
            let expected=rect.center().x + super::TAB_ICON_SPACE / 2.0 - if closable {16.0}else{0.0};
            assert!(((left+right)/2.0-expected).abs()<0.1);
        }
    }

    #[test]
    fn tab_close_is_centered_and_preserves_whole_tab_hover() {
        let app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let draw = |events| {
            let mut geometry = None;
            let mut clicks = (false, false);
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO, egui::vec2(820.0, 560.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let (response, close) = super::tab(ui, "Langer Sessiontitel", false, 220.0, true);
                        clicks = (response.clicked(), close);
                        geometry = ctx.data_mut(|d| d.get_temp::<(
                            egui::Rect, egui::Pos2, egui::Pos2, egui::Rect, bool,
                        )>(response.id.with("test-tab-content")));
                    });
                },
            );
            (output, geometry.unwrap(), clicks)
        };
        let (_, (tab, title_center, icon_center, close_rect, _), _) = draw(vec![]);
        assert!((title_center.y - icon_center.y).abs() < 0.1);
        assert!((icon_center.y - tab.center().y).abs() < 0.1);
        assert!(tab.contains_rect(close_rect), "Close target must not expand below the tab");
        for pos in [title_center, close_rect.center()] {
            let _ = draw(vec![egui::Event::PointerMoved(pos)]);
            let (output, (_, _, _, _, hovered), _) = draw(vec![]);
            assert!(hovered);
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::epaint::Shape::Rect(r)
                    if r.rect == tab && r.fill == egui::Color32::from_rgb(54, 65, 81)
            )), "The tab hover background must remain visible over its close icon");
        }
        let pos = close_rect.center();
        let (_, _, (activated, closed)) = draw(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {pos,button:egui::PointerButton::Primary,pressed:true,modifiers:egui::Modifiers::NONE},
            egui::Event::PointerButton {pos,button:egui::PointerButton::Primary,pressed:false,modifiers:egui::Modifiers::NONE},
        ]);
        assert!(closed);
        assert!(!activated, "Closing must not also activate the tab");
    }

    #[test]
    fn read_only_prompt_is_selectable_copyable_and_unchanged_by_edit_events() {
        let ctx = egui::Context::default();
        let source = "Gespeicherter Prompt\nGrüße 界";
        let draw = |events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let prompt = super::task_prompt_read_only(ui, source, 3);
                        prompt.request_focus();
                    });
                },
            )
        };
        let _ = draw(vec![]);
        let modifiers = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let _ = draw(vec![egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
        let output = draw(vec![egui::Event::Copy]);
        assert!(output
            .platform_output
            .commands
            .iter()
            .any(|command| matches!(command,egui::OutputCommand::CopyText(text) if text==source)));
        let output = draw(vec![
            egui::Event::Text("Nicht übernehmen".into()),
            egui::Event::Paste("Auch nicht übernehmen".into()),
        ]);
        fn has_original(shape: &egui::epaint::Shape, source: &str) -> bool {
            match shape {
                egui::epaint::Shape::Text(t) => t.galley.job.text == source,
                egui::epaint::Shape::Vec(shapes) => shapes.iter().any(|s| has_original(s, source)),
                _ => false,
            }
        }
        assert!(output.shapes.iter().any(|s| has_original(&s.shape, source)));
    }

    #[test]
    fn prompt_history_preserves_select_all_copy_and_replacement() {
        for history in [&[][..], &["Earlier prompt"][..]] {
            let ctx=egui::Context::default();
            let source="First line\nGrüße 界";
            let mut text=source.to_owned();
            let draw=|text:&mut String,events|{
                let mut id=egui::Id::NULL;
                let output=ctx.run(egui::RawInput {events,..Default::default()},|ctx|{
                    egui::CentralPanel::default().show(ctx,|ui|{
                        let (response,_)=super::task_prompt_with_history(ui,text,3,history);
                        id=response.id;
                        response.request_focus();
                    });
                });
                (id,output)
            };
            draw(&mut text,vec![]);
            let (id,_)=draw(&mut text,vec![egui::Event::Key {
                key:egui::Key::A,physical_key:None,pressed:true,repeat:false,
                modifiers:egui::Modifiers {ctrl:true,command:true,..Default::default()},
            }]);
            let range=egui::TextEdit::load_state(&ctx,id).unwrap().cursor.char_range().unwrap().as_sorted_char_range();
            assert_eq!(range,0..source.chars().count(),"Prompt history must not consume the select-all shortcut");
            let (_,output)=draw(&mut text,vec![egui::Event::Copy]);
            assert!(output.platform_output.commands.iter().any(|command|
                matches!(command,egui::OutputCommand::CopyText(value) if value==source)));
            draw(&mut text,vec![egui::Event::Text("Replacement".into())]);
            assert_eq!(text,"Replacement");
        }
    }

    #[test]
    fn elision_marks_character_line_and_measured_overflow_with_an_ellipsis() {
        assert_eq!(super::elide("Grüße界", 5), "Grüße…");
        assert_eq!(super::elide("Grüße", 5), "Grüße");
        assert_eq!(
            super::elide_first_line("Kurz\nVerborgene zweite Zeile", 100),
            "Kurz…"
        );
        assert_eq!(super::elide_first_line("Kurz", 100), "Kurz");
        let ctx = egui::Context::default();
        let source = "Ein langer Titel ohne stilles Abschneiden ".repeat(12);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for rows in [1, 2, 8] {
                    let galley = ui.painter().layout_job(super::elided_text_job(
                        source.clone(),
                        egui::FontId::proportional(16.0),
                        egui::Color32::WHITE,
                        100.0,
                        rows,
                    ));
                    assert!(galley.elided);
                    assert_eq!(galley.rows.len(), rows);
                    assert_eq!(galley.rows.last().unwrap().glyphs.last().unwrap().chr, '…');
                    assert_eq!(galley.job.text, source);
                }
            });
        });
        let file = factory_core::PromptFile::from_bytes(
            "lang.txt".into(),
            "Weitere Zeile\n".repeat(20).as_bytes(),
        )
        .unwrap();
        assert!(super::attachment_text(&file).unwrap().ends_with('…'));
    }

    use super::*;
    #[test]
    fn status_pills_use_the_same_opaque_light_fill_on_every_surface() {
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        for (color, rgb) in [
            (crate::app::GREEN, [59, 119, 102]),
            (crate::app::BLUE, [41, 90, 145]),
            (crate::app::PURPLE, [98, 92, 147]),
            (crate::app::AMBER, [127, 113, 79]),
            (crate::app::RED, [129, 80, 89]),
            (crate::app::MUTED, [95, 109, 127]),
        ] {
            let expected = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            assert_eq!(pill_fill(color), expected);
            for surface in [Color32::BLACK, FLOW_TASK_FILL, HOVER_FILL] {
                for variant in ["standard", "compact", "card", "picker", "badge", "header"] {
                    let output = ctx.run(egui::RawInput::default(), |ctx| {
                        egui::CentralPanel::default().frame(egui::Frame::new().fill(surface)).show(ctx, |ui| {
                            match variant {
                                "standard" => status_badge(ui, "Status".into(), color, false),
                                "compact" => { compact_status_pill(ui, "Status", color, 220.0); }
                                "card" => IntentCardPill::status(ui, "INT-1", "Status", color, None, 220.0).show(ui),
                                "picker" => { session_choice(ui, "Session", Some(("Status", color)), false); }
                                "badge" => crate::app::badge(ui, "Status", color),
                                "header" => { content_header(ui, "Session", [], Some(("Status", color)), None, true, false); }
                                _ => unreachable!(),
                            }
                        });
                    });
                    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                        egui::Shape::Rect(rect) if rect.fill == expected)),
                        "{variant}: {color:?} on {surface:?} must use the shared opaque fill");
                }
            }
        }
    }

    #[test]
    fn compact_status_pill_centers_visible_text_and_icons_in_header_and_sidebar() {
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        for (frame, (label, color, in_header)) in [
            ("Abgeschlossen", crate::app::GREEN, true),
            ("Completed", crate::app::GREEN, false),
            ("Implementieren", crate::app::BLUE, true),
            ("Implementieren", crate::app::BLUE, false),
        ].into_iter().enumerate() {
            let output = ctx.run(egui::RawInput { time: Some(frame as f64 * 0.3), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if in_header {
                        content_header(ui, "Session", [], Some((label, color)), None, true, false);
                    } else {
                        ui.horizontal_top(|ui| {
                            ui.small("Intent");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                compact_status_pill(ui, label, color, 150.0);
                            });
                        });
                    }
                });
            });
            let pill = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Rect(r) if r.fill == pill_fill(color) => Some(r.rect),
                _ => None,
            }).expect("status pill background");
            for glyphs in [label, status_icon(color)] {
                let ink = output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.job.text == glyphs => Some(t.visual_bounding_rect()),
                    _ => None,
                }).expect("painted status glyphs");
                assert!(pill.contains_rect(ink), "{glyphs} must be inside the pill");
                assert!((ink.center().y - pill.round_to_pixels(output.pixels_per_point).center().y).abs()
                    <= 0.51 / output.pixels_per_point,
                    "{glyphs} must be visually centered: {ink:?} in {pill:?}");
            }
        }
    }

    #[test]
    fn status_pill_icon_stays_on_the_label_axis_after_pixel_rounding() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let ctx = egui::Context::default();
            crate::app::configure_style(&ctx);
            for (frame, (label, color)) in [
                ("YOLO-269: Abgeschlossen", crate::app::GREEN),
                ("In Bearbeitung", crate::app::BLUE),
                ("Review", crate::app::BLUE),
                ("Wartet auf Rückfrage", crate::app::PURPLE),
                ("Wartet auf Runner", crate::app::AMBER),
                ("Fehlgeschlagen", crate::app::RED),
                ("Abgebrochen", crate::app::MUTED),
            ].into_iter().enumerate() {
                for variant in ["standard", "compact", "card", "picker"] {
                    let mut input = egui::RawInput { time: Some(frame as f64 * 0.31), ..Default::default() };
                    input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(scale);
                    let output = ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            ui.add_space(0.35);
                            match variant {
                                "standard" => crate::app::status_badge(ui, label, color),
                                "compact" => { compact_status_pill(ui, label, color, 220.0); }
                                "card" => IntentCardPill::status(ui, "", label, color,
                                    Some(gear_angle(ui, color == crate::app::BLUE)), 220.0).show(ui),
                                "picker" => { session_choice(ui, "Session", Some((label, color)), false); }
                                _ => unreachable!(),
                            }
                        });
                    });
                    let ppp = output.pixels_per_point;
                    assert_eq!(ppp, scale);
                    let mesh_bounds = |find: &dyn Fn(&egui::Shape) -> bool| {
                        let shape = output.shapes.iter().find(|clipped| find(&clipped.shape))
                            .unwrap_or_else(|| panic!("missing shape for {variant}: {label}"));
                        let primitives = ctx.tessellate(vec![shape.clone()], ppp);
                        let egui::epaint::Primitive::Mesh(mesh) = &primitives[0].primitive else {
                            panic!("expected a mesh for {variant}: {label}");
                        };
                        mesh.calc_bounds()
                    };
                    let fill = pill_fill(color);
                    let pill = mesh_bounds(&|s| matches!(s, egui::Shape::Rect(r) if r.fill == fill));
                    let displayed = if variant == "card" { flow_status_text(label) } else { label };
                    let text = mesh_bounds(&|s| matches!(s, egui::Shape::Text(t) if t.galley.text() == displayed));
                    for shape in &output.shapes {
                        if let egui::Shape::Text(t) = &shape.shape {
                            if t.galley.text() == displayed || t.galley.text() == status_icon(color) {
                                assert_eq!(t.fallback_color, Color32::WHITE);
                                for row in &t.galley.rows {
                                    assert!(row.visuals.mesh.vertices.iter().all(|v| v.color == Color32::WHITE),
                                        "{variant} ({label}): pill text and icon must be white");
                                }
                            }
                        }
                    }
                    assert!(pill.contains_rect(text));
                    if variant == "card" && color == crate::app::MUTED {
                        continue; // Neutral card pills deliberately have no icon.
                    }
                    let icon = mesh_bounds(&|s| matches!(s, egui::Shape::Text(t) if t.galley.text() == status_icon(color)));
                    assert!(pill.contains_rect(text) && pill.contains_rect(icon) && icon.right() < text.left());
                    assert!((text.center().y - pill.center().y).abs() * ppp <= 0.51,
                        "{variant} ({label}, {scale}×): label {text:?} off center in {pill:?}");
                    assert!((icon.center().y - text.center().y).abs() * ppp < 0.01,
                        "{variant} ({label}, {scale}×): icon {icon:?} off the label axis {text:?}");
                }
            }
        }
    }

    #[test]
    fn identity_token_count_and_action_pills_keep_white_contents_and_shared_fills() {
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        for color in [crate::app::GREEN, crate::app::BLUE, crate::app::PURPLE,
            crate::app::AMBER, crate::app::RED, crate::app::MUTED] {
            for variant in ["badge", "ticket", "token", "card-token", "count", "action"] {
                let output = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        match variant {
                            "badge" => crate::app::badge(ui, "Badge", color),
                            "ticket" => { ticket_pill(ui, "INT-1"); }
                            "token" => token_pill(ui, Some("1.234 Tks")),
                            "card-token" => IntentCardPill::tokens(ui, Some(1234)).unwrap().show(ui),
                            "count" => { navigation_row_content(ui, None, "", false, &[(7, color)],
                                None, None, LIST_ROW_HEIGHT, 0.0); }
                            "action" => { intent_card_pill_action(ui, ACCEPTANCE_ICON, "Accept", None); }
                            _ => unreachable!(),
                        }
                    });
                });
                let expected_fill = match variant {
                    "ticket" => Color32::from_rgb(42, 47, 56),
                    "card-token" | "token" => pill_fill(crate::app::MUTED),
                    "count" => pill_fill(color),
                    "action" => FLOW_ACTION_FILL,
                    _ => pill_fill(color),
                };
                assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                    egui::Shape::Rect(r) if r.fill == expected_fill)), "{variant}: background changed");
                let contents: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if !t.galley.text().is_empty() => Some(t),
                    _ => None,
                }).collect();
                assert!(!contents.is_empty(), "{variant}: missing contents");
                for text in contents {
                    for row in &text.galley.rows {
                        assert!(row.visuals.mesh.vertices.iter().all(|v| v.color == Color32::WHITE),
                            "{variant}: pill contents must be white");
                    }
                }
            }
        }
    }

    #[test]
    fn session_choices_wrap_titles_and_put_status_pills_at_the_top_right() {
        let ctx = egui::Context::default();
        let title="Können wir in der Konsole auch Mausbedienung ermöglichen und die vollständige Sessionbezeichnung mehrzeilig anzeigen?";
        for _ in 0..3 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(536.0, 500.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        session_choice(
                            ui,
                            title,
                            Some((crate::tr!("Fertig"), crate::app::GREEN)),
                            false,
                        );
                        session_choice(
                            ui,
                            "Kurz",
                            Some(("Braucht Antwort", crate::app::PURPLE)),
                            true,
                        );
                    });
                },
            );
        }
        let geometry = |title| {
            ctx.data_mut(|d| {
                d.get_temp::<(egui::Rect, egui::Rect, Option<egui::Rect>, usize)>(egui::Id::new((
                    "test-session-choice",
                    title,
                )))
            })
            .unwrap()
        };
        let (row, text, pill, lines) = geometry(title);
        let (short_row, _, _, _) = geometry("Kurz");
        let pill = pill.unwrap();
        assert_eq!(row.width(), short_row.width());
        assert!(
            lines >= 2,
            "Full session titles must wrap instead of truncating"
        );
        assert!(text.right() + 10.0 <= pill.left());
        assert!((text.top() - pill.top()).abs() < 1.0);
        assert!((row.right() - pill.right() - 10.0).abs() < 1.0);
        assert!(row.contains_rect(text) && row.contains_rect(pill));
    }
    #[test]
    fn attachment_metadata_is_only_painted_in_the_hover_tooltip() {
        for hovered in [false, true] {
            let ctx = egui::Context::default();
            ctx.style_mut(|style| style.interaction.tooltip_delay = 0.0);
            let mut shapes = vec![];
            for frame in 0..8 {
                shapes = ctx
                    .run(
                        egui::RawInput {
                            time: Some(frame as f64),
                            events: vec![egui::Event::PointerMoved(if hovered {
                                egui::pos2(40.0, 40.0)
                            } else {
                                egui::pos2(400.0, 400.0)
                            })],
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                attachment_tile(ui, "notizen.txt", "text/plain · 28 KiB", None, |ui| {
                                    ui.label("Preview")
                                });
                            });
                        },
                    )
                    .shapes;
            }
            fn has_text(shape: &egui::epaint::Shape, expected: &str) -> bool {
                match shape {
                    egui::epaint::Shape::Text(text) => {
                        text.galley.job.text.contains(expected)
                    }
                    egui::epaint::Shape::Vec(shapes) => shapes.iter().any(|shape| has_text(shape, expected)),
                    _ => false,
                }
            }
            for expected in ["notizen.txt", "Datei", "28 KiB"] {
                assert_eq!(shapes.iter().any(|s| has_text(&s.shape, expected)), hovered, "{expected}");
            }
        }
    }
    #[test]
    fn compact_attachment_tiles_wrap_and_keep_the_x_at_the_top_right() {
        let ctx = egui::Context::default();
        for _ in 0..3 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(276.0, 400.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(260.0);
                        ui.horizontal_wrapped(|ui| {
                            for name in ["a", "b", "c"] {
                                attachment_tile(ui, name, "text/plain", None, |ui| ui.label("Preview"));
                            }
                        });
                    });
                },
            );
        }
        let tiles: [egui::Rect; 3] = ["a", "b", "c"].map(|name| {
            ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-attachment-tile", name))))
                .unwrap()
        });
        assert_eq!(tiles[0].size(), ATTACHMENT_SIZE);
        assert_eq!(tiles[0].top(), tiles[1].top());
        assert!(tiles[2].top() >= tiles[0].bottom(), "{tiles:?}");
        let close: egui::Rect = ctx
            .data_mut(|d| d.get_temp(egui::Id::new(("test-attachment-remove", "a"))))
            .unwrap();
        assert!(tiles[0].contains_rect(close));
        assert!((tiles[0].right() - close.right() - 2.0).abs() < 1.0);
        assert!((close.top() - tiles[0].top() - 2.0).abs() < 1.0);
    }
    #[test]
    fn text_thumbnails_are_bounded_literal_text_including_html_not_active_content() {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let mut file = factory_core::PromptFile::from_bytes(
            "seite.html".into(),
            b"<html><img src='https://invalid/image'></html>",
        )
        .unwrap();
        assert!(attachment_text(&file).unwrap().starts_with("<html>"));
        file.data = STANDARD.encode("Zeile\n".repeat(1000));
        assert!(attachment_text(&file).unwrap().lines().count() <= 12);
        file.data = STANDARD.encode([0, 1, 2, 3]);
        assert!(attachment_text(&file).is_none());
        file.name = "archiv.zip".into();
        file.data = STANDARD.encode("plain but not a text file");
        assert!(attachment_text(&file).is_none());
    }
    #[test]
    fn pinned_attachment_can_be_removed_with_its_x() {
        let ctx = egui::Context::default();
        let mut remove = false;
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    remove = attachment_tile(ui, "notizen.txt", "text/plain", None, |ui| ui.label("txt"));
                });
            });
        }
        assert!(!remove);
        let rect = ctx
            .data_mut(|d| {
                d.get_temp::<egui::Rect>(egui::Id::new(("test-attachment-remove", "notizen.txt")))
            })
            .unwrap();
        let _ = ctx.run(
            egui::RawInput {
                events: vec![
                    egui::Event::PointerMoved(rect.center()),
                    egui::Event::PointerButton {
                        pos: rect.center(),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: rect.center(),
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    remove = attachment_tile(ui, "notizen.txt", "text/plain", None, |ui| ui.label("txt"));
                });
            },
        );
        assert!(remove);
    }
    #[test]
    fn peon_prompt_placeholder_is_stable_gray_italic_and_never_becomes_input() {
        let ctx = egui::Context::default();
        let mut prompt = String::new();
        let mut previous = None;
        for _ in 0..4 {
            let mut hint = None;
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    hint = Some(peon_prompt_hint(ui));
                    task_prompt_with_history(ui, &mut prompt, 3, &[]);
                });
            });
            let hint = hint.unwrap();
            assert!(peon_prompt_hints().contains(&hint));
            if let Some(previous) = previous { assert_eq!(hint, previous); }
            previous = Some(hint);
            fn find(shape: &egui::epaint::Shape, hint: &str) -> bool {
                match shape {
                    egui::epaint::Shape::Text(text) if text.galley.job.text == hint =>
                        text.galley.job.sections.iter().all(|section|
                            section.format.italics && section.format.color == Color32::from_rgb(116, 124, 138)),
                    egui::epaint::Shape::Vec(children) => children.iter().any(|child| find(child, hint)),
                    _ => false,
                }
            }
            assert!(output.shapes.iter().any(|shape| find(&shape.shape, hint)));
            assert!(prompt.is_empty());
        }
    }

    #[test]
    fn prompt_select_all_copies_and_replaces_the_entire_multiline_text() {
        use egui::text::{CCursor, CCursorRange};
        // Intent drafts, session composers (with history), answers and saved prompts.
        for kind in 0..4 {
            let ctx = egui::Context::default();
            let original = "Erste Zeile\nGrüße 界\nLetzte Zeile";
            let mut text = original.to_owned();
            let mut draw = |events| {
                let output = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let response = match kind {
                            0 => task_prompt_with_history(ui, &mut text, 3, &[]).0,
                            1 => task_prompt_with_history(ui, &mut text, 3, &["Älterer Prompt"]).0,
                            2 => answer_prompt(ui, &mut text, 3, None).0,
                            _ => task_prompt_read_only(ui, &text, 3),
                        };
                        response.request_focus();
                    });
                });
                (output, text.clone())
            };
            draw(vec![]);
            let id = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id"))).unwrap();
            for selection in [CCursorRange::one(CCursor::new(17)),
                CCursorRange::two(CCursor::new(3), CCursor::new(17))]
            {
                let mut state = egui::TextEdit::load_state(&ctx, id).unwrap();
                state.cursor.set_char_range(Some(selection));
                state.store(&ctx, id);
                let (_, value) = draw(vec![egui::Event::Key {
                    key: egui::Key::A, physical_key: None, pressed: true, repeat: false,
                    modifiers: egui::Modifiers { ctrl: true, command: true, ..Default::default() },
                }]);
                assert_eq!(value, original);
                let range = egui::TextEdit::load_state(&ctx, id).unwrap().cursor.char_range().unwrap();
                assert_eq!(range.primary.index.min(range.secondary.index), 0, "prompt kind {kind}");
                assert_eq!(range.primary.index.max(range.secondary.index), original.chars().count(), "prompt kind {kind}");
                let (output, _) = draw(vec![egui::Event::Copy]);
                assert!(output.platform_output.commands.iter().any(|command| matches!(command,
                    egui::OutputCommand::CopyText(value) if value == original)), "prompt kind {kind}");
            }
            let (_, value) = draw(vec![egui::Event::Text("Ersetzt".into())]);
            assert_eq!(value, if kind == 3 { original } else { "Ersetzt" });
        }
    }

    #[test]
    fn prompt_ctrl_c_copies_selection_without_clearing_an_unselected_draft() {
        use egui::text::{CCursor, CCursorRange};
        let ctx = egui::Context::default();
        let original = "Keep this draft";
        let mut text = original.to_owned();
        let mut draw = |events| ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let (response, submit) = task_prompt_with_history(ui, &mut text, 3, &[]);
                response.request_focus();
                assert!(!submit);
                assert_eq!(text, original);
            });
        });
        draw(vec![]);
        let id = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id"))).unwrap();
        let copy = || vec![egui::Event::Key { key: egui::Key::C, physical_key: None,
            pressed: true, repeat: false, modifiers: egui::Modifiers::CTRL }, egui::Event::Copy];
        let output = draw(copy());
        assert!(!output.platform_output.commands.iter().any(|c| matches!(c,
            egui::OutputCommand::CopyText(text) if !text.is_empty())));
        let mut state = egui::TextEdit::load_state(&ctx, id).unwrap();
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(4))));
        state.store(&ctx, id);
        let output = draw(copy());
        assert!(output.platform_output.commands.iter().any(|c| matches!(c,
            egui::OutputCommand::CopyText(text) if text == "Keep")));
    }

    #[test]
    fn prompt_arrows_move_between_rows_before_recalling_history_or_restoring_the_draft() {
        let ctx = egui::Context::default();
        let draft = "Entwürfe\nzweite Zeile";
        let mut text = draft.to_owned();
        let mut draw = |key: Option<egui::Key>| {
            let events = key.into_iter().map(|key| egui::Event::Key {
                key, physical_key: None, pressed: true, repeat: false,
                modifiers: if key == egui::Key::C { egui::Modifiers::CTRL } else { egui::Modifiers::NONE },
            }).collect();
            let _ = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (response, submit) = task_prompt_with_history(ui, &mut text, 3,
                        &["old prompt", "new\nprompt"]);
                    response.request_focus();
                    assert!(!submit);
                });
            });
            text.clone()
        };
        draw(None::<egui::Key>);
        assert_eq!(draw(Some(egui::Key::ArrowUp)), draft);
        assert_eq!(draw(Some(egui::Key::ArrowUp)), "new\nprompt");
        assert_eq!(draw(Some(egui::Key::ArrowUp)), "new\nprompt");
        assert_eq!(draw(Some(egui::Key::ArrowUp)), "old prompt");
        assert_eq!(draw(Some(egui::Key::ArrowDown)), "new\nprompt");
        assert_eq!(draw(Some(egui::Key::ArrowUp)), "new\nprompt");
        assert_eq!(draw(Some(egui::Key::ArrowDown)), "new\nprompt");
        assert_eq!(draw(Some(egui::Key::ArrowDown)), draft);
        assert_eq!(draw(Some(egui::Key::C)), draft);
    }

    #[test]
    fn prompt_up_moves_through_soft_wrapped_rows_before_recalling_history() {
        let ctx = egui::Context::default();
        let draft = "word word word word word word";
        let mut text = draft.to_owned();
        let mut draw = |up| {
            let events = if up { vec![egui::Event::Key {
                key: egui::Key::ArrowUp, physical_key: None, pressed: true, repeat: false,
                modifiers: egui::Modifiers::NONE,
            }] } else { Vec::new() };
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(200.0, 400.0))),
                events, ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (response, submit) = task_prompt_with_history(ui, &mut text, 3, &["older"]);
                    response.request_focus();
                    assert!(!submit);
                    assert_eq!(response.changed(), text != draft);
                });
            });
            text.clone()
        };
        assert_eq!(draw(false), draft);
        assert_eq!(draw(true), draft);
        assert_eq!(draw(true), "older");
    }

    #[test]
    fn task_prompt_has_opencode_surface_accent_and_monospace_editor() {
        let ctx = egui::Context::default();
        let mut text = "Arbeitsauftrag".to_string();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                task_prompt_with_history(ui, &mut text, 4, &[]);
            });
        });
        fn collect(shape: &egui::epaint::Shape, accent: &mut bool, editor: &mut bool) {
            match shape {
                egui::epaint::Shape::Rect(rect) if rect.fill == crate::app::BLUE => {
                    *accent |= (rect.rect.width() - 6.0).abs() < 0.1
                }
                egui::epaint::Shape::Text(text) if text.galley.job.text == "Arbeitsauftrag" => {
                    *editor |= text.galley.job.sections.iter().all(|s| {
                        s.format.font_id
                            == egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE)
                    })
                }
                egui::epaint::Shape::Vec(shapes) => {
                    for shape in shapes {
                        collect(shape, accent, editor);
                    }
                }
                _ => {}
            }
        }
        let mut accent = false;
        let mut editor = false;
        for shape in &output.shapes {
            collect(&shape.shape, &mut accent, &mut editor);
        }
        assert!(
            accent && editor,
            "Composer must have a 6pt accent and CLI-sized monospace text"
        );
    }

    #[test]
    fn all_navigation_rows_use_the_same_geometry_even_with_badges() {
        let ctx = egui::Context::default();
        let mut rects = Vec::new();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(235.0);
                for (label, selected, count) in [
                    ("Aufgaben", true, None),
                    ("Fragen", false, Some((12, crate::app::RED))),
                    ("Orchestrator", false, Some((2, crate::app::GREEN))),
                    ("Benachrichtigungen", false, Some((1234, crate::app::AMBER))),
                    ("Diagnose", false, None),
                ] {
                    rects.push(navigation_row(ui, label, selected, count).rect);
                }
            });
        });
        for rect in &rects {
            assert_eq!(rect.width(), rects[0].width());
            assert_eq!(rect.left(), rects[0].left());
            assert_eq!(rect.height(), LIST_ROW_HEIGHT);
        }
        for (index, color, digits) in [
            (1, crate::app::RED, "12"),
            (2, crate::app::GREEN, "2"),
            (3, crate::app::AMBER, "1234"),
        ] {
            let row = rects[index];
            let pill = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::epaint::Shape::Rect(rect) if rect.fill == pill_fill(color) => Some(rect.rect),
                _ => None,
            }).expect("Count has a tinted pill background");
            assert!(row.contains_rect(pill));
            assert_eq!(pill.height(), 22.0);
            assert_eq!(row.right() - pill.right(), 14.0);
            let text = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text) if text.galley.job.text == digits => Some(text),
                _ => None,
            }).expect("Count stays visible in its pill");
            let ink = text.galley.mesh_bounds.translate(text.pos.to_vec2());
            assert!(ink.center().distance(pill.center()) < 1.0);
        }
    }

    #[test]
    fn single_and_multiline_inputs_have_balanced_visible_insets() {
        let ctx = egui::Context::default();
        let mut text = "Beispiel".to_string();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for multiline_input in [false, true] {
                    let field = if multiline_input {
                        multiline(&mut text).desired_rows(3)
                    } else {
                        singleline(&mut text)
                    };
                    let output = field.desired_width(240.0).show(ui);
                    assert!(output.galley_pos.x - output.response.rect.left() >= 13.0);
                    assert!(output.galley_pos.y - output.response.rect.top() >= 11.0);
                    assert!(output.response.rect.right() - output.text_clip_rect.right() >= 12.0);
                    assert!(output.response.rect.bottom() - output.text_clip_rect.bottom() >= 10.0);
                }
            });
        });
    }

    #[test]
    fn input_placeholders_are_muted_and_italic_without_styling_entered_text() {
        let app = crate::tests::fixture();
        let ctx = app.backend.context();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for mut value in [String::new(), "Eingabe".into()] {
                    ui.add(singleline(&mut value).hint_text(input_hint("Platzhalter")));
                }
            });
        });
        let format = |expected: &str| {
            output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text) if text.galley.job.text == expected => {
                    Some(&text.galley.job.sections[0].format)
                }
                _ => None,
            }).unwrap()
        };
        let hint = format("Platzhalter");
        let input = format("Eingabe");
        assert!(hint.italics && !input.italics);
        assert!(hint.color.r() + 80 < input.color.r());
    }
}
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

pub(crate) fn sync_status_tile(ui: &mut egui::Ui, tile: SyncTile<'_>, body: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    #[cfg(test)]
    let width = ui.available_width();
    let response = list_card(ui, tile.color, tile.clickable, tile.working, |ui| {
        ui.columns(2, |cols| {
            let left = &mut cols[0];
            left.horizontal_top(|ui| {
                let (rect, icon) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
                if tile.working {
                    paint_gear(ui, rect.center(), 18.0, tile.color, gear_angle(ui, ui.is_rect_visible(rect)));
                } else {
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, tile.icon,
                        egui::FontId::proportional(18.0), tile.color);
                }
                icon.on_hover_text(tile.status);
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(RichText::new(tile.title).size(LIST_CARD_TITLE_SIZE).strong()).truncate().selectable(false))
                        .on_hover_text(tile.title);
                    if let Some(subtitle) = tile.subtitle {
                        ui.add(egui::Label::new(RichText::new(subtitle).size(LIST_CARD_DETAIL_SIZE).color(crate::app::MUTED)).truncate().selectable(false))
                            .on_hover_text(subtitle);
                    }
                });
            });
            cols[1].with_layout(egui::Layout::top_down(egui::Align::Max), |right| {
                if let Some(commit) = tile.commit {
                    let short: String = commit.chars().take(8).collect();
                    let short = if short.len() < commit.len() { format!("{short}…") } else { short };
                    right.add(egui::Label::new(RichText::new(short).size(LIST_CARD_DETAIL_SIZE).monospace()).truncate().selectable(false)).on_hover_text(commit);
                } else {
                    right.add(egui::Label::new(RichText::new(crate::tr!("Kein Commit gemeldet")).size(LIST_CARD_DETAIL_SIZE)).truncate().selectable(false));
                }
                if let Some(distance) = tile.distance {
                    right.add(egui::Label::new(RichText::new(distance).size(LIST_CARD_DETAIL_SIZE).color(crate::app::MUTED)).wrap().selectable(false));
                }
            });
        });
        body(ui);
    });
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(egui::Id::new(("test-sync-tile",tile.title)),(response.rect,tile.color));
        data.insert_temp(egui::Id::new(("test-sync-tile-width",tile.title)),width);
    });
    response
}
