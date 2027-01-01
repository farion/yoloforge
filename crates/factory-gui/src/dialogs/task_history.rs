use super::*;

impl TaskDialog {
    pub(crate) fn receive_history(
        &mut self,
        before: Option<u64>,
        result: Result<TaskHistoryPage, String>,
    ) {
        self.history.loading = false;
        match result {
            Ok(page) => {
                self.history.error = None;
                let empty = self.history.entries.is_empty();
                let oldest = self.history.entries.last().map(|e| e.sequence);
                self.history.entries.extend(page.entries);
                self.history
                    .entries
                    .sort_by_key(|entry| std::cmp::Reverse(entry.sequence));
                self.history.entries.dedup_by_key(|entry| entry.sequence);
                if before.is_some() || empty {
                    self.history.next_before = page.next_before;
                } else if let (Some(oldest), Some(next_before)) = (oldest, page.next_before) {
                    // If the newest page jumped over our cached timeline, reset
                    // older pagination so there is no invisible gap.
                    if next_before > oldest {
                        self.history
                            .entries
                            .retain(|entry| entry.sequence >= next_before);
                        self.history.next_before = Some(next_before);
                    }
                }
            }
            Err(error) => self.history.error = Some(error),
        }
    }

    pub(super) fn show_history(&mut self, ui: &mut egui::Ui, app: &mut App) -> bool {
        let Some(id) = self.draft.ticket else {
            return false;
        };
        if self.draft.server != app.server
            || app.snapshot.as_ref().is_some_and(|snapshot| {
                snapshot.tickets.iter().any(|ticket| {
                    ticket.id == id && task_bucket(snapshot, ticket) == TaskBucket::Draft
                })
            })
        {
            return false;
        }
        ui.add_space(8.0);
        ui.separator();
        design::section_heading(ui, crate::tr!("Verlauf"));
        self.show_history_body(ui, app, false)
    }

    pub(super) fn show_history_body(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        standalone: bool,
    ) -> bool {
        let Some(ticket) = self.draft.ticket else {
            return false;
        };
        if self.draft.server != app.server {
            return false;
        }
        let cursor = app.snapshot.as_ref().map_or(0, |s| s.event_cursor);
        if app.online
            && !self.history.loading
            && self.history.error.is_none()
            && self.history.cursor != Some(cursor)
        {
            self.history.loading = true;
            self.history.cursor = Some(cursor);
            app.backend.task_history(self.id, ticket, None);
        }
        ui.scope(|ui| {
            let mut font = egui::TextStyle::Body.resolve(ui.style());
            font.size += 1.0;
            ui.style_mut()
                .text_styles
                .insert(egui::TextStyle::Body, font);
            self.show_history_entries(ui, app, ticket, standalone)
        })
        .inner
    }

