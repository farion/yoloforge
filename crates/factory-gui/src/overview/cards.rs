use super::*;

pub(super) fn overview_question_command<'a>(
    s: &'a Snapshot,
    ticket: &Ticket,
) -> Option<&'a RunnerCommand> {
    let command = task_command(s, ticket);
    s.questions
        .iter()
        .find(|q| {
            crate::model::visible_question(q)
                && (command.is_some_and(|c| c.id == q.command_id)
                    || crate::model::question_intent(s, q)
                        .is_some_and(|intent| intent.id == ticket.id))
        })
        .and_then(|q| s.commands.iter().find(|c| c.id == q.command_id))
}

pub(super) fn overview_git_commands<'a>(s: &'a Snapshot, ticket: &Ticket) -> &'a [String] {
    if ticket.status.permits("accept") {
        return &[];
    }
    s.intent_integration_activity
        .get(&ticket.id)
        .filter(|activity| activity.command.is_none())
        .map_or(&[], |activity| activity.git_commands.as_slice())
}

pub(crate) fn overview_activity_run<'a>(
    s: &'a Snapshot,
    ticket: &Ticket,
) -> Option<&'a RunnerCommand> {
    if ticket.status.permits("accept") {
        return None;
    }
    if let Some(activity) = s.intent_integration_activity.get(&ticket.id) {
        return activity
            .command
            .and_then(|id| s.commands.iter().find(|run| run.id == id));
    }
    current_intent_run(s, ticket).or_else(|| {
        // A newly assigned Implementer may not yet have reported OpenCode progress.
        let id = ticket.execution_command?;
        s.commands.iter().find(|c| {
            c.id == id
                && c.kind == CommandKind::RunAgent
                && matches!(c.state, CommandState::Pending | CommandState::Accepted)
        })
    })
}

pub(super) fn close_error_height(ui: &egui::Ui, error: &str, width: f32) -> f32 {
    ui.painter()
        .layout(
            error.to_owned(),
            FontId::proportional(12.0),
            RED,
            width - 16.0,
        )
        .size()
        .y
        + 12.0
}

pub(super) fn text(
    ui: &egui::Ui,
    position: Pos2,
    value: &str,
    size: f32,
    color: Color32,
    width: f32,
) {
    text_rows(ui, position, value, size, color, width, 1);
}

pub(super) fn text_rows(
    ui: &egui::Ui,
    position: Pos2,
    value: &str,
    size: f32,
    color: Color32,
    width: f32,
    rows: usize,
) {
    text_font(
        ui,
        position,
        value,
        FontId::proportional(size),
        color,
        width,
        rows,
    );
}

pub(super) fn text_font(
    ui: &egui::Ui,
    position: Pos2,
    value: &str,
    font: FontId,
    color: Color32,
    width: f32,
    rows: usize,
) {
    let galley = ui.painter().layout_job(design::elided_text_job(
        value.to_owned(),
        font,
        color,
        width.max(1.0),
        rows,
    ));
    ui.painter().galley(position, galley, color);
}

pub(super) fn edge(ui: &egui::Ui, from: Pos2, to: Pos2, color: Color32, active: bool, clock: u64) {
    let mid = (from.x + to.x) * 0.5;
    let points = [from, Pos2::new(mid, from.y), Pos2::new(mid, to.y), to];
    ui.painter().add(egui::epaint::PathShape::line(
        points.to_vec(),
        Stroke::new(2.0_f32, design::SEPARATOR_COLOR),
    ));
    ui.painter().circle_filled(to, 3.0, design::SEPARATOR_COLOR);
    if active {
        let lengths: Vec<_> = points.windows(2).map(|p| p[0].distance(p[1])).collect();
        let total: f32 = lengths.iter().sum();
        for packet in 0..2 {
            let mut distance = ((clock as f32 / 2400.0 + packet as f32 * 0.5) % 1.0) * total;
            for (segment, length) in points.windows(2).zip(&lengths) {
                if distance <= *length {
                    let position = segment[0].lerp(segment[1], distance / length.max(1.0));
                    ui.painter()
                        .circle_filled(position, 6.0, color.gamma_multiply(0.12));
                    ui.painter().circle_filled(position, 2.8, color);
                    break;
                }
                distance -= length;
            }
        }
    }
}

