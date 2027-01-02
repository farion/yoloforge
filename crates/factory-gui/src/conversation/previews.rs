use super::*;

pub(crate) fn older_history_control(
    ui: &mut egui::Ui,
    loading: bool,
    blocked: Option<&str>,
) -> bool {
    // Reserve the same row for the link and its ASCII animation.
    let height = line_height(ui) + 8.0;
    transcript_text(ui, |ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), height),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                if loading {
                    if ui.is_rect_visible(ui.max_rect()) {
                        let frame = (ui.input(|i| i.time) * 8.0) as usize % 4;
                        let _spinner = ui
                            .colored_label(MUTED, ["|", "/", "-", "\\"][frame])
                            .on_hover_text(crate::tr!("Ältere Einträge werden gerade geladen."));
                        #[cfg(test)]
                        ui.data_mut(|d| {
                            d.insert_temp(
                                egui::Id::new("test-opencode-older-spinner"),
                                _spinner.rect,
                            )
                        });
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(125));
                    }
                    return false;
                }
                let link = ui
                    .add_enabled(
                        blocked.is_none(),
                        egui::Link::new(crate::tr!("Ältere Einträge laden...")),
                    )
                    .on_disabled_hover_text(blocked.unwrap_or_default());
                #[cfg(test)]
                ui.data_mut(|d| {
                    d.insert_temp(egui::Id::new("test-opencode-older-link"), link.rect)
                });
                link.clicked()
            },
        )
        .inner
    })
    .inner
}