    pub(super) fn show_history_entries(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        ticket: TicketId,
        standalone: bool,
    ) -> bool {
        let snapshot = app.snapshot.clone();
        let intent = snapshot
            .as_ref()
            .and_then(|s| s.tickets.iter().find(|t| t.id == ticket));
        let mut linked = std::collections::BTreeSet::new();
        if let Some((s, intent)) = snapshot.as_deref().zip(intent) {
            if self.read_only && intent.execution_command.is_none() {
                let status = task_display_status(s, intent);
                history_line(
                    ui,
                    intent.updated_unix_ms,
                    status,
                    crate::runner_status::Offline::intent(s, intent)
                        .color(crate::views::status_color(status)),
                );
            }
            if let Some(reason) = task_runner_blocker(s, intent) {
                design::routing_note_spacing(ui);
                history_line(
                    ui,
                    intent.updated_unix_ms,
                    reason,
                    crate::runner_status::Offline::intent(s, intent).color(AMBER),
                );
            }
            // The current execution and queued/running review should be reachable
            // even before the paginated journal has returned.
            if self.read_only {
                for c in s.commands.iter().rev().filter(|c| {
                    Some(c.id) == intent.execution_command
                        || (matches!(c.state, CommandState::Pending | CommandState::Accepted)
                            && c.agent_spec
                                .as_ref()
                                .is_some_and(|a| a.review_of == Some(ticket)))
                }) {
                    if self
                        .history
                        .entries
                        .iter()
                        .any(|entry| entry.command_id == Some(c.id))
                    {
                        continue;
                    }
                    linked.insert(c.id);
                    if self.show_intent_run(ui, app, c, None, standalone) {
                        return true;
                    }
                }
            }
        }
        let mut entries = self
            .history
            .entries
            .iter()
            .filter(|entry| entry.message != DISCUSSION_OPEN_NOTE)
            .peekable();
        if entries.peek().is_none() {
            if let Some((s, ticket, note)) = snapshot
                .as_deref()
                .zip(intent)
                .and_then(|(s, t)| visible_routing_note(t).map(|note| (s, t, note)))
            {
                design::routing_note_spacing(ui);
                history_line(
                    ui,
                    ticket.updated_unix_ms,
                    note,
                    crate::runner_status::Offline::intent(s, ticket).color(
                        crate::views::intent_wait_color(
                            ticket.status,
                            ticket.state_changed_unix_ms,
                        ),
                    ),
                );
            } else if app.online && !self.history.loading && self.history.error.is_none() {
                ui.colored_label(MUTED, crate::tr!("Noch keine Einträge."));
            }
        }
        for entry in entries {
            let open = ui.push_id(entry.sequence, |ui| {
                if let Some(order) = entry.factory_order {
                    return crate::conversation::factory_order_block(ui, |ui| {
                        use factory_protocol::FactoryOrderKind::*;
                        ui.colored_label(
                            crate::app::PURPLE,
                            match order {
                                Prompt => crate::tr!("Factory-Auftrag · Prompt"),
                                Deterministic => crate::tr!("Factory-Auftrag · deterministisch"),
                            },
                        );
                        history_line(
                            ui,
                            entry.created_unix_ms,
                            crate::i18n::label(&entry.message),
                            ui.visuals().text_color(),
                        );
                        if let Some(c) = entry
                            .command_id
                            .filter(|id| self.read_only && linked.insert(*id))
                            .and_then(|id| snapshot.as_ref()?.commands.iter().find(|c| c.id == id))
                            .filter(|c| c.kind == CommandKind::RunAgent)
                        {
                            return self.show_intent_run(ui, app, c, Some(entry), standalone);
                        }
                        false
                    })
                    .inner;
                }
                if self.read_only {
                    if let Some(c) = entry
                        .command_id
                        .filter(|id| linked.insert(*id))
                        .and_then(|id| snapshot.as_ref()?.commands.iter().find(|c| c.id == id))
                    {
                        return self.show_intent_run(ui, app, c, Some(entry), standalone);
                    }
                }
                let level = if entry.level == TaskHistoryLevel::Info {
                    task_routing_level(&entry.message)
                } else {
                    entry.level
                };
                let message = crate::i18n::label(&entry.message);
                let color = if matches!(
                    entry.message.as_str(),
                    "Merger eingereiht" | "Git Merge eingereiht"
                ) {
                    crate::views::status_color(message)
                } else {
                    design::history_color(level, ui.visuals().text_color())
                };
                history_line(ui, entry.created_unix_ms, message, color);
                false
            });
            if open.inner {
                return true;
            }
        }
        if !app.online {
            return false;
        }
        if self.history.loading {
            if self.read_only {
                ui.label(crate::tr!("Verlauf wird geladen …"));
            }
        } else if self.history.error.is_some() {
            if design::button(
                ui,
                egui::Button::new(crate::tr!("Verlauf erneut laden")),
                None,
            )
            .clicked()
            {
                self.history.error = None;
                self.history.cursor = None;
            }
        } else if let Some(before) = self.history.next_before {
            if design::button(
                ui,
                egui::Button::new(crate::tr!("Ältere Einträge laden")),
                None,
            )
            .clicked()
            {
                self.history.loading = true;
                app.backend.task_history(self.id, ticket, Some(before));
            }
        }
        false
    }

