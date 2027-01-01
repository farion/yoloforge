use super::*;

pub(crate) fn card_explanation<'a>(status: &str, explanation: &'a str) -> Option<&'a str> {
    let explanation = explanation.trim();
    (!explanation.is_empty() && !status.split_whitespace().eq(explanation.split_whitespace()))
        .then_some(explanation)
}

/// Keep the action outside the card, within the original row/lane bounds.

pub(crate) fn intent_card_action_rects(
    row: egui::Rect,
    has_action: bool,
) -> (egui::Rect, Option<egui::Rect>) {
    if !has_action {
        return (row, None);
    }
    let action = egui::Rect::from_min_max(
        egui::pos2(row.right() - INTENT_ACCEPT_WIDTH, row.top()),
        row.max,
    );
    let card = egui::Rect::from_min_max(
        row.min,
        egui::pos2(action.left() - INTENT_ACCEPT_GAP, row.bottom()),
    );
    (card, Some(action))
}

pub(crate) fn intent_card_accept_action(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    blocked: Option<&str>,
) -> egui::Response {
    let size = ui.available_size();
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(6.0, 6.0);
            accent_button(
                ui,
                egui::Button::new("").min_size(size).corner_radius(10),
                blocked,
                crate::app::PURPLE,
            )
        })
        .inner;
    let color = Color32::WHITE;
    let glyph = ui
        .painter()
        .layout_no_wrap(icon.into(), egui::FontId::proportional(24.0), color);
    ui.painter().galley(
        response.rect.center() - glyph.mesh_bounds.center().to_vec2(),
        glyph,
        color,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
    });
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

/// Tile backgrounds use 80% opacity; borders and interaction fills are separate.

pub(crate) fn tile_fill(color: Color32) -> Color32 {
    color.gamma_multiply(0.8)
}

pub(crate) fn intent_card_shapes(
    rect: egui::Rect,
    border: Color32,
    fill: Color32,
) -> [egui::Shape; 3] {
    [
        egui::Shape::rect_filled(rect, 10, fill),
        egui::Shape::rect_stroke(
            rect,
            10,
            egui::Stroke::new(1.0_f32, border),
            egui::StrokeKind::Inside,
        ),
        egui::Shape::rect_filled(
            egui::Rect::from_min_size(
                rect.min + egui::vec2(0.0, 12.0),
                egui::vec2(3.0, (rect.height() - 24.0).max(0.0)),
            ),
            2,
            border,
        ),
    ]
}

pub(crate) fn intent_list_card(
    ui: &mut egui::Ui,
    border: Color32,
    clickable: bool,
    content: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    list_card(ui, border, clickable, false, content)
}

pub(super) fn list_card(
    ui: &mut egui::Ui,
    border: Color32,
    clickable: bool,
    working: bool,
    content: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let slots = [(); 3].map(|_| ui.painter().add(egui::Shape::Noop));
    // The parent receives clicks on the background; child controls take priority.
    let response = ui
        .scope_builder(
            egui::UiBuilder::new().sense(if clickable {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            }),
            |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::same(FLOW_CARD_INSET))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 4.0;
                        content(ui);
                    });
            },
        )
        .response;
    let fill = if working {
        tile_fill(FLOW_TASK_FILL.lerp_to_gamma(crate::app::BLUE, 0.19))
    } else if clickable && (response.contains_pointer() || response.has_focus()) {
        HOVER_FILL
    } else {
        tile_fill(FLOW_TASK_FILL)
    };
    for (slot, shape) in slots
        .into_iter()
        .zip(intent_card_shapes(response.rect, border, fill))
    {
        ui.painter().set(slot, shape);
    }
    if clickable {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

pub(crate) fn card_title_job(
    ui: &egui::Ui,
    reference: &str,
    title: &str,
    size: f32,
    width: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    if !reference.is_empty() {
        job.append(
            &format!("{reference}: "),
            0.0,
            egui::TextFormat::simple(
                egui::FontId::new(size, egui::FontFamily::Name("factory-bold".into())),
                ui.visuals().text_color(),
            ),
        );
    }
    job.append(
        title,
        0.0,
        egui::TextFormat::simple(egui::FontId::proportional(size), ui.visuals().text_color()),
    );
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job
}

fn intent_list_reference_title(
    ui: &mut egui::Ui,
    reference: &str,
    title: &str,
    width: f32,
) -> egui::Response {
    let height =
        ui.fonts_mut(|fonts| fonts.row_height(&egui::FontId::proportional(LIST_CARD_TITLE_SIZE)));
    let size = egui::vec2(width.max(1.0), height);
    ui.allocate_ui_with_layout(
        size,
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_size(size);
            ui.add(
                egui::Label::new(card_title_job(
                    ui,
                    reference,
                    title,
                    LIST_CARD_TITLE_SIZE,
                    width,
                ))
                .truncate()
                .selectable(false)
                .show_tooltip_when_elided(false),
            )
            .on_hover_text(title)
        },
    )
    .inner
}