pub(super) fn card_title(
    ui: &egui::Ui,
    reference: &str,
    title: &str,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = design::card_title_job(
        ui,
        reference,
        title,
        design::FLOW_CARD_TITLE_SIZE,
        width - 2.0 * CARD_INSET,
    );
    job.wrap.max_rows = usize::MAX;
    job.wrap.break_anywhere = false;
    ui.painter().layout_job(job)
}

pub(super) fn card_height(ui: &egui::Ui, s: &Snapshot, card: &Card<'_>, width: f32) -> f32 {
    let galley = card_title(ui, &card.ticket.key, &task_intent_text(card.ticket), width);
    let explanation_height = design::card_explanation(&card.status(s), &card.explanation)
        .map_or(0.0, |detail| {
            explanation_text(ui, detail, width).size().y + 4.0
        });
    CARD_INSET + galley.size().y + 4.0 + design::FLOW_PILL_HEIGHT + explanation_height + 38.0
}

fn explanation_text(ui: &egui::Ui, detail: &str, width: f32) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout(
        detail.to_owned(),
        FontId::proportional(design::LIST_CARD_DETAIL_SIZE),
        ui.visuals().text_color(),
        (width - 2.0 * CARD_INSET).max(1.0),
    )
}

pub(super) fn card_border_color(
    snapshot: &Snapshot,
    card: &Card<'_>,
    animate: bool,
    clock: u64,
) -> Color32 {
    let color = card.offline.color(card.color(snapshot));
    let intensity = if card.waiting && animate {
        0.65 + 0.25 * (clock as f32 / 330.0).sin()
    } else if card.active || card.waiting || card.failure.is_some() || card.success {
        0.8
    } else {
        0.5
    };
    color.gamma_multiply(intensity)
}

pub(super) fn activity_font() -> FontId {
    FontId::monospace(design::CARD_TEXT_SIZE)
}

pub(super) fn activity_height(ui: &egui::Ui) -> f32 {
    let row_height = ui.fonts_mut(|fonts| fonts.row_height(&activity_font()));
    ACTIVITY_ROWS as f32 * row_height + 2.0 * ACTIVITY_PADDING + 6.0
}

pub(super) fn last_lines(lines: &[PreviewLine], count: usize) -> &[PreviewLine] {
    &lines[lines.len().saturating_sub(count)..]
}

pub(super) fn paint_activity_lines(
    ui: &egui::Ui,
    panel: Rect,
    lines: &[PreviewLine],
    font: FontId,
) {
    let inner = panel.shrink(ACTIVITY_PADDING);
    let painter = ui.painter().with_clip_rect(inner);
    let row_height = ui.fonts_mut(|fonts| fonts.row_height(&font));
    let glyph_width = crate::conversation::activity_glyph_width(ui, &font);
    for (row, line) in lines.iter().enumerate() {
        let mut job = line.job.clone();
        for section in &mut job.sections {
            section.format.font_id.size = font.size;
            section.format.line_height = Some(row_height);
        }
        let galley = painter.layout_job(job);
        let mut start = inner.min + egui::vec2(0.0, row as f32 * row_height);
        if line.active {
            crate::conversation::paint_activity_spinner(
                ui,
                &painter,
                start,
                glyph_width,
                row_height,
            );
            start.x += 2.0 * glyph_width;
        }
        painter.galley(start, galley, Color32::LIGHT_GRAY);
    }
}

