use super::*;

pub fn line_height(ui: &egui::Ui) -> f32 {
    ui.fonts_mut(|fonts| fonts.row_height(&FontId::monospace(CLI_FONT_SIZE)))
}

pub(crate) fn activity_glyph_width(ui: &egui::Ui, font: &FontId) -> f32 {
    ui.fonts_mut(|fonts| fonts.glyph_width(font, ' '))
}

pub(super) fn activity_trail_age(head: usize, index: usize) -> usize {
    (head + ACTIVITY_RING.len() - index) % ACTIVITY_RING.len()
}

pub(crate) fn paint_activity_spinner(
    ui: &egui::Ui,
    painter: &egui::Painter,
    top: egui::Pos2,
    width: f32,
    height: f32,
) {
    let cell = egui::Rect::from_min_size(top, egui::vec2(width, height));
    if !ui.is_rect_visible(cell) {
        return;
    }
    // The Overview projects logical text lines offscreen and animates them only when painted.
    if ui.data_mut(|data| {
        let Some(mut rows) = data.get_temp::<Vec<f32>>(preview_activity_id()) else {
            return false;
        };
        rows.push(top.y);
        data.insert_temp(preview_activity_id(), rows);
        true
    }) {
        return;
    }
    let tick = ACTIVITY_TICK_MS as f64 / 1000.0;
    let frame = ui.input(|input| input.time) / tick;
    let head = frame.floor() as usize % ACTIVITY_RING.len();
    // Slot widths differ between group, tool and task headers. They control
    // placement, not icon size: always use the compact monospace-cell format.
    let glyph_width = activity_glyph_width(ui, &FontId::monospace(CLI_FONT_SIZE));
    let step = (width.min(glyph_width) / 2.0).min(height / 3.0);
    for (index, (x, y)) in ACTIVITY_RING.into_iter().enumerate() {
        let center = cell.center() + egui::vec2((x - 0.5) * step, (y - 1.0) * step);
        painter.rect_filled(
            egui::Rect::from_center_size(center, egui::Vec2::splat(step * 0.72)),
            0,
            design::WORK_INDICATOR_COLORS[activity_trail_age(head, index)],
        );
    }
    if design::animations_enabled(ui.ctx()) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(
                (1.0 - frame.fract()) * tick,
            ));
    }
}

pub(crate) fn activity_prefix<T>(
    ui: &mut egui::Ui,
    active: bool,
    content: impl FnOnce(&mut egui::Ui) -> T,
) -> T {
    if !active {
        return content(ui);
    }
    ui.horizontal_top(|ui| {
        let width = activity_glyph_width(ui, &FontId::monospace(CLI_FONT_SIZE));
        let height = line_height(ui);
        ui.spacing_mut().item_spacing.x = width;
        let (cell, response) =
            ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Label,
                true,
                crate::tr!("OpenCode arbeitet"),
            )
        });
        paint_activity_spinner(ui, ui.painter(), cell.min, width, height);
        content(ui)
    })
    .inner
}

impl WorkingIndicator {
    pub(super) const COUNT: usize = 8;

    pub(crate) fn reserve(ui: &mut egui::Ui) -> Self {
        let height = line_height(ui);
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(Self::COUNT as f32 * 10.0, height),
            egui::Sense::hover(),
        );
        Self(ui.painter().with_clip_rect(rect), response, false)
    }

    pub(crate) fn with_offline(mut self, offline: bool) -> Self {
        self.2 = offline;
        self
    }

    pub(crate) fn paint(self, active: bool) {
        let Self(painter, response, offline) = self;
        let rect = response.rect;
        let ctx = &response.ctx;
        let now = ctx.input(|input| input.time);
        let id = response.id.with("working-since");
        let time = ctx.data_mut(|data| {
            if active {
                now - *data.get_temp_mut_or_insert_with(id, || now)
            } else {
                data.remove::<f64>(id);
                0.0
            }
        });
        let count = Self::COUNT;
        // The whole wave leaves the row before the next pass starts
        // in the opposite direction. Inactive positions are small dots.
        let trail = crate::design::WORK_INDICATOR_COLORS;
        let width = trail.len();
        let pass = (count + width - 1) as f64 * 0.05;
        let right_pause = 0.22;
        let left_pause = 0.45;
        let turn = pass + right_pause;
        let phase = time.rem_euclid(turn + pass + left_pause);
        let moving_right = phase < turn;
        let (elapsed, pause) = if moving_right {
            (phase, right_pause)
        } else {
            (phase - turn, left_pause)
        };
        let head = (elapsed / 0.05).floor() as usize;
        let idle = ((elapsed - pass) / pause).clamp(0.0, 1.0) as f32;
        let dot = crate::design::WORK_INDICATOR_DOT.gamma_multiply(1.0 - idle * 0.35);
        for index in 0..count {
            let position = if moving_right {
                index
            } else {
                count - 1 - index
            };
            let color = active
                .then(|| {
                    head.checked_sub(position)
                        .and_then(|age| trail.get(age))
                        .copied()
                })
                .flatten();
            painter.rect_filled(
                egui::Rect::from_center_size(
                    egui::pos2(rect.left() + 5.0 + index as f32 * 10.0, rect.center().y),
                    egui::Vec2::splat(if color.is_some() { 8.0 } else { 3.0 }),
                ),
                0,
                if offline && color.is_some() {
                    crate::app::MUTED
                } else {
                    color.unwrap_or(dot)
                },
            );
        }
        if active
            && painter.is_visible()
            && painter.clip_rect().is_positive()
            && design::animations_enabled(ctx)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        if active {
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Label,
                    true,
                    crate::tr!("OpenCode arbeitet"),
                )
            });
        }
        #[cfg(test)]
        ctx.data_mut(|data| {
            data.insert_temp(egui::Id::new("test-opencode-working"), (rect, active))
        });
    }
}