    pub(super) fn show_intent_run(
        &self,
        ui: &mut egui::Ui,
        app: &mut App,
        c: &RunnerCommand,
        entry: Option<&TaskHistoryEntry>,
        standalone: bool,
    ) -> bool {
        ui.push_id(c.id, |ui| {
            ui.horizontal_top(|ui| {
                ui.colored_label(
                    MUTED,
                    timestamp(entry.map_or(c.created_unix_ms, |entry| entry.created_unix_ms)),
                );
                let stage = intent_run_stage(c);
                let attempt = || {
                    app.snapshot.as_deref().and_then(|s| {
                        let ticket = s.tickets.iter().find(|t| Some(t.id) == self.draft.ticket)?;
                        intent_stage_attempt(s, ticket, c, stage)
                    })
                };
                let title = match stage {
                    "Discussion" => crate::tr!("Diskussion").into(),
                    "Git Merge" => crate::tr!("Git Merge").into(),
                    "Implementer" => crate::tr!("Implementierung").into(),
                    "Integrator" => attempt()
                        .map_or_else(|| stage.into(), |n| crate::tr!("Integrator Versuch {}", n)),
                    _ => intent_run_role(c).into(),
                };
                ui.strong(title);
                let pending_merger = app
                    .snapshot
                    .as_deref()
                    .and_then(|s| merger_pending_status(s, c));
                let (summary, color) = if let Some(status) = pending_merger {
                    (status.to_owned(), crate::views::status_color(status))
                } else {
                    let (summary, level) = intent_run_summary(c, entry);
                    let color = level.map_or_else(
                        || crate::views::status_color(command_status(c)),
                        |level| design::history_color(level, ui.visuals().text_color()),
                    );
                    (summary, color)
                };
                let color = app
                    .snapshot
                    .as_deref()
                    .and_then(|s| {
                        s.tickets
                            .iter()
                            .find(|t| Some(t.id) == self.draft.ticket)
                            .map(|t| crate::runner_status::Offline::intent(s, t).color(color))
                    })
                    .unwrap_or(color);
                let link = (app.online && c.kind == CommandKind::RunAgent).then(|| {
                    if standalone {
                        crate::tr!("Anzeigen")
                    } else {
                        crate::tr!("OpenCode anzeigen")
                    }
                });
                let font = egui::TextStyle::Body.resolve(ui.style());
                let link_space = link.map_or(0.0, |text| {
                    ui.fonts_mut(|fonts| {
                        fonts
                            .layout_no_wrap(text.into(), font.clone(), color)
                            .size()
                            .x
                    }) + ui.spacing().item_spacing.x
                });
                let job = design::elided_text_job(
                    design::elide_first_line(&summary, 88),
                    font,
                    color,
                    (ui.available_width() - link_space).max(0.0),
                    1,
                );
                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                ui.label(galley).on_hover_text(summary);
                if let Some(link) = link {
                    let open = ui.link(link);
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new(("test-intent-run-open", c.id)), open.rect)
                    });
                    if open.clicked() {
                        if let Some(ticket) = self.draft.ticket.filter(|_| standalone) {
                            app.view_intent_run(ticket, Some(c.id));
                        } else {
                            app.open_intent_execution(self.draft.project, c.session_root(), c.id);
                        }
                        return true;
                    }
                }
                false
            })
            .inner
        })
        .inner
    }

    pub(super) fn show_read_only_body(&mut self, ui: &mut egui::Ui, app: &mut App) -> bool {
        if !self.payloads_complete {
            if let Some(ticket) = app
                .snapshot
                .as_ref()
                .and_then(|s| app.ticket_for_view(s, self.draft.ticket?))
                .cloned()
            {
                let data = app.task_data(&ticket);
                let source = data.as_deref().unwrap_or(&ticket);
                self.draft.revision = source.revision;
                self.draft.prompt = source
                    .prompt
                    .clone()
                    .unwrap_or_else(|| source.description.clone());
                self.draft.images = source.images.clone();
                self.draft.clipboard_images.clear();
                self.draft.files = source.files.clone();
                self.draft.requested_session = source.requested_session;
                self.payloads_complete = data.is_some();
            }
        }
        if !self.payloads_complete && app.online {
            let blocked = match self.draft.ticket {
                None => Some(crate::tr!(
                    "Kein gespeicherter Intent zum Nachladen vorhanden."
                )),
                Some(id) => app
                    .task_loading
                    .contains_key(&id)
                    .then_some(crate::tr!("Anhänge werden bereits geladen.")),
            };
            if design::button(
                ui,
                egui::Button::new(crate::tr!("Anhänge erneut laden")),
                blocked,
            )
            .clicked()
            {
                if let Some(id) = self.draft.ticket {
                    app.task_errors.remove(&id);
                }
            }
        }
        if !self.draft.images.is_empty() || !self.draft.files.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for (i, image) in self.draft.images.iter().enumerate() {
                    let detail = if self.payloads_complete {
                        design::attachment_details(&image.mime, &image.data)
                    } else {
                        crate::tr!(
                            "{} · vollständige Anhangdaten noch nicht verfügbar",
                            image.mime
                        )
                    };
                    design::attachment_preview_tile(ui, &image.name, &detail, |ui| {
                        if self.payloads_complete {
                            app.image_thumbnail(
                                ui,
                                format!(
                                    "task-view/{:?}/{}/{i}",
                                    self.draft.ticket, self.draft.revision.0
                                ),
                                image,
                                design::ATTACHMENT_SIZE - egui::vec2(8.0, 8.0),
                            )
                        } else {
                            ui.label(egui::RichText::new(egui_phosphor::regular::IMAGE).size(32.0))
                        }
                    });
                }
                for file in &self.draft.files {
                    let detail = if self.payloads_complete {
                        design::attachment_details(&file.mime, &file.data)
                    } else {
                        crate::tr!(
                            "{} · vollständige Anhangdaten noch nicht verfügbar",
                            file.mime
                        )
                    };
                    design::attachment_preview_tile(ui, &file.name, &detail, |ui| {
                        if self.payloads_complete {
                            design::file_thumbnail(ui, file)
                        } else {
                            ui.label(egui::RichText::new(egui_phosphor::regular::FILE).size(32.0))
                        }
                    });
                }
            });
        }
        design::task_prompt_read_only(ui, &self.draft.prompt, 3);
        self.show_run_assignment(ui, app);
        self.show_history(ui, app)
    }

    pub(super) fn show_run_assignment(&mut self, ui: &mut egui::Ui, app: &mut App) {
        let Some(id) = self.draft.ticket else { return };
        if app.models.managed() && app.online && self.draft.server == app.server {
            self.model.load(app, &format!("/v1/tasks/{id}/models"));
        }
        let snapshot = app.snapshot.as_deref();
        let ticket = snapshot.and_then(|s| s.tickets.iter().find(|t| t.id == id));
        let command = snapshot.zip(ticket).and_then(|(s, t)| task_command(s, t));
        let model = self
            .model
            .value
            .as_ref()
            .and_then(Option::as_ref)
            .and_then(|models| models.implementer.clone())
            .or_else(|| {
                let profile = &command?.agent_spec.as_ref()?.profile;
                (!profile.model_id.is_empty()).then(|| factory_protocol::models::ModelSelection {
                    access_id: profile.provider_id.clone(),
                    model_id: profile.model_id.clone(),
                })
            });
        if let Some(model) = model {
            let accesses = app
                .models
                .factory
                .value
                .as_ref()
                .map_or(&[][..], |catalog| catalog.accesses.as_slice());
            let text = crate::tr!("Modell: {}", crate::model_settings::label(accesses, &model));
            ui.add(egui::Label::new(&text).truncate())
                .on_hover_text(text);
        }
        let assigned = command.or_else(|| {
            let root = ticket?.requested_session?;
            snapshot?.commands.iter().find(|c| c.id == root)
        });
        let runner = assigned
            .map(|c| c.runner_id)
            .or_else(|| ticket?.requested_runner)
            .map_or("Auto Runner", |id| {
                snapshot
                    .and_then(|s| s.runners.iter().find(|r| r.id == id))
                    .map_or(crate::tr!("Runner nicht verfügbar"), |r| r.name.as_str())
            });
        let marked = snapshot
            .zip(ticket)
            .and_then(|(s, t)| crate::runner_status::Offline::intent(s, t).name());
        let text = crate::tr!(
            "Zuordnung: {title}",
            title = marked.as_deref().unwrap_or(runner)
        );
        let detail = snapshot.zip(assigned).map_or_else(
            || text.clone(),
            |(s, c)| format!("{text}\n{}", session_title(s, c)),
        );
        ui.add(egui::Label::new(text).truncate())
            .on_hover_text(detail);
    }
}
