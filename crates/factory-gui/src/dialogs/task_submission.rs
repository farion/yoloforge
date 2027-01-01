use super::*;

impl TaskDialog {
    pub(crate) fn restore_local_draft(&mut self, app: &mut App) -> bool {
        let offline_error =
            (!app.online).then(|| crate::tr!("Keine Verbindung zur Factory.").into());
        if app.online {
            if app.models.setup_pending() {
                return false;
            }
            self.load_model(app);
            if app.models.managed() && !self.draft.model_loaded && self.model.error.is_none() {
                return false;
            }
        }
        if let Some(local) = app.settings.task_drafts.iter().find(|local| {
            local.server == self.draft.server
                && local.project == self.draft.project
                && local.ticket == self.draft.ticket
        }) {
            if let Some(error) = offline_error.as_ref().or(self.model.error.as_ref()) {
                self.draft = local.clone();
                self.error = Some(error.clone());
            } else if let Some(rebased) = local.rebase_onto(&self.draft) {
                self.draft = rebased;
            } else {
                self.draft = local.clone();
                self.draft.queue_resolution =
                    Some(crate::persistence::DraftQueueResolution::Conflict);
                self.error = Some(crate::tr!(
                    "Der Serverentwurf enthält andere Änderungen. Deine lokalen Änderungen bleiben erhalten; der Serverstand wird nicht überschrieben."
                ).into());
            }
        }
        self.restoring_draft = false;
        self.persist(app);
        true
    }

    pub(super) fn submit(&mut self, app: &mut App, action: TaskSubmitAction) {
        self.submit_checked(app, action, false);
    }

    pub(super) fn poll_mcp_submission(&mut self, app: &mut App) -> bool {
        let Some((id, action)) = self.mcp_check else {
            return false;
        };
        let Some(result) = app.responses.remove(&id) else {
            return true;
        };
        self.mcp_check = None;
        match result
            .ok()
            .and_then(|v| serde_json::from_value::<factory_protocol::mcp::ProjectLocalMcps>(v).ok())
        {
            Some(grants) => {
                crate::mcp_settings::receive_project(app, self.draft.project, grants);
                self.submit_checked(app, action, true);
            }
            None => app.notice_error(crate::tr!(
                "MCP-Einstellungen konnten nicht geladen werden."
            )),
        }
        false
    }

    pub(crate) fn preparing_prompt(&self) -> bool {
        self.mcp_prompt_check.is_some()
    }

    pub(crate) fn cancel_preparing_prompt(&mut self) {
        self.mcp_prompt_check = None;
    }

    pub(super) fn poll_mcp_prompt(&mut self, app: &mut App) -> Option<u64> {
        let (read, _, _) = self.mcp_prompt_check.as_ref()?;
        let result = app.responses.remove(read)?;
        let (_, path, mut body) = self.mcp_prompt_check.take().unwrap();
        let Some(grants) = result.ok().and_then(|v| {
            serde_json::from_value::<factory_protocol::mcp::ProjectLocalMcps>(v).ok()
        }) else {
            app.notice_error(crate::tr!(
                "MCP-Einstellungen konnten nicht geladen werden."
            ));
            return None;
        };
        crate::mcp_settings::receive_project(app, self.draft.project, grants);
        let mut selected = serde_json::from_value(body["selection"]["optional_mcps"].clone()).ok();
        crate::mcp_settings::reconcile_selection(app, self.draft.project, &mut selected);
        body["selection"]["optional_mcps"] = json!(selected);
        self.request = Some(app.write(crate::tr!("Session prompten"), "POST", path, body));
        self.request
    }