pub(crate) fn inline_activity(ui: &mut egui::Ui, lines: &[PreviewLine]) {
    let height = activity_height(ui) - 6.0;
    let (panel, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(panel, 5, Color32::BLACK);
    paint_activity_lines(ui, panel, last_lines(lines, ACTIVITY_ROWS), activity_font());
}

pub(super) fn tooltip_log(ui: &mut egui::Ui, lines: &[PreviewLine]) {
    let font = FontId::monospace(crate::conversation::CLI_FONT_SIZE);
    let row_height = ui.fonts_mut(|fonts| fonts.row_height(&font));
    let (panel, _) = ui.allocate_exact_size(
        egui::vec2(
            ui.available_width(),
            lines.len() as f32 * row_height + 2.0 * ACTIVITY_PADDING,
        ),
        Sense::hover(),
    );
    ui.painter().rect_filled(panel, 5, Color32::BLACK);
    paint_activity_lines(ui, panel, lines, font);
}

pub(super) fn draw_card(
    ui: &mut egui::Ui,
    s: &Snapshot,
    c: &Card<'_>,
    accesses: &[ModelAccess],
    rect: Rect,
    card_width: f32,
    activity: Option<(&str, &[PreviewLine])>,
    tooltip_activity: Option<&[PreviewLine]>,
    animate: bool,
    clock: u64,
) -> egui::Response {
    let response = ui
        .interact(
            rect,
            ui.id().with(("flow-task", c.ticket.id)),
            if ordering::movable(s, c.ticket) {
                Sense::click_and_drag()
            } else {
                Sense::click()
            },
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let at = |x, y| rect.min + egui::vec2(x, y);
    // Measure against the stable lane width, never rounded animated edges.
    let content_width = card_width - 2.0 * CARD_INSET;
    let offline = c.offline;
    let status_pill_color = c.color(s);
    let status = c.status(s);
    let border_color = card_border_color(s, c, animate, clock);
    let fill = if response.hovered() || response.has_focus() {
        design::HOVER_FILL
    } else {
        design::tile_fill(design::FLOW_TASK_FILL)
    };
    ui.painter()
        .extend(design::intent_card_shapes(rect, border_color, fill));
    let reference = &c.ticket.key;
    let title = task_intent_text(c.ticket);
    let heading = card_title(ui, reference, &title, card_width);
    let pill_top = CARD_INSET + heading.size().y + 4.0;
    ui.painter().galley(
        at(CARD_INSET, CARD_INSET),
        heading,
        ui.visuals().text_color(),
    );
    design::IntentCardPill::status(
        ui,
        "",
        &status,
        status_pill_color,
        c.status_gear_angle(animate, clock),
        content_width,
    )
    .with_runner(offline)
    .paint(ui, at(CARD_INSET, pill_top));
    let mut status_bottom = pill_top + design::FLOW_PILL_HEIGHT;
    if let Some(detail) = design::card_explanation(&status, &c.explanation) {
        let explanation = explanation_text(ui, detail, card_width);
        let status_top = status_bottom + 4.0;
        status_bottom = status_top + explanation.size().y;
        ui.painter().galley_with_override_text_color(
            at(CARD_INSET, status_top),
            explanation,
            offline.color(status_pill_color),
        );
    }
    if let Some(stats) = design::acceptance_stats(ui, s, c.ticket, content_width) {
        let pos = at(CARD_INSET, status_bottom + 4.0);
        ui.painter().galley(pos, stats, MUTED);
    }
    let actor = offline.name().unwrap_or_else(|| {
        c.merge_activity()
            .map_or_else(|| card_actor(s, c), str::to_owned)
    });
    let profile = c
        .command
        .or_else(|| {
            c.ticket
                .requested_session
                .and_then(|id| s.commands.iter().find(|command| command.id == id))
        })
        .and_then(|command| command.agent_spec.as_ref().map(|agent| &agent.profile))
        .or_else(|| {
            s.projects
                .iter()
                .find(|project| project.id == c.ticket.project_id)
                .map(|project| &project.profile)
        });
    let model = profile
        .filter(|_| !c.ticket.status.is_candidate_phase())
        .and_then(|profile| card_model_label(profile, accesses));
    let metadata = model
        .as_ref()
        .map_or_else(|| actor.clone(), |model| format!("{actor} · {model}"));
    let activity_height = if activity.is_some() {
        activity_height(ui)
    } else {
        0.0
    };
    let milestones = intent_milestones(c.ticket, offline);
    let milestone_rect =
        design::IntentMilestones::rect(rect.right() - CARD_INSET, rect.bottom() - 16.0);
    text(
        ui,
        at(CARD_INSET, rect.height() - 23.0),
        &metadata,
        design::FLOW_CARD_META_SIZE,
        MUTED,
        content_width - design::IntentMilestones::WIDTH - 8.0,
    );
    if let Some((_, activity)) = activity {
        let panel = Rect::from_min_size(
            at(CARD_INSET, rect.height() - 30.0 - activity_height),
            egui::vec2(content_width, activity_height - 6.0),
        );
        ui.painter().rect_filled(panel, 5, Color32::BLACK);
        paint_activity_lines(ui, panel, activity, activity_font());
    }
    milestones.paint(ui, milestone_rect, animate && c.runner_wait.is_none());
    let response = response.on_hover_ui(|ui| {
        let width = (ui.ctx().content_rect().width() - 24.0).clamp(64.0, 440.0);
        ui.set_width(width);
        design::tooltip_title(
            ui,
            if reference.is_empty() {
                crate::tr!("Intent")
            } else {
                reference
            },
        );
        design::IntentCardPill::status(ui, reference, &status, status_pill_color, None, width)
            .with_runner(offline)
            .show(ui);
        design::token_pill(
            ui,
            design::token_label(crate::model::task_tokens(s, c.ticket)).as_deref(),
        );
        ui.add(
            egui::Label::new(
                egui::RichText::new(&c.explanation).color(offline.color(status_pill_color)),
            )
            .wrap(),
        );
        if let Some(activity) = c.merge_activity() {
            ui.label(activity);
        }
        let prompt = task_intent_source(c.ticket);
        let prompt = if prompt.trim().is_empty() {
            c.ticket.title.as_str()
        } else {
            prompt
        };
        design::task_prompt_preview(ui, prompt, TOOLTIP_ROWS);
        ui.horizontal(|ui| {
            let runner_width = ui.available_width() * 0.5;
            let font = egui::TextStyle::Body.resolve(ui.style());
            let runner = ui.painter().layout_job(design::elided_text_job(
                crate::tr!("Runner: {}", actor),
                font.clone(),
                MUTED,
                runner_width,
                1,
            ));
            ui.add(egui::Label::new(runner));
            ui.add(egui::Label::new(design::elided_text_job(
                crate::tr!("Modell: {}", model.as_deref().unwrap_or("—")),
                font,
                MUTED,
                ui.available_width(),
                1,
            )));
        });
        if let Some(activity) = tooltip_activity {
            tooltip_log(ui, activity);
        }
    });
    response.widget_info(|| {
        let label = if reference.is_empty() {
            format!("{status} · {title}")
        } else {
            format!("{reference}: {status} · {title}")
        };
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            format!("{label} · {}", milestones.summary()),
        )
    });
    #[cfg(test)]
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::new(("test-flow-task", c.ticket.id)), rect));
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            egui::Id::new(("test-flow-task-response", c.ticket.id)),
            response.id,
        );
    });
    response
}