pub(crate) fn intent_list_header(
    ui: &mut egui::Ui,
    reference: &str,
    title: &str,
    action_width: Option<f32>,
    status: impl FnOnce(&egui::Ui, f32) -> IntentCardPill,
    action: impl FnOnce(&mut egui::Ui),
) -> (egui::Response, Option<egui::Response>) {
    let title = intent_list_reference_title(ui, reference, title, ui.available_width());
    ui.horizontal_top(|ui| {
        let spacing = ui.spacing().item_spacing.x;
        let trailing_width = action_width.map_or(0.0, |width| width + spacing);
        let max_width = (ui.available_width() - trailing_width).max(0.0);
        status(ui, max_width).show(ui);
        let trailing = action_width.is_some().then(|| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if action_width.is_some() {
                    action(ui);
                }
            })
            .response
        });
        (title, trailing)
    })
    .inner
}

pub(crate) fn intent_list_preview(
    ui: &mut egui::Ui,
    prompt: &str,
    rows: usize,
) -> Option<egui::Response> {
    let preview = prompt
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if preview.is_empty() {
        return None;
    }
    let mut job = elided_text_job(
        preview,
        egui::FontId::proportional(LIST_CARD_DETAIL_SIZE),
        ui.visuals().text_color(),
        ui.available_width(),
        rows,
    );
    job.wrap.break_anywhere = false;
    let galley = ui.painter().layout_job(job);
    Some(
        ui.add(
            egui::Label::new(galley)
                .selectable(false)
                .show_tooltip_when_elided(false),
        )
        .on_hover_text(prompt),
    )
}

pub(crate) fn intent_list_metadata(ui: &mut egui::Ui, text: String) -> egui::Response {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .size(FLOW_CARD_META_SIZE)
                .color(crate::app::MUTED),
        )
        .truncate()
        .selectable(false),
    )
}

impl IntentMilestones {
    pub(super) const SIZE: f32 = 14.0;

    pub(super) const STEP: f32 = 18.0;

    pub(crate) const WIDTH: f32 = 4.0 * Self::STEP + Self::SIZE;

    pub(crate) fn new(status: factory_core::TicketState, merging: bool) -> Self {
        let input = status.milestone_input();
        Self {
            completed: status.completed_milestones(),
            working: input.is_none()
                && (status.milestone_working()
                    || (status == factory_core::TicketState::IntegrationQueued && merging)),
            offline: false,
            integration_skipped: status == factory_core::TicketState::WaitingAcceptance,
            input,
        }
    }

    pub(crate) fn with_runner(mut self, offline: crate::runner_status::Offline) -> Self {
        self.offline = offline.is_offline();
        self
    }

    pub(super) fn stages() -> [(&'static str, &'static str); 5] {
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
        Self::stages()
            .into_iter()
            .enumerate()
            .map(|(index, (_, label))| {
                let state = if self.input == Some(index) {
                    crate::tr!("Nutzeraktion erforderlich")
                } else if index == 3 && self.integration_skipped {
                    crate::tr!("Nicht nötig")
                } else if index < self.completed {
                    crate::tr!("Erfüllt")
                } else if self.working && index == self.completed {
                    crate::tr!("In Bearbeitung")
                } else {
                    crate::tr!("Offen")
                };
                format!("{label}: {state}")
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }

    pub(crate) fn rect(right: f32, center_y: f32) -> egui::Rect {
        egui::Rect::from_min_size(
            egui::pos2(right - Self::WIDTH, center_y - Self::SIZE / 2.0),
            egui::vec2(Self::WIDTH, Self::SIZE),
        )
    }

    pub(super) fn color(&self, index: usize, pulse: f32) -> Color32 {
        if self.offline {
            crate::app::MUTED
        } else if self.input == Some(index) {
            crate::app::PURPLE
        } else if index < self.completed {
            crate::app::GREEN
        } else if index == self.completed && self.working {
            crate::app::BLUE.gamma_multiply(pulse)
        } else {
            Color32::from_gray(128)
        }
    }

    pub(crate) fn paint(&self, ui: &egui::Ui, rect: egui::Rect, animate: bool) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        let pulse = if animate && self.working && super::animations_enabled(ui.ctx()) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
            let time = ui.input(|input| input.time);
            (0.675 + 0.325 * (time * std::f64::consts::TAU / 1.6).cos()) as f32
        } else {
            1.0
        };
        for (index, (icon, _)) in Self::stages().into_iter().enumerate() {
            ui.painter().text(
                rect.left_center() + egui::vec2(Self::SIZE / 2.0 + index as f32 * Self::STEP, 0.0),
                egui::Align2::CENTER_CENTER,
                icon,
                egui::FontId::proportional(Self::SIZE),
                self.color(index, pulse),
            );
        }
    }
}