    pub(super) fn submit_checked(
        &mut self,
        app: &mut App,
        action: TaskSubmitAction,
        mcp_checked: bool,
    ) {
        if !self.preparing_attachments.is_empty() {
            self.error = Some(crate::tr!("Anhänge werden vorbereitet …").into());
            return;
        }
        if self.direct_conversion.is_some() && !app.online {
            return;
        }
        if !app.online || self.local_task.is_some() {
            self.prepare_offline(app, action);
            return;
        }
        if app.models.managed() && self.draft.ticket.is_some() && !self.draft.model_loaded {
            self.error = Some(crate::tr!("Bitte die gespeicherte Modellauswahl abwarten.").into());
            return;
        }
        let supports_runner = app
            .snapshot
            .as_deref()
            .is_some_and(|s| server_supports(s, INTENT_RUNNER_CAPABILITY));
        let supports_interview = app
            .snapshot
            .as_deref()
            .is_some_and(|s| server_supports(s, INTENT_GRILL_ME_CAPABILITY));
        if !supports_interview && self.draft.grill_me == Some(true) {
            self.error = Some(crate::tr!("Diese Factory unterstützt Grill me nicht. Factory aktualisieren oder Grill me deaktivieren.").into());
            return;
        }
        if !supports_runner && self.draft.requested_runner.is_some() {
            self.error = Some(crate::tr!("Diese Factory unterstützt keine Runner-Auswahl für Intents. Factory aktualisieren oder Auto Runner wählen.").into());
            return;
        }
        let save_draft = matches!(
            action,
            TaskSubmitAction::SaveDraft | TaskSubmitAction::SaveDraftAndNew
        );
        if app.models.needs_setup() && !save_draft {
            self.error =
                Some(crate::tr!("OpenCode zuerst in den Factory-Einstellungen einrichten.").into());
            return;
        }
        if !self.has_prompt_content() {
            self.error = Some(crate::tr!("Bitte Text oder Anhänge angeben.").into());
            return;
        }
        if let Err(error) = validate_images(&self.draft.images)
            .and_then(|()| validate_files(&self.draft.files).map_err(str::to_string))
        {
            self.error = Some(error.into());
            return;
        }
        if !mcp_checked && self.draft.local_mcps.is_some() {
            if self.mcp_check.is_none() {
                let id = crate::model_settings::ephemeral(
                    app,
                    "GET",
                    format!("/v1/projects/{}/mcp/local", self.draft.project),
                    Value::Null,
                );
                self.mcp_check = Some((id, action));
            }
            return;
        }
        self.error = None;
        if app.snapshot.as_ref().is_some_and(|snapshot| {
            snapshot.tickets.iter().any(|ticket| {
                Some(ticket.id) == self.draft.ticket && ticket.revision.0 > self.draft.revision.0
            })
        }) {
            app.project_notice(crate::app::ToastKind::Error, Some(self.draft.project), crate::tr!(
                "Der Serverentwurf enthält andere Änderungen. Deine lokalen Änderungen bleiben erhalten; der Serverstand wird nicht überschrieben."
            ));
            return;
        }
        self.submit_action = action;
        crate::mcp_settings::reconcile_selection(
            app,
            self.draft.project,
            &mut self.draft.local_mcps,
        );
        self.draft.requested_session = None;
        let body = SubmitTask {
            runner_selection: (supports_runner
                && (self.draft.ticket.is_some() || self.draft.requested_runner.is_some()))
            .then_some(IntentRunnerSelection {
                runner_id: self.draft.requested_runner,
            }),
            include_project_knowledge: Some(self.draft.include_project_knowledge),
            grill_me: self.draft.grill_me.filter(|_| supports_interview),
            edit_token: self.draft.edit_token,
            task: SaveTask {
                requested_session: None,
                request_id: RequestId::new(),
                id: self.draft.ticket,
                expected_revision: self.draft.revision,
                project_id: self.draft.project,
                prompt: self.draft.prompt.clone(),
                images: self.draft.images.clone(),
            },
            draft: save_draft,
            files: self.draft.files.clone(),
        };
        let label = if body.draft {
            crate::tr!("Entwurf speichern")
        } else {
            crate::tr!("Aufgabe einreihen")
        };
        let (path, value) = if let Some((direct, source, with_changes)) = self.direct_conversion {
            let mode = if with_changes {
                "with-changes"
            } else {
                "without-changes"
            };
            (
                format!(
                    "/v1/directs/{direct}/finish/intent/{}/{mode}",
                    source.map_or_else(|| "none".into(), |id| id.to_string())
                ),
                json!(factory_protocol::models::SubmitTaskWithModel {
                    depends_on: self.draft.depends_on.clone(),
                    message_id: self.direct_action.as_ref().map(|key| key.2.clone()),
                    reasoning: Some(self.draft.reasoning.clone()),
                    submission: body,
                    implementer: self.draft.implementer.clone(),
                    local_mcps: self.draft.local_mcps.clone()
                }),
            )
        } else if self.draft.depends_on.is_some()
            || app.models.managed()
            || self.draft.implementer.is_some()
            || self.draft.local_mcps.is_some()
        {
            (
                "/v1/tasks/submit-with-model".into(),
                json!(factory_protocol::models::SubmitTaskWithModel {
                    depends_on: self.draft.depends_on.clone(),
                    message_id: None,
                    reasoning: Some(self.draft.reasoning.clone()),
                    submission: body,
                    implementer: self.draft.implementer.clone(),
                    local_mcps: self.draft.local_mcps.clone(),
                }),
            )
        } else {
            ("/v1/tasks/submit".into(), json!(body))
        };
        self.request = Some(app.write(label, "POST", path, value));
        // The receipt must match the finalized payload, including reconciled
        // MCP selections, rather than resurrecting an older local copy.
        self.persist(app);
        if let Some(key) = &self.direct_action {
            app.settings
                .pending_direct_actions
                .insert(self.request.unwrap(), key.clone());
            app.backend.persist(app.settings.clone());
        }
    }