pub fn current_turn_ended(
    entries: &[std::sync::Arc<ArchivedMessage>],
    positions: Option<&BTreeMap<String, u64>>,
) -> bool {
    current_turn_outcome(entries, positions).is_some()
}

pub(crate) fn current_turn_outcome<'a>(
    entries: &'a [std::sync::Arc<ArchivedMessage>],
    positions: Option<&BTreeMap<String, u64>>,
) -> Option<&'a str> {
    // An archive can include older turns from the same OpenCode session.
    // Only a terminal event after the latest user prompt ends this turn.
    entries
        .iter()
        .filter_map(|entry| {
            let message = &entry.message;
            let position = message["id"]
                .as_str()
                .and_then(|id| positions.and_then(|p| p.get(id)))
                .copied()
                .unwrap_or(entry.sequence);
            match message["type"].as_str().or(message["role"].as_str()) {
                Some("user") => Some((position, None)),
                Some("idle")
                    if matches!(
                        message["outcome"].as_str(),
                        Some("error" | "failed" | "succeeded" | "interrupted")
                    ) =>
                {
                    Some((position, message["outcome"].as_str()))
                }
                _ => None,
            }
        })
        .max_by_key(|(sequence, _)| *sequence)
        .and_then(|(_, outcome)| outcome)
}

impl ExecutionOutcome {
    pub(crate) fn show(self, ui: &mut egui::Ui, app: &mut App) {
        if self.factory_failure {
            transcript_block(ui, FACTORY_FAILURE_BACKGROUND, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(egui_phosphor::regular::WARNING_CIRCLE).color(self.color),
                    );
                    ui.label(
                        RichText::new(format!("Factory · {}", self.label))
                            .monospace()
                            .color(self.color),
                    );
                });
                if let Some(reason) = self.fallback {
                    ui.add(
                        egui::Label::new(RichText::new(reason).monospace())
                            .wrap()
                            .selectable(true),
                    );
                }
            });
            return;
        }
        transcript_text(ui, |ui| {
            if let Some(summary) = self.fallback {
                markdown(ui, app, &summary);
                let height = line_height(ui);
                ui.add_space(height);
            }
            if !self.hide_label {
                ui.label(RichText::new(self.label).monospace().color(self.color));
            }
        });
    }
}

pub(crate) fn factory_error(ui: &mut egui::Ui, detail: &str) {
    transcript_block(ui, FACTORY_FAILURE_BACKGROUND, |ui| {
        ui.add(
            egui::Label::new(RichText::new(detail).monospace().color(RED))
                .wrap()
                .selectable(true),
        );
    });
}

