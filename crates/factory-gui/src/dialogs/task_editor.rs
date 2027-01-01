use super::*;

impl TaskDialog {
    pub(super) fn show_layout(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        height: f32,
        modal_id: egui::Id,
    ) -> bool {
        let expanded = !self.read_only && self.advanced;
        let show_execution_options =
            expanded && (app.online && app.models.managed() || self.has_runner_choice(app));
        let rows = if show_execution_options {
            3.0
        } else if expanded {
            2.0
        } else {
            1.0
        };
        let footer_height = rows * ui.spacing().interact_size.y
            + (rows + 1.0) * ui.spacing().item_spacing.y
            + if expanded { 44.0 } else { 20.0 };
        let body = egui::ScrollArea::vertical()
            .id_salt((modal_id, "body"))
            .max_height((height - footer_height).max(40.0))
            .auto_shrink([false, true])
            .show(ui, |ui| self.show_body(ui, app));
        ui.separator();
        let close = if self.read_only {
            body.inner
                || ui
                    .horizontal(|ui| self.show_footer(ui, app, false, false))
                    .inner
        } else {
            self.show_footer(ui, app, body.inner, show_execution_options)
        };
        #[cfg(test)]
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                modal_id.with("test-body-scroll"),
                (
                    egui::Rect::from_min_size(
                        body.inner_rect.min,
                        egui::vec2(
                            body.inner_rect.width(),
                            body.inner_rect.height().min(body.content_size.y),
                        ),
                    ),
                    body.content_size,
                ),
            )
        });
        close
    }

    pub(crate) fn persist(&self, app: &mut App) {
        if self.read_only {
            return;
        }
        // The saved local draft is still the authoritative unsent input while
        // the fresh server payload/model is being compared with its baseline.
        if self.restoring_draft {
            return;
        }
        if let Some((direct, _, _)) = self.direct_conversion {
            let proposal = self.direct_action.as_ref().map(|key| key.2.clone());
            app.settings.direct_intent_drafts.retain(|d| {
                d.direct != direct || d.draft.server != self.draft.server || d.proposal != proposal
            });
            if !self
                .request
                .is_some_and(|id| app.responses.get(&id).is_some_and(Result::is_ok))
            {
                app.settings
                    .direct_intent_drafts
                    .push(crate::persistence::DirectIntentDraft {
                        direct,
                        proposal,
                        draft: self.draft.clone(),
                    });
            }
            app.settings_dirty = true;
            return;
        }
        if let Some(id) = self.local_task {
            if !self.local_done {
                if let Some(task) = app.settings.offline_tasks.iter_mut().find(|t| t.id == id) {
                    task.edit = Some(self.draft.clone());
                    app.settings_dirty = true;
                }
            }
            return;
        }
        if self.session_prompt {
            app.settings.session_prompts.retain(|saved| {
                saved.draft.server != self.draft.server
                    || saved.draft.requested_session != self.draft.requested_session
            });
            if self
                .request
                .is_some_and(|id| app.responses.get(&id).is_some_and(Result::is_ok))
            {
                app.settings_dirty = true;
                return;
            }
            if !self.draft.prompt.is_empty()
                || !self.draft.images.is_empty()
                || !self.draft.files.is_empty()
                || self.request.is_some()
            {
                app.settings
                    .session_prompts
                    .push(crate::persistence::SessionPromptDraft {
                        id: self.id,
                        draft: self.draft.clone(),
                    });
            }
            app.settings_dirty = true;
            return;
        }
        app.settings.task_drafts.retain(|d| {
            !(d.server == self.draft.server
                && d.project == self.draft.project
                && d.ticket == self.draft.ticket)
        });
        if !self.draft.prompt.is_empty()
            || !self.draft.images.is_empty()
            || !self.draft.files.is_empty()
            || self.draft.implementer.is_some()
            || self.draft.depends_on.is_some()
            || self.draft.local_mcps.is_some()
            || self.draft.requested_runner.is_some()
            || (self.draft.edit_token.is_some()
                && !self
                    .request
                    .is_some_and(|id| app.responses.get(&id).is_some_and(Result::is_ok)))
        {
            app.settings.task_drafts.push(self.draft.clone());
        }
        app.settings_dirty = true;
    }

    pub(super) fn show_body(&mut self, ui: &mut egui::Ui, app: &mut App) -> bool {
        ui.spacing_mut().item_spacing.y = 6.0;
        if !self.read_only && !self.session_prompt && app.online {
            self.load_model(app);
        }
        if self.read_only {
            return self.show_read_only_body(ui, app);
        }
        let locked = !self.session_prompt && self.request.is_some();
        if !self.session_prompt {
            self.dependency_picker(ui, app, !locked);
        }
        if self.image_keys.len() != self.draft.images.len() {
            self.image_keys = self
                .draft
                .images
                .iter()
                .map(|image| image_digest(std::slice::from_ref(image)))
                .collect();
        }
        let submit_from_prompt = ui
            .add_enabled_ui(!locked, |ui| {
                let mut remove_image = None;
                let mut select_original = None;
                let mut remove_file = None;
                if !self.draft.images.is_empty()
                    || !self.draft.files.is_empty()
                    || !self.preparing_attachments.is_empty()
                {
                    ui.horizontal_wrapped(|ui| {
                        for (import, name) in &self.preparing_attachments {
                            ui.push_id(import, |ui| {
                                design::attachment_preview_tile(
                                    ui,
                                    name,
                                    crate::tr!("Anhänge werden vorbereitet …"),
                                    |ui| {
                                        let (_, response) = ui.allocate_exact_size(
                                            design::ATTACHMENT_SIZE - egui::vec2(8.0, 8.0),
                                            egui::Sense::hover(),
                                        );
                                        design::image_loading_bar(ui, response.rect);
                                        #[cfg(test)]
                                        ui.data_mut(|d| {
                                            d.insert_temp(
                                                egui::Id::new((
                                                    "test-attachment-preparing",
                                                    import,
                                                )),
                                                response.rect,
                                            )
                                        });
                                        response
                                    },
                                );
                            });
                        }
                        for (i, image) in self.draft.images.iter().enumerate() {
                            if design::attachment_tile(
                                ui,
                                &image.name,
                                &design::attachment_details(&image.mime, &image.data),
                                design::pending(locked),
                                |ui| {
                                    let response = app.image_thumbnail(
                                        ui,
                                        format!("draft/{}", self.image_keys[i]),
                                        image,
                                        design::ATTACHMENT_SIZE - egui::vec2(8.0, 8.0),
                                    );
                                    if let Some(alternative) = self
                                        .draft
                                        .clipboard_images
                                        .iter()
                                        .find(|alternative| alternative.index == i)
                                    {
                                        if let Some(original) = design::clipboard_image_menu(
                                            &response,
                                            alternative.original_selected,
                                            !locked,
                                        ) {
                                            select_original = Some((i, original));
                                        }
                                    }
                                    response
                                },
                            ) {
                                remove_image = Some(i);
                            }
                        }
                        for (i, file) in self.draft.files.iter().enumerate() {
                            if design::attachment_tile(
                                ui,
                                &file.name,
                                &design::attachment_details(&file.mime, &file.data),
                                design::pending(locked),
                                |ui| design::file_thumbnail(ui, file),
                            ) {
                                remove_file = Some(i);
                            }
                        }
                    });
                }
                if let Some(i) = remove_image {
                    self.draft.remove_image(i);
                    self.image_keys.remove(i);
                    self.dirty = true;
                }
                if let Some((i, original)) = select_original {
                    if self.draft.select_clipboard_original(i, original) {
                        self.image_keys[i] =
                            image_digest(std::slice::from_ref(&self.draft.images[i]));
                        self.dirty = true;
                    }
                }
                if let Some(i) = remove_file {
                    self.draft.files.remove(i);
                    self.dirty = true;
                }
                let snapshot = app.snapshot.clone();
                let mut history = Vec::new();
                if let Some(s) = snapshot.as_deref() {
                    if let Some(root) = self.draft.requested_session.filter(|_| self.session_prompt)
                    {
                        let session_root = s
                            .directs
                            .iter()
                            .find(|direct| direct.id == root)
                            .and_then(|direct| direct.root_command_id)
                            .unwrap_or(root);
                        history = s
                            .commands
                            .iter()
                            .filter(|c| c.session_root() == session_root)
                            .filter_map(|c| {
                                let spec = c.agent_spec.as_ref()?;
                                spec.user_prompt
                                    .as_deref()
                                    .or_else(|| {
                                        (spec.manual_turn
                                            || spec.discussion
                                            || spec.role == factory_protocol::directs::ROLE)
                                            .then(|| {
                                                spec.prompt
                                                    .strip_prefix(DISCUSSION_INSTRUCTIONS)
                                                    .and_then(|rest| rest.strip_prefix('\n'))
                                                    .map(|rest| {
                                                        rest.strip_prefix(
                                                            DISCUSSION_REPOSITORY_INSTRUCTIONS,
                                                        )
                                                        .unwrap_or(rest)
                                                        .trim_start_matches('\n')
                                                    })
                                                    .unwrap_or(&spec.prompt)
                                            })
                                    })
                                    .map(|text| (c.created_unix_ms, text))
                            })
                            .collect();
                        if let Some(tab) = app
                            .tabs
                            .iter()
                            .find(|tab| tab.root == session_root || tab.root == root)
                        {
                            let mut seen = std::collections::HashSet::new();
                            for entry in tab.archives.values().flatten().rev() {
                                let message = &entry.message;
                                if message["type"].as_str().or(message["role"].as_str())
                                    != Some("user")
                                    || !seen.insert(message["id"].as_str().unwrap_or_default())
                                {
                                    continue;
                                }
                                if let Some(text) = message["text"].as_str().or_else(|| {
                                    match crate::conversation::parts(message).as_slice() {
                                        [crate::conversation::Part::Text(text)] => Some(*text),
                                        _ => None,
                                    }
                                }) {
                                    if !history.iter().any(|(_, known)| *known == text) {
                                        history.push((
                                            message["time"]["created"]
                                                .as_u64()
                                                .unwrap_or(entry.captured_unix_ms),
                                            text,
                                        ));
                                    }
                                }
                            }
                        }
                    } else {
                        history = s
                            .tickets
                            .iter()
                            .filter(|t| {
                                t.status != TicketState::Draft && t.project_id == self.draft.project
                            })
                            .filter_map(|t| {
                                t.prompt.as_deref().map(|text| (t.created_unix_ms, text))
                            })
                            .collect();
                    }
                }
                history.sort_by_key(|(time, _)| *time);
                let history: Vec<_> = history
                    .into_iter()
                    .map(|(_, text)| text)
                    .filter(|text| !text.trim().is_empty())
                    .collect();
                let (prompt, submit) =
                    design::task_prompt_with_history(ui, &mut self.draft.prompt, 3, &history);
                if self.session_prompt {
                    if let Some(root) = self.draft.requested_session {
                        crate::session_interrupt::register_editor(
                            ui.ctx(),
                            root,
                            prompt.id,
                            ui.layer_id(),
                            prompt.rect,
                        );
                    }
                }
                if self.session_prompt
                    && prompt.has_focus()
                    && prompt.enabled()
                    && !ui.data(|d| {
                        d.get_temp::<bool>(prompt.id.with("prompt-ime-composing"))
                            .unwrap_or_default()
                    })
                    && !ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Ime(_))))
                {
                    if let Some(root) = self.draft.requested_session {
                        if let Some(delivery) = session_delivery_shortcut(ui) {
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(
                                    egui::Id::new(("session-delivery-shortcut", root)),
                                    delivery,
                                )
                            });
                        }
                    }
                }
                if !self.focused
                    && prompt.enabled()
                    && ui.is_visible()
                    && !ui.is_sizing_pass()
                    && (!self.session_prompt || app.dialog.is_none())
                    && ui.memory(|memory| memory.allows_interaction(ui.layer_id()))
                {
                    prompt.request_focus();
                    self.focused = true;
                }
                if prompt.changed() {
                    self.dirty = true;
                }
                submit
            })
            .inner;
        if let Some(error) = self.error.as_ref().filter(|_| !self.session_prompt) {
            ui.colored_label(RED, error);
        }
        submit_from_prompt
    }

    pub(super) fn load_model(&mut self, app: &mut App) {
        if !app.models.managed() {
            return;
        }
        crate::model_settings::load_project(app, self.draft.project);
        if let Some(ticket) = self.draft.ticket {
            self.model.load(app, &format!("/v1/tasks/{ticket}/models"));
            if !self.draft.model_loaded {
                if let Some(value) = &self.model.value {
                    self.draft.implementer = value
                        .as_ref()
                        .and_then(|models| models.implementer_override.clone());
                    self.draft.reasoning = value
                        .as_ref()
                        .and_then(|models| models.reasoning.get("override").cloned())
                        .unwrap_or_default();
                    if let Some(base) = &mut self.draft.base {
                        if !base.model_known
                            && app.snapshot.as_ref().is_some_and(|snapshot| {
                                snapshot
                                    .tickets
                                    .iter()
                                    .any(|t| t.id == ticket && t.revision == self.draft.revision)
                            })
                        {
                            base.model_known = true;
                            base.implementer = self.draft.implementer.clone();
                            base.reasoning = self.draft.reasoning.clone();
                        }
                    }
                    self.draft.model_loaded = true;
                }
            }
        }
    }

    pub(super) fn show_model(&mut self, ui: &mut egui::Ui, app: &mut App) {
        if !app.models.managed() {
            return;
        }
        if let Some(error) = &self.model.error {
            ui.colored_label(RED, error);
            if let Some(ticket) = self.draft.ticket {
                if design::button(
                    ui,
                    egui::Button::new(crate::tr!("Modellauswahl erneut laden")),
                    design::offline(app.online),
                )
                .clicked()
                {
                    self.model.fetch(app, &format!("/v1/tasks/{ticket}/models"));
                }
            }
        }
        let Some(catalog) = app.models.factory.value.as_ref() else {
            return;
        };
        let default_label = crate::model_settings::effective_implementer(app, self.draft.project)
            .map_or_else(
                || "Default".into(),
                |model| {
                    format!(
                        "Default ({})",
                        crate::model_settings::label(&catalog.accesses, model)
                    )
                },
            );
        let available = app.models.ready_catalog();
        ui.add_enabled_ui(
            self.draft.ticket.is_none() || self.draft.model_loaded,
            |ui| {
                let width = ui.available_width();
                let stacked = width < 280.0;
                let model_width = if stacked {
                    width
                } else {
                    width - 140.0 - ui.spacing().item_spacing.x
                };
                let mut fields = |ui: &mut egui::Ui| {
                    if crate::model_settings::choice_with_width(
                        ui,
                        ("task-implementer", self.id),
                        &available,
                        &mut self.draft.implementer,
                        &default_label,
                        design::pending(self.request.is_some()).or((self.draft.ticket.is_some()
                            && !self.draft.model_loaded)
                            .then_some(crate::tr!(
                                "Bitte die gespeicherte Modellauswahl abwarten."
                            ))),
                        model_width,
                    ) {
                        self.dirty = true;
                        self.draft.model_loaded = true;
                        crate::model_settings::normalize_reasoning(
                            &available,
                            self.draft.implementer.as_ref().or_else(|| {
                                crate::model_settings::effective_implementer(
                                    app,
                                    self.draft.project,
                                )
                            }),
                            &mut self.draft.reasoning,
                        );
                    }
                    if crate::model_settings::reasoning_choice(
                        ui,
                        ("task-reasoning", self.id),
                        &available,
                        self.draft.implementer.as_ref().or_else(|| {
                            crate::model_settings::effective_implementer(app, self.draft.project)
                        }),
                        &mut self.draft.reasoning,
                        design::pending(self.request.is_some()),
                    ) {
                        self.dirty = true;
                        self.draft.model_loaded = true;
                    }
                };
                if stacked {
                    ui.vertical(&mut fields);
                } else {
                    ui.horizontal(&mut fields);
                }
            },
        );
    }

    pub(super) const RUNNER_CHOICE_WIDTH: f32 = 110.0;

    pub(super) fn has_runner_choice(&self, app: &App) -> bool {
        self.draft.requested_runner.is_some()
            || app
                .snapshot
                .as_deref()
                .is_some_and(|s| server_supports(s, INTENT_RUNNER_CAPABILITY))
    }

    pub(super) fn show_runner(&mut self, ui: &mut egui::Ui, app: &App, editable: bool) {
        let mut runners = app
            .snapshot
            .iter()
            .flat_map(|s| &s.runners)
            .filter(|r| {
                !app.runner_removed(r.id)
                    && !r
                        .capabilities
                        .iter()
                        .any(|c| c == factory_protocol::project_sync::MERGER_WORKER_CAPABILITY)
            })
            .collect::<Vec<_>>();
        runners.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then(a.id.cmp(&b.id))
        });
        let selected = self.draft.requested_runner;
        let text = selected.map_or("Auto Runner", |id| {
            runners
                .iter()
                .find(|r| r.id == id)
                .map_or(crate::tr!("Runner nicht verfügbar"), |r| r.name.as_str())
        });
        ui.add_enabled_ui(editable, |ui| {
            let response = egui::ComboBox::from_id_salt(("intent-runner", self.id))
                .width(Self::RUNNER_CHOICE_WIDTH)
                .truncate()
                .selected_text(text)
                .show_ui(ui, |ui| {
                    ui.set_min_width(180.0);
                    for (id, name) in std::iter::once((None, "Auto Runner"))
                        .chain(runners.iter().map(|r| (Some(r.id), r.name.as_str())))
                    {
                        if design::navigation_row(ui, name, selected == id, None).clicked() {
                            self.draft.requested_runner = id;
                            self.dirty = true;
                            ui.close();
                        }
                    }
                })
                .response
                .on_hover_text(crate::tr!("Runner wählen: {}", text))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new(("test-task-runner", self.id)), response.rect)
            });
            design::disabled_tooltip(response, design::pending(!editable));
        });
    }
}