    pub(super) fn queue_from_list(&mut self, app: &mut App) -> bool {
        use crate::persistence::DraftQueueResolution;
        if self.mcp_check.is_some() {
            let waiting = self.poll_mcp_submission(app);
            if let Some(error) = self.error.take() {
                app.project_notice(
                    crate::app::ToastKind::Error,
                    Some(self.draft.project),
                    error,
                );
            }
            return !waiting && self.request.is_none();
        }
        let project = Some(self.draft.project);
        let newer = app.online
            && app.server == self.draft.server
            && app.snapshot.as_ref().is_some_and(|s| {
                s.tickets.iter().any(|t| {
                    Some(t.id) == self.draft.ticket
                        && t.status == TicketState::Draft
                        && t.revision.0 > self.draft.revision.0
                })
            });
        if let Some(request) = self.request {
            if let Some(result) = app.responses.get(&request) {
                if let Err(error) = result {
                    let uncertain = error.uncertain;
                    app.action_errors
                        .push((crate::overview::now_ms(), error.message.clone()));
                    if !uncertain && newer {
                        app.enqueue_draft(self.draft.ticket.unwrap());
                        return true;
                    }
                    if !uncertain {
                        app.project_notice(crate::app::ToastKind::Error, project,
                            crate::tr!("Intent konnte nicht eingereiht werden. Der Entwurf bleibt erhalten. Details stehen im Log."));
                    }
                }
                return true;
            }
            return false;
        }
        if !app.online || app.server != self.draft.server {
            app.project_notice(
                crate::app::ToastKind::Error,
                project,
                crate::tr!("Zum Einreihen zuerst mit der Factory verbinden und erneut versuchen."),
            );
            return true;
        }
        if newer {
            app.enqueue_draft(self.draft.ticket.unwrap());
            return true;
        }
        // Do not mistake a still-loading managed Factory for a legacy one and
        // send an empty model override over the saved server choice.
        if app.models.setup_pending() {
            return false;
        }
        self.load_model(app);
        if app.models.managed() && !self.draft.model_loaded {
            if let Some(error) = &self.model.error {
                app.action_errors
                    .push((crate::overview::now_ms(), error.clone()));
                app.project_notice(crate::app::ToastKind::Error, project,
                    crate::tr!("Gespeicherte Modellauswahl konnte nicht geladen werden. Bitte erneut einreihen."));
                return true;
            }
            return false;
        }
        if let Some(local) = app.settings.task_drafts.iter_mut().find(|local| {
            local.server == self.draft.server
                && local.project == self.draft.project
                && local.ticket == self.draft.ticket
                && local.revision != self.draft.revision
                && local.queue_resolution != Some(DraftQueueResolution::LocalCopySaved)
        }) {
            if let Some(rebased) = local.rebase_onto(&self.draft) {
                self.draft = rebased;
            } else {
                local.queue_resolution = Some(DraftQueueResolution::Conflict);
                app.settings_dirty = true;
                app.project_notice(crate::app::ToastKind::Error, project, crate::tr!(
                    "Serverentwurf und lokale Änderungen lassen sich nicht sicher zusammenführen. Wähle „Lokale Änderungen separat sichern“ und danach erneut „Einreihen“."
                ));
                return true;
            }
        }
        self.draft.queue_resolution = None;
        self.persist(app);
        self.submit(app, TaskSubmitAction::Queue);
        if let Some(error) = self.error.take() {
            app.project_notice(crate::app::ToastKind::Error, project, error);
        }
        self.request.is_none() && self.mcp_check.is_none()
    }