pub(crate) fn execution_outcome(
    command: &RunnerCommand,
    entries: &[std::sync::Arc<ArchivedMessage>],
    published: bool,
) -> Option<ExecutionOutcome> {
    let progress = match &command.result {
        Some(CommandOutput::Agent { agent }) => Some(agent),
        _ => command.agent_progress.as_ref(),
    };
    let (label, color) = match command.state {
        CommandState::Pending | CommandState::Accepted => return None,
        CommandState::Succeeded if published => (crate::tr!("Abgeschlossen"), GREEN),
        CommandState::Succeeded if review_snapshot_retry_pending(command) => (
            crate::tr!("Arbeitsstand erhalten · Git-Schritt nicht abgeschlossen"),
            AMBER,
        ),
        _ if command_publication_blocked(command) => (crate::tr!("Übernahme blockiert"), RED),
        _ if progress.is_some_and(|p| p.phase == AgentPhase::Interrupted) => {
            (crate::tr!("Unterbrochen"), AMBER)
        }
        _ if progress.is_some_and(|p| p.phase == AgentPhase::Failed) => {
            (crate::tr!("Fehlgeschlagen"), RED)
        }
        CommandState::Failed => (crate::tr!("Fehlgeschlagen"), RED),
        CommandState::Succeeded => (crate::tr!("Abgeschlossen"), GREEN),
    };
    // The result and the transcript arrive separately. Use the confirmed answer
    // until the same assistant text is available in the archive. The command
    // result already confirms success; a delayed native finish projection must
    // not cause the exact same answer to be painted a second time.
    let failure = command_publication_blocked(command)
        || command.state == CommandState::Failed
        || progress
            .is_some_and(|p| matches!(p.phase, AgentPhase::Failed | AgentPhase::Interrupted));
    let fallback = progress.filter(|p| failure || (command.state == CommandState::Succeeded && p.phase == AgentPhase::Succeeded))
        .map(|p| {
            let summary = p.summary.trim();
            let factory_executor = command.runner_id.to_string() == FACTORY_EXECUTOR_ID;
            let reviewed_submission = direct_merge_source(command).is_some()
                || command.agent_spec.as_ref().is_some_and(|s| s.role == APPROVED_PUBLICATION_ROLE);
            if !failure && ((factory_executor || reviewed_submission) && summary == INTEGRATION_WAITING_NOTE
                || factory_executor && summary == MERGER_HANDOFF_SUMMARY) {
                // This is a Factory receipt, not an assistant reply. The project
                // timeline shows the actual handoff and subsequent integration.
                std::borrow::Cow::Borrowed("")
            } else if command_publication_blocked(command) {
                summary.lines().skip_while(|line| line.starts_with("[yoloforge:")).collect::<Vec<_>>().join("\n").into()
            } else if summary.starts_with(PUBLICATION_PREPARED_PREFIX) {
                std::borrow::Cow::Borrowed(summary.split_once("\n\nAgentenergebnis:\n").map_or("", |(_, answer)| answer.trim()))
            } else {
                std::borrow::Cow::Borrowed(summary)
            }
        })
        .filter(|summary| !summary.is_empty() && !entries.iter().any(|entry| {
            let message = &entry.message;
            if failure {
                return !message["error"].is_null() && (error_message(&message["error"]) == summary.as_ref()
                    || message["error"]["message"].as_str() == Some(summary.as_ref()));
            }
            if message["type"].as_str().or(message["role"].as_str()) != Some("assistant")
                || !message["error"].is_null()
            {
                return false;
            }
            let text = parts(message).into_iter().filter_map(|part| match part {
                Part::Text(text) => Some(text),
                _ => None,
            }).collect::<Vec<_>>().join("\n");
            let text = text.trim();
            !text.is_empty() && (summary.contains(text) || text.starts_with(summary.as_ref()))
        }))
        .map(|summary| match summary.as_ref() {
            WORKSPACE_SCRATCH_WRITE_FAILURE => crate::tr!(
                "Git konnte bei der Workspace-Prüfung nicht schreiben: Speicherplatz oder Schreiblimit erschöpft. Der Prompt wurde nicht an OpenCode gesendet."
            ).into(),
            WORKSPACE_IDENTITY_FAILURE => crate::tr!(
                "Der Runner konnte den Worktree dieser Session nicht verifizieren. Der Prompt wurde nicht an OpenCode gesendet."
            ).into(),
            _ if summary.starts_with(SESSION_STOPPED_PREFIX) =>
                summary.lines().skip(1).collect::<Vec<_>>().join("\n"),
            _ => summary.into_owned(),
        });
    // The assistant footer already reports whether the worktree was integrated.
    let hide_label =
        label == crate::tr!("Abgeschlossen") || command_publication_unconfirmed(command);
    if hide_label && fallback.is_none() {
        return None;
    }
    Some(ExecutionOutcome {
        label,
        color,
        factory_failure: failure && fallback.is_some(),
        fallback,
        hide_label,
    })
}

pub(super) fn empty_user(message: &Value) -> bool {
    message["type"].as_str().or(message["role"].as_str()) == Some("user")
        && message["error"].is_null()
        && message[ARCHIVE_FILES_KEY]
            .as_array()
            .is_none_or(Vec::is_empty)
        && !has_archive_inline_files(message)
        && parts(message).iter().all(|part| {
            matches!(part,
            Part::Text(text) | Part::Reasoning(text) if text.trim().is_empty())
        })
}

pub(super) fn error_message(error: &Value) -> &str {
    let message = error["message"]
        .as_str()
        .or_else(|| error["data"]["message"].as_str())
        .or_else(|| error.as_str())
        .filter(|msg| !msg.is_empty());
    match message {
        // An older Factory reported HTTP 200 as a rejection when the body
        // didn't have the expected streaming content type.
        Some("Model provider rejected the request (HTTP 200)") => {
            crate::tr!("ChatGPT hat keinen Modell-Stream geliefert.")
        }
        Some(message) => message,
        None => crate::tr!("OpenCode hat die Ausführung mit einem Fehler beendet."),
    }
}