pub(crate) fn intent_footer_height(ui: &egui::Ui) -> f32 {
    ui.fonts_mut(|fonts| fonts.row_height(&egui::FontId::proportional(FLOW_CARD_META_SIZE)))
        .max(IntentMilestones::SIZE)
}

pub(crate) fn intent_list_footer(
    ui: &mut egui::Ui,
    text: String,
    milestones: IntentMilestones,
    animate: bool,
) {
    let height = intent_footer_height(ui);
    let (row, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    );
    let rect = IntentMilestones::rect(row.right(), row.center().y);
    let text = ui.painter().layout_job(elided_text_job(
        text,
        egui::FontId::proportional(FLOW_CARD_META_SIZE),
        crate::app::MUTED,
        (rect.left() - row.left() - 8.0).max(0.0),
        1,
    ));
    ui.painter().galley(
        row.left_center() - egui::vec2(0.0, text.size().y / 2.0),
        text,
        crate::app::MUTED,
    );
    milestones.paint(ui, rect, animate);
    let summary = milestones.summary();
    InfoTooltip::new(crate::tr!("Intent-Fortschritt"), "")
        .section(crate::tr!("Phasen"), summary.replace(" · ", "\n"))
        .show(ui.interact(
            rect,
            ui.id().with("intent-milestones"),
            egui::Sense::hover(),
        ))
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &summary));
}

pub(crate) fn flow_status_text(status: &str) -> &str {
    if status == crate::tr!("In Bearbeitung") {
        crate::tr!("Bearbeitung")
    } else {
        status
    }
}

impl IntentCardPill {
    pub(crate) fn with_runner(mut self, offline: crate::runner_status::Offline) -> Self {
        self.offline = offline.is_offline();
        self.color = offline.color(self.color);
        self
    }

    pub(crate) fn status(
        ui: &egui::Ui,
        reference: &str,
        status: &str,
        color: Color32,
        gear_angle: Option<f32>,
        max_width: f32,
    ) -> Self {
        let status = flow_status_text(status);
        let text = if reference.is_empty() {
            status.to_owned()
        } else {
            format!("{reference}: {status}")
        };
        let icon = (color != crate::app::MUTED).then(|| labeled_status_icon(status, color));
        Self::new(ui, text, color, icon, gear_angle, max_width)
    }

    pub(super) fn new(
        ui: &egui::Ui,
        text: String,
        color: Color32,
        icon: Option<&'static str>,
        gear_angle: Option<f32>,
        max_width: f32,
    ) -> Self {
        let icon = icon.filter(|_| max_width >= 27.0);
        let insets = 12.0 + if icon.is_some() { 15.0 } else { 0.0 };
        let galley = ui.painter().layout_job(elided_text_job(
            text,
            egui::FontId::proportional(FLOW_CARD_META_SIZE),
            FLOW_STATUS_TEXT,
            (max_width - insets).max(1.0),
            1,
        ));
        let width = (galley.size().x.ceil() + insets).min(max_width);
        Self {
            galley,
            color,
            icon,
            gear_angle,
            width,
            offline: false,
        }
    }

    pub(crate) fn show(self, ui: &mut egui::Ui) {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(self.width, FLOW_PILL_HEIGHT),
            egui::Sense::hover(),
        );
        let text = self.galley.text();
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
        if self.galley.elided {
            response.on_hover_text(text);
        }
        self.paint(ui, rect.min);
    }

    pub(crate) fn paint(self, ui: &egui::Ui, pos: egui::Pos2) {
        let rect = egui::Rect::from_min_size(pos, egui::vec2(self.width, FLOW_PILL_HEIGHT));
        ui.painter()
            .rect_filled(rect, FLOW_PILL_RADIUS, pill_fill(self.color));
        paint_status_contents(
            &ui.painter().with_clip_rect(rect),
            rect,
            if self.icon.is_some() { 21.0 } else { 6.0 },
            self.galley,
            self.icon
                .map(|glyph| (12.0, self.color, self.gear_angle.unwrap_or(0.0), glyph)),
            self.offline,
        );
    }
}

pub(crate) fn intent_card_pill_action(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    blocked: Option<&str>,
) -> egui::Response {
    let response = action_widget(
        ui,
        |ui: &mut egui::Ui| {
            let (rect, response) =
                ui.allocate_exact_size(FLOW_PILL_ACTION_SIZE, egui::Sense::click());
            let fill = if response.hovered()
                || response.has_focus()
                || response.is_pointer_button_down_on()
            {
                NESTED_ACTION_HOVER_FILL
            } else {
                FLOW_ACTION_FILL
            };
            ui.painter().rect_filled(rect, FLOW_PILL_RADIUS, fill);
            let glyph = ui.painter().layout_no_wrap(
                icon.into(),
                egui::FontId::proportional(14.0),
                FLOW_ACTION_TEXT,
            );
            ui.painter().galley(
                rect.center() - glyph.mesh_bounds.center().to_vec2(),
                glyph,
                FLOW_ACTION_TEXT,
            );
            response
        },
        blocked,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
    });
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}