pub(crate) fn restore_history_anchor(
    ui: &mut egui::Ui,
    app: &mut App,
    rows: &[DisplayRow<'_>],
    show_versions: bool,
    visible_top: f32,
    (key, y): (egui::Id, f32),
) {
    let Some(index) = rows
        .iter()
        .position(|row| row.contains_anchor(key, show_versions))
    else {
        return;
    };
    // Measure to the same row at the current width, including any wrapped or
    // expanded content and the disappearing final link.
    let rows_top = ui.next_widget_position().y;
    let mut measure = ui.new_child(egui::UiBuilder::new().id_salt("measure-history-prefix"));
    measure.set_invisible();
    let start = measure.next_widget_position().y;
    for row in &rows[..index] {
        show_display_row(&mut measure, app, row, show_versions, false);
        let height = line_height(&mut measure);
        measure.add_space(height);
    }
    let mut target = rows_top + measure.next_widget_position().y - start;
    if matches!(&rows[index], DisplayRow::Activity(items) if items.iter().any(|item| item.expansion_key() == key))
    {
        show_display_row(&mut measure, app, &rows[index], show_versions, false);
        if let Some(rect) = rows[index].expanded_anchor_rect(&measure, key) {
            target = rows_top + rect.top() - start;
        }
    }
    let delta = target - (visible_top + y);
    if delta.abs() > 0.5 {
        ui.scroll_with_delta_animation(
            egui::vec2(0.0, -delta),
            egui::style::ScrollAnimation::none(),
        );
        ui.ctx()
            .request_discard("keep the OpenCode history anchor visible");
    }
}

pub(crate) fn history_row_anchor(
    ui: &egui::Ui,
    row: &DisplayRow<'_>,
    versions: bool,
    top: f32,
    visible: egui::Rect,
) -> (egui::Id, f32) {
    if let DisplayRow::Activity(items) = row {
        if !ui.data(|data| {
            items.iter().any(|item| {
                data.get_temp::<bool>(item.expansion_key())
                    .unwrap_or_default()
            })
        }) {
            return (row.anchor_key(versions), top - visible.top());
        }
        for item in items {
            if let Some(rect) =
                ui.data(|data| data.get_temp::<egui::Rect>(item.expansion_key().with("rect")))
            {
                if rect.top() <= visible.top() && rect.bottom() > visible.top() {
                    return (item.expansion_key(), rect.top() - visible.top());
                }
            }
        }
    }
    (row.anchor_key(versions), top - visible.top())
}

/// Draw the same transcript row in the session and in the passive text preview.

pub fn show_display_row(
    ui: &mut egui::Ui,
    app: &mut App,
    row: &DisplayRow<'_>,
    versions: bool,
    preview: bool,
) -> bool {
    match row {
        DisplayRow::Original(TranscriptRow::Message(command, entry)) => {
            let row_id = row.anchor_key(versions);
            return ui
                .push_id(row_id, |ui| {
                    message_content(ui, app, *command, entry, versions, None, true, preview)
                        .changed()
                })
                .inner;
        }
        DisplayRow::Original(TranscriptRow::Question(q)) => {
            ui.push_id(("question", q.id), |ui| {
                question(ui, q, (!preview).then_some(app))
            });
        }
        DisplayRow::Original(TranscriptRow::Factory(step)) => {
            let clicked = ui.push_id(step.key(), |ui| step.show(ui)).inner;
            if clicked && !preview {
                if let crate::project_merger_view::TimelineStep::Release(run) = step {
                    crate::releases::output_in_session(app, run.project, run.id);
                    return false;
                }
            }
            if !preview {
                if let crate::project_merger_view::TimelineStep::Handoff(event) = step {
                    if let Some(id) = event.release {
                        if let Some(tab) =
                            app.active_tab.checked_sub(1).and_then(|i| app.tabs.get(i))
                        {
                            if ui
                                .link(crate::tr!("Zugehöriges Release-Log öffnen"))
                                .clicked()
                            {
                                crate::releases::output_in_session(app, tab.project, id);
                            }
                        }
                    }
                }
            }
            return clicked;
        }
        DisplayRow::MessageSlice(command, entry, range, tail) => {
            return ui
                .push_id(("slice", message_identity(entry), range.start), |ui| {
                    message_content(
                        ui,
                        app,
                        *command,
                        entry,
                        false,
                        Some(range.clone()),
                        *tail,
                        preview,
                    )
                    .changed()
                })
                .inner;
        }
        DisplayRow::Activity(items) => return activity_group(ui, items).clicked(),
        DisplayRow::Reasoning(_, text) => {
            ui.scope(|ui| {
                transcript_style(ui);
                log_line(ui, LOG_INSET, |ui| markdown(ui, app, text));
            });
        }
    }
    false
}

impl From<egui::text::LayoutJob> for PreviewLine {
    fn from(job: egui::text::LayoutJob) -> Self {
        Self { job, active: false }
    }
}

pub(super) fn preview_activity_id() -> egui::Id {
    egui::Id::new("preview-activity-rows")
}

pub(crate) fn preview_lines(
    app: &mut App,
    root: CommandId,
    mut entries: Vec<(CommandId, Arc<ArchivedMessage>)>,
    count: usize,
) -> Vec<PreviewLine> {
    fold_turn_outcomes(&mut entries);
    fold_publication_into_footer(&mut entries, app.snapshot.as_deref());
    let history = app
        .tabs
        .iter()
        .filter(|tab| tab.root == root)
        .flat_map(|tab| {
            tab.question_details
                .iter()
                .map(|(id, question)| (*id, question.clone()))
        })
        .collect();
    let mut rows =
        transcript_rows_with_history(entries, app.snapshot.as_deref(), root, None, &history);
    // The card is a passive projection of available transcript content, not a
    // question detail view. A metadata receipt has no text to render and no
    // detail-loading lifecycle here. Keep the original native message/tool rows;
    // render a Factory answer only when its actual details are already available.
    rows.retain(|row| {
        !matches!(row, TranscriptRow::Question(q)
        if crate::model::question_blocks_prompt(q) || crate::model::question_metadata_only(q))
    });
    let rows = display_rows_with_execution(&rows, false, app.snapshot.as_deref());
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    let session_markdown_cache = std::mem::take(&mut app.markdown_cache);
    let mut lines = Vec::new();
    for row in rows.iter().rev() {
        let output = ctx.run(
            egui::RawInput {
                // Collect logical lines, not wraps at the width of the Overview card.
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(160_000.0, 80_000.0),
                )),
                ..Default::default()
            },
            |ctx| {
                ctx.data_mut(|data| data.insert_temp(preview_activity_id(), Vec::<f32>::new()));
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.disable();
                    transcript_style(ui);
                    show_display_row(ui, app, row, false, true);
                });
            },
        );
        let active_rows = ctx
            .data(|data| data.get_temp::<Vec<f32>>(preview_activity_id()))
            .unwrap_or_default();
        let mut fragments = Vec::new();
        for shape in output.shapes {
            if let egui::Shape::Text(text) = shape.shape {
                let mut offset = 0;
                for row in &text.galley.rows {
                    let content = row.text();
                    let end = offset + content.len();
                    if !content.trim().is_empty()
                        && !content
                            .chars()
                            .all(|c| ('\u{e000}'..='\u{f8ff}').contains(&c))
                    {
                        let source = &text.galley.job;
                        let mut job = egui::text::LayoutJob::default();
                        if source.text.get(offset..end) == Some(content.as_str()) {
                            for section in &source.sections {
                                let start = section.byte_range.start.max(offset);
                                let stop = section.byte_range.end.min(end);
                                if start >= stop {
                                    continue;
                                }
                                let mut format = section.format.clone();
                                if format.color == Color32::PLACEHOLDER {
                                    format.color = text.fallback_color;
                                }
                                job.append(&source.text[start..stop], 0.0, format);
                            }
                        } else {
                            job.append(
                                &content,
                                0.0,
                                egui::TextFormat::simple(
                                    FontId::monospace(CLI_FONT_SIZE),
                                    text.fallback_color,
                                ),
                            );
                        }
                        fragments.push((row.rect().translate(text.pos.to_vec2()), job));
                    }
                    offset = end + usize::from(row.ends_with_newline);
                }
            }
        }
        fragments.sort_by(|(a, _), (b, _)| a.center().y.total_cmp(&b.center().y));
        let mut rendered: Vec<Vec<(egui::Rect, egui::text::LayoutJob)>> = Vec::new();
        for (rect, content) in fragments {
            if let Some(line) = rendered
                .last_mut()
                .filter(|line| (rect.center().y - line[0].0.center().y).abs() <= 2.0)
            {
                line.push((rect, content));
            } else {
                rendered.push(vec![(rect, content)]);
            }
        }
        lines.extend(
            rendered
                .into_iter()
                .rev()
                .take(count - lines.len())
                .map(|mut parts| {
                    let active = active_rows
                        .iter()
                        .any(|top| (parts[0].0.top() - top).abs() <= 4.0);
                    parts.sort_by(|(a, _), (b, _)| a.left().total_cmp(&b.left()));
                    let mut line = egui::text::LayoutJob::default();
                    let mut right = f32::INFINITY;
                    for (rect, job) in parts {
                        if rect.left() > right + 1.0
                            && !line.text.ends_with(char::is_whitespace)
                            && !job.text.starts_with(char::is_whitespace)
                        {
                            line.append(
                                " ",
                                0.0,
                                egui::TextFormat::simple(FontId::monospace(CLI_FONT_SIZE), TEXT),
                            );
                        }
                        for section in job.sections {
                            line.append(&job.text[section.byte_range], 0.0, section.format);
                        }
                        right = rect.right();
                    }
                    PreviewLine { job: line, active }
                }),
        );
        if lines.len() == count {
            break;
        }
    }
    app.markdown_cache = session_markdown_cache;
    lines.reverse();
    lines
}