    pub(super) fn show_footer(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        submit_from_prompt: bool,
        show_execution_options: bool,
    ) -> bool {
        if self.read_only {
            let execution = app.snapshot.as_ref().and_then(|s| {
                let ticket = s.tickets.iter().find(|t| Some(t.id) == self.draft.ticket)?;
                task_session_command(s, ticket).map(|c| (c.session_root(), c.id, ticket.status))
            });
            return ui
                .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut close = ui.button(crate::tr!("Schließen")).clicked();
                    if let Some(ticket) = app
                        .snapshot
                        .as_ref()
                        .and_then(|s| {
                            s.tickets
                                .iter()
                                .find(|t| Some(t.id) == self.draft.ticket && retryable_task(s, t))
                        })
                        .cloned()
                    {
                        let path = format!("/v1/tasks/{}/retry", ticket.id);
                        let pending = app
                            .settings
                            .pending
                            .iter()
                            .any(|r| r.server == app.server && r.path == path);
                        let retry = design::button(
                            ui,
                            egui::Button::new(crate::tr!("Erneut einreihen")),
                            design::offline(app.online).or(design::pending(pending)),
                        );
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(egui::Id::new(("test-task-retry", ticket.id)), retry.rect)
                        });
                        if retry.clicked() {
                            app.requeue_task(&ticket);
                        }
                    }
                    if let Some((root, id, status)) = execution {
                        let open = ui.button(crate::tr!("OpenCode anzeigen"));
                        #[cfg(test)]
                        ui.ctx().data_mut(|data| {
                            data.insert_temp(
                                egui::Id::new(("test-task-dialog-opencode", self.id)),
                                open.rect,
                            )
                        });
                        if open.clicked() {
                            app.open_intent_session(self.draft.project, root, id, status);
                            close = true;
                        }
                    }
                    close
                })
                .inner;
        }
        ui.add_space(8.0);
        if self.advanced {
            let editable = self.request.is_none();
            if show_execution_options {
                let show_runner = self.has_runner_choice(app);
                ui.horizontal(|ui| {
                    if app.online && app.models.managed() {
                        let runner_space = if show_runner {
                            Self::RUNNER_CHOICE_WIDTH
                                + 2.0 * ui.spacing().button_padding.x
                                + ui.spacing().item_spacing.x
                        } else {
                            0.0
                        };
                        let model_width = (ui.available_width() - runner_space).clamp(132.0, 420.0);
                        design::action_scope(ui, design::pending(!editable), |ui| {
                            let _model_control = ui.scope(|ui| {
                                ui.set_width(model_width);
                                self.show_model(ui, app);
                            });
                            #[cfg(test)]
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(
                                    egui::Id::new(("test-task-model", self.id)),
                                    _model_control.response.rect,
                                )
                            });
                        });
                    }
                    if show_runner {
                        self.show_runner(ui, app, editable);
                    }
                });
            }
            ui.horizontal(|ui| {
                let knowledge = design::action_widget(
                    ui,
                    egui::Checkbox::new(
                        &mut self.draft.include_project_knowledge,
                        crate::tr!("Projektwissen hinzufügen"),
                    ),
                    design::pending(!editable),
                )
                .on_hover_text(crate::tr!(
                    "Agenten können Projektwissen bei Bedarf per Tool abrufen."
                ));
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new(("test-task-knowledge", self.id)),
                        knowledge.rect,
                    )
                });
                if knowledge.changed() {
                    self.dirty = true;
                }
                let attachments = design::icon_button(
                    ui,
                    egui_phosphor::regular::PAPERCLIP,
                    crate::tr!("Bilder und Dateien hinzufügen"),
                    design::pending(!editable),
                );
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new(("test-task-attachments", self.id)),
                        attachments.rect,
                    )
                });
                if attachments.clicked() {
                    app.backend.pick_attachments(self.id);
                }
                if app.online {
                    ui.add_enabled_ui(editable, |ui| {
                        let (button, _) = egui::containers::menu::MenuButton::new("MCPs")
                            .config(
                                egui::containers::menu::MenuConfig::new()
                                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                            )
                            .ui(ui, |ui| {
                                ui.set_min_width(220.0);
                                let changed = egui::ScrollArea::vertical()
                                    .max_height(
                                        (ui.ctx().content_rect().height() - 128.0)
                                            .clamp(80.0, 320.0),
                                    )
                                    .show(ui, |ui| {
                                        crate::mcp_settings::task_choices(
                                            ui,
                                            app,
                                            self.draft.project,
                                            &mut self.draft.local_mcps,
                                        )
                                    })
                                    .inner;
                                if changed {
                                    self.dirty = true;
                                }
                            });
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(egui::Id::new(("test-task-mcps", self.id)), button.rect)
                        });
                        design::action_tooltip(ui, button, design::pending(!editable))
                            .on_hover_text(crate::tr!("MCPs für diese Aufgabe auswählen"))
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                    });
                }
            });
            ui.add_space(8.0);
            let _separator = ui.separator();
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::new(("test-task-footer-divider", self.id)),
                    _separator.rect,
                )
            });
            ui.add_space(8.0);
        }
        ui.horizontal(|ui| {
            let advanced = design::icon_button(
                ui,
                egui_phosphor::regular::SLIDERS_HORIZONTAL,
                if self.advanced {
                    crate::tr!("Erweiterte Optionen ausblenden")
                } else {
                    crate::tr!("Erweiterte Optionen anzeigen")
                },
                None,
            );
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::new(("test-task-advanced", self.id)),
                    advanced.rect,
                )
            });
            if advanced.clicked() {
                self.advanced = !self.advanced;
            }
            let mut enabled = self.draft.grill_me.unwrap_or_default();
            let grill_me = design::action_widget(
                ui,
                egui::Checkbox::new(&mut enabled, crate::tr!("Grill me")),
                design::pending(self.request.is_some()),
            );
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::new(("test-task-grill-me", self.id)),
                    grill_me.rect,
                )
            });
            if grill_me.changed() {
                self.draft.grill_me = Some(enabled);
                self.dirty = true;
            }
            if let Some((ticket, deletion)) = app.snapshot.as_deref().and_then(|s| {
                let ticket = s
                    .tickets
                    .iter()
                    .find(|t| Some(t.id) == self.draft.ticket && t.status == TicketState::Draft)?;
                Some((ticket, crate::views::intent_deletion(s, ticket)?))
            }) {
                let delete = design::icon_button(
                    ui,
                    egui_phosphor::regular::TRASH,
                    crate::tr!("Intent löschen"),
                    app.intent_delete_blocker(ticket.id)
                        .or(design::pending(self.request.is_some())),
                );
                #[cfg(test)]
                ui.data_mut(|d| {
                    d.insert_temp(egui::Id::new(("test-draft-delete", self.id)), delete.rect)
                });
                if delete.clicked() {
                    self.delete_confirmation = Some(Box::new(deletion.confirmation(ticket)));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 24.0;
                let local = !app.online || self.local_task.is_some();
                let queued = self.keep_queued;
                let converting = self.direct_conversion.is_some();
                let taken = queued
                    && self.draft.ticket.is_some_and(|id| {
                        app.snapshot
                            .as_ref()
                            .is_some_and(|s| !s.editable_tasks.contains_key(&id))
                    });
                let blocked = design::pending(self.request.is_some())
                    .or(design::offline(
                        app.online || (!converting && self.draft.ticket.is_none()),
                    ))
                    .or(taken
                        .then(|| crate::tr!("Die Factory hat diesen Intent bereits übernommen.")));
                let keep = !queued && app.settings.task_keep_open;
                let draft = !queued && !local && app.settings.task_as_draft;
                let label = if queued {
                    crate::tr!("Speichern")
                } else {
                    match (local && !converting, draft, keep) {
                        (true, _, false) => crate::tr!("Lokal vorbereiten"),
                        (true, _, true) => crate::tr!("Vorbereiten & neu"),
                        (false, true, false) => crate::tr!("Entwurf"),
                        (false, true, true) => crate::tr!("Entwurf & neu"),
                        (false, false, false) => crate::tr!("Einreihen"),
                        (false, false, true) => crate::tr!("Einreihen & neu"),
                    }
                };
                let submit = design::accent_button(
                    ui,
                    egui::Button::new(label).min_size(egui::vec2(200.0, 36.0)),
                    blocked,
                    design::primary_action_fill(),
                );
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new(("test-task-action", self.id, false)),
                        submit.rect,
                    )
                });
                if submit.clicked() || (submit.enabled() && submit_from_prompt) {
                    self.submit(
                        app,
                        match (draft, keep) {
                            (false, false) => TaskSubmitAction::Queue,
                            (false, true) => TaskSubmitAction::QueueAndNew,
                            (true, false) => TaskSubmitAction::SaveDraft,
                            (true, true) => TaskSubmitAction::SaveDraftAndNew,
                        },
                    );
                }
                design::action_scope(
                    ui,
                    design::pending(self.request.is_some()).or(blocked),
                    |ui| {
                        if !queued && !local {
                            let draft = design::action_widget(
                                ui,
                                egui::Checkbox::new(
                                    &mut app.settings.task_as_draft,
                                    crate::tr!("Entwurf"),
                                ),
                                None,
                            );
                            if draft.changed() {
                                app.settings_dirty = true;
                            }
                            #[cfg(test)]
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(
                                    egui::Id::new(("test-task-as-draft", self.id)),
                                    draft.rect,
                                )
                            });
                        }
                        if queued {
                            return;
                        }
                        let keep = design::action_widget(
                            ui,
                            egui::Checkbox::new(
                                &mut app.settings.task_keep_open,
                                crate::tr!("Nicht schließen"),
                            ),
                            None,
                        );
                        if keep.changed() {
                            app.settings_dirty = true;
                        }
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(
                                egui::Id::new(("test-task-keep-open", self.id)),
                                keep.rect,
                            )
                        });
                    },
                );
            });
        });
        false
    }
}