pub(crate) fn card_model_label(
    profile: &ExecutionProfile,
    accesses: &[ModelAccess],
) -> Option<String> {
    let id = profile.provider_id.as_str();
    let provider = crate::model_settings::provider_name(accesses, id)
        .or_else(|| (!id.is_empty() && !id.starts_with("factory-")).then_some(id));
    match (profile.model_id.as_str(), provider) {
        ("", provider) => provider.map(str::to_owned),
        (model, Some(provider)) => Some(format!("{model} / {provider}")),
        (model, None) => Some(model.to_owned()),
    }
}

pub(super) fn card_actor(s: &Snapshot, card: &Card<'_>) -> String {
    if card.ticket.status.is_candidate_phase() {
        if !matches!(
            card.ticket.status,
            TicketState::IntegrationCheckPreparing | TicketState::IntegrationCheckRunning
        ) {
            return "Factory".into();
        }
        if let Some(id) = s
            .intent_integration_activity
            .get(&card.ticket.id)
            .and_then(|activity| activity.runner)
        {
            return s
                .runner_names
                .get(&id)
                .cloned()
                .or_else(|| {
                    s.runners
                        .iter()
                        .find(|runner| runner.id == id)
                        .map(|runner| runner.name.clone())
                })
                .unwrap_or_else(|| crate::tr!("Unbekannter Runner").into());
        }
        return "Runner".into();
    }
    let project = s
        .projects
        .iter()
        .find(|project| project.id == card.ticket.project_id);
    if let Some(name) = card.offline.name() {
        return name;
    }
    let runner_id = crate::runner_status::intent_runner(s, card.ticket, card.command)
        .or_else(|| project.and_then(|project| project.setup.as_ref().map(|setup| setup.runner_id)))
        .or_else(|| {
            s.scheduler_policies
                .iter()
                .find(|policy| policy.project_id == card.ticket.project_id)
                .and_then(|policy| {
                    let [id] = policy.runner_ids.as_slice() else {
                        return None;
                    };
                    Some(*id)
                })
        });
    if let Some(id) = runner_id {
        if let Some(name) = s.runner_names.get(&id) {
            return name.clone();
        }
        return s.runners.iter().find(|runner| runner.id == id).map_or_else(
            || crate::tr!("Unbekannter Runner").into(),
            |runner| runner.name.clone(),
        );
    }
    if s.scheduler_policies
        .iter()
        .any(|policy| policy.project_id == card.ticket.project_id && !policy.runner_ids.is_empty())
    {
        "Auto Runner".into()
    } else {
        "Factory".into()
    }
}