pub(super) fn reviewer_decision(parts: &[Part<'_>]) -> Option<(usize, ReviewerDecision)> {
    let (first, text) = reviewer_text(parts)?;
    Some((first, serde_json::from_str(text.trim()).ok()?))
}

pub(super) fn reviewer_text<'a>(parts: &[Part<'a>]) -> Option<(usize, std::borrow::Cow<'a, str>)> {
    let mut texts = parts
        .iter()
        .enumerate()
        .filter_map(|(index, part)| match part {
            Part::Text(text) => Some((index, *text)),
            _ => None,
        });
    let (first, text) = texts.next()?;
    let text = if let Some((_, next)) = texts.next() {
        // The Runner joins the assistant's text parts with newlines as well.
        let mut joined = format!("{text}\n{next}");
        for (_, text) in texts {
            joined.push('\n');
            joined.push_str(text);
        }
        std::borrow::Cow::Owned(joined)
    } else {
        std::borrow::Cow::Borrowed(text)
    };
    Some((first, text))
}

pub(super) fn show_reviewer_decision(ui: &mut egui::Ui, decision: &ReviewerDecision) {
    use egui_phosphor::regular::{CHECK_CIRCLE, WARNING_CIRCLE};
    let (label, icon, color) = match decision {
        ReviewerDecision::RequestSnapshot {} => (
            crate::tr!("Review-Snapshot angefordert"),
            egui_phosphor::regular::CLOCK,
            BLUE,
        ),
        ReviewerDecision::ApproveStop { .. } => {
            (crate::tr!("Stopp bestätigt"), CHECK_CIRCLE, GREEN)
        }
        ReviewerDecision::Approve { .. } => (crate::tr!("Freigegeben"), CHECK_CIRCLE, GREEN),
        ReviewerDecision::ApproveDecision { .. } => {
            (crate::tr!("Entscheidung freigegeben"), CHECK_CIRCLE, GREEN)
        }
        ReviewerDecision::Rework { .. } => {
            (crate::tr!("Nacharbeit erforderlich"), WARNING_CIRCLE, AMBER)
        }
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(icon).size(15.0).color(color));
        ui.label(RichText::new(label).monospace().strong().color(color));
    });
    let nonblank = |text: &&str| !text.trim().is_empty();
    match decision {
        ReviewerDecision::RequestSnapshot {} => {}
        ReviewerDecision::Approve { no_change_reason } => {
            if let Some(reason) = no_change_reason.as_deref().filter(nonblank) {
                read_text(ui, reason, true);
            }
        }
        ReviewerDecision::ApproveDecision { no_change_reason }
        | ReviewerDecision::ApproveStop { no_change_reason } => {
            if !no_change_reason.trim().is_empty() {
                read_text(ui, no_change_reason, true);
            }
        }
        ReviewerDecision::Rework {
            problem,
            evidence,
            followup,
        } => {
            if let Some(problem) = problem.as_deref().filter(nonblank) {
                ui.push_id("problem", |ui| read_text(ui, problem, true));
            }
            if let Some(evidence) = evidence.as_deref().filter(nonblank) {
                ui.push_id("evidence", |ui| {
                    read_text(ui, &crate::tr!("Beleg: {}", evidence), true)
                });
            }
            if !followup.trim().is_empty() {
                ui.push_id("followup", |ui| {
                    read_text(ui, &crate::tr!("Gewünschte Änderung: {}", followup), true)
                });
            }
        }
    }
}
