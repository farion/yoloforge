use super::*;

impl TaskDialog {
    pub(crate) fn refocus_prompt(&mut self) {
        self.focused = false;
    }

    pub(super) fn is_transferring(&self, app: &App) -> bool {
        !self.read_only && self.request.is_some_and(|id| app.in_flight.contains(&id))
    }

    pub(super) fn restore_submission(&mut self, app: &App) {
        if self.request.is_some_and(|id| {
            app.responses
                .get(&id)
                .is_some_and(|result| result.as_ref().is_err_and(|error| !error.uncertain))
        }) {
            self.request = None;
        }
        if self.read_only
            || self.request.is_some()
            || self.session_prompt
            || self.local_task.is_some()
        {
            return;
        }
        self.request = app
            .settings
            .pending
            .iter()
            .find(|r| {
                r.server == app.server
                    && crate::model_settings::pending_task(&r.path, &r.body).is_some_and(|task| {
                        task["project_id"] == json!(self.draft.project)
                            && task["id"] == json!(self.draft.ticket)
                            && !app
                                .settings
                                .offline_tasks
                                .iter()
                                .any(|local| task["request_id"] == json!(local.id))
                            && (self.draft.ticket.is_some()
                                || task["prompt"] == json!(self.draft.prompt)
                                    && task["images"] == json!(self.draft.images))
                    })
            })
            .map(|r| r.id);
    }

    pub(super) fn has_prompt_content(&self) -> bool {
        !self.draft.prompt.trim().is_empty()
            || !self.draft.images.is_empty()
            || !self.draft.files.is_empty()
    }

    pub(crate) fn offline(draft: TaskDraft, id: RequestId) -> Box<Self> {
        let Dialog::Task(mut task) = Dialog::task(draft.server.clone(), draft.project, None) else {
            unreachable!()
        };
        task.draft = draft;
        task.local_task = Some(id);
        task
    }

    pub(super) fn prepare_offline(&mut self, app: &mut App, action: TaskSubmitAction) {
        if self.draft.ticket.is_some() {
            app.notice(crate::tr!(
                "Bestehende Serveraufgaben können erst nach Wiederverbindung geändert werden."
            ));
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
        match app.save_offline_task(self.local_task, self.draft.clone()) {
            Ok(id) => {
                self.local_task = Some(id);
                self.local_done = true;
                self.submit_action = action;
                self.error = None;
                self.dirty = false;
                if app.online {
                    app.sync_offline_tasks(false);
                }
            }
            Err(error) => app.project_notice(
                crate::app::ToastKind::Error,
                Some(self.draft.project),
                error,
            ),
        }
    }

    pub(crate) fn session(app: &App, project: ProjectId, root: CommandId) -> Box<Self> {
        let Dialog::Task(mut composer) = Dialog::task(app.server.clone(), project, None) else {
            unreachable!()
        };
        composer.session_prompt = true;
        composer.draft.requested_session = Some(root);
        if let Some(saved) = app.settings.session_prompts.iter().find(|saved| {
            saved.draft.server == app.server && saved.draft.requested_session == Some(root)
        }) {
            composer.draft = saved.draft.clone();
            // A draft is not an immutable submission. Only an outstanding
            // journal entry may retain its retry identity across a restart.
            if let Some(request) = app.settings.pending.iter().find(|request| {
                request.server == saved.draft.server
                    && request.body["request_id"] == json!(saved.id)
                    && request.body["prompt"].as_str() == Some(saved.draft.prompt.as_str())
                    && request.body.get("images").unwrap_or(&json!([]))
                        == &json!(saved.draft.images)
                    && request.body.get("files").unwrap_or(&json!([])) == &json!(saved.draft.files)
            }) {
                composer.id = saved.id;
                composer.request = Some(request.id);
            }
        }
        composer
    }

    pub(crate) fn intent_session(app: &App, project: ProjectId, intent: TicketId) -> Box<Self> {
        let mut composer = Self::session(app, project, CommandId(intent.0));
        composer.draft.ticket = Some(intent);
        composer
    }

    /// Admission belongs to the request lifecycle, not to the next visible
    /// composer frame or the lifetime of the transient response cache.
    pub(crate) fn complete_session_prompt(
        &mut self,
        request: &crate::persistence::PendingWrite,
        result: &Result<Value, crate::backend::Failure>,
    ) -> bool {
        if !self.session_prompt
            || request.server != self.draft.server
            || request.body["request_id"] != json!(self.id)
            || result.as_ref().is_err_and(|error| error.uncertain)
        {
            return false;
        }
        if result.is_ok()
            && request.body["prompt"].as_str() == Some(self.draft.prompt.as_str())
            && request.body.get("images").unwrap_or(&json!([])) == &json!(self.draft.images)
            && request.body.get("files").unwrap_or(&json!([])) == &json!(self.draft.files)
        {
            self.draft.prompt.clear();
            self.draft.images.clear();
            self.draft.clipboard_images.clear();
            self.draft.files.clear();
            self.image_keys.clear();
            self.focused = false;
        }
        self.request = None;
        self.id = RequestId::new();
        self.dirty = true;
        true
    }

    pub(crate) fn restore_rejected_session_prompt(
        &mut self,
        request: &crate::persistence::PendingWrite,
    ) {
        if !self.session_prompt || self.draft.server != request.server || self.has_prompt_content()
        {
            return;
        }
        self.draft.prompt = request.body["prompt"].as_str().unwrap_or_default().into();
        self.draft.images =
            serde_json::from_value(request.body["images"].clone()).unwrap_or_default();
        self.draft.clipboard_images.clear();
        self.draft.files =
            serde_json::from_value(request.body["files"].clone()).unwrap_or_default();
        self.dirty = true;
    }

    pub(crate) fn show_session_prompt(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        blocked: Option<&'static str>,
        footer: &mut SessionPromptFooter,
    ) -> Option<u64> {
        let reopen = self
            .draft
            .requested_session
            .and_then(|root| app.completed_prompt_ticket(root));
        self.show_prompt_in_session(ui, app, None, reopen, blocked, footer)
    }

    pub(crate) fn show_prompt_in_session(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        direct: Option<(
            Option<&'static str>,
            Option<factory_protocol::directs::DirectSelection>,
        )>,
        reopen: Option<(TicketId, bool)>,
        session_blocked: Option<&'static str>,
        footer: &mut SessionPromptFooter,
    ) -> Option<u64> {
        let root = self
            .draft
            .requested_session
            .expect("Session composer target");
        // A persisted submission owns its retry identity, not the next draft.
        // Also release composers restored from versions that kept the submitted
        // text locked until a receipt was rendered.
        if direct.is_some() && self.request.is_some() {
            let submitted = app.settings.pending.iter().any(|request| {
                Some(request.id) == self.request
                    && request.server == self.draft.server
                    && request.body["prompt"].as_str() == Some(self.draft.prompt.as_str())
                    && request.body.get("images").unwrap_or(&json!([])) == &json!(self.draft.images)
                    && request.body.get("files").unwrap_or(&json!([])) == &json!(self.draft.files)
            });
            if submitted {
                self.release_submitted_prompt();
            } else {
                self.request = None;
                self.id = RequestId::new();
                self.dirty = true;
            }
        }
        let intent_target = self.draft.ticket.filter(|_| {
            direct.is_none()
                && app.snapshot.as_deref().is_some_and(|s| {
                    server_supports(s, factory_protocol::intent_history::CAPABILITY)
                })
        });
        let intent_state = intent_target
            .and_then(|id| app.snapshot.as_ref()?.tickets.iter().find(|t| t.id == id))
            .map(|t| t.status);
        let intent_mode = intent_state.map(factory_protocol::intent_history::composer_mode);
        let incompatible = direct.is_some()
            && app
                .snapshot
                .as_deref()
                .is_some_and(|s| !server_supports(s, factory_protocol::directs::CAPABILITY));
        let native_root = if direct.is_some() {
            app.snapshot
                .as_ref()
                .and_then(|s| s.directs.iter().find(|d| d.id == root))
                .and_then(|d| d.root_command_id)
        } else {
            intent_target
                .and_then(|id| {
                    app.snapshot
                        .as_ref()?
                        .tickets
                        .iter()
                        .find(|t| t.id == id)?
                        .execution_command
                        .and_then(|id| app.snapshot.as_ref()?.commands.iter().find(|c| c.id == id))
                        .map(RunnerCommand::session_root)
                })
                .or(Some(root))
        };
        let native_path = native_root.map(|id| format!("/v1/commands/{id}/queued-prompt"));
        let direct_queue = direct.is_some()
            && app.snapshot.as_deref().is_some_and(|s| {
                s.directs
                    .iter()
                    .find(|d| d.id == root)
                    .is_some_and(|d| crate::directs::durable_prompt_queue(s, d))
            });
        let native_queue = (!direct_queue
            || app
                .snapshot
                .as_deref()
                .is_some_and(|s| server_supports(s, SESSION_PROMPT_DELIVERY_CAPABILITY)))
            && reopen.is_none()
            && native_root.is_some_and(|id| app.native_prompt_queue(id));
        let normal_path = if direct.is_some() {
            format!("/v1/directs/{root}/prompt")
        } else {
            format!("/v1/commands/{}/manual-prompt", native_root.unwrap_or(root))
        };
        let idle_path = if direct.is_some() {
            format!("/v1/directs/{root}/idle/prompt")
        } else {
            format!("/v1/commands/{root}/idle/manual-prompt")
        };
        let reopen_path = reopen.map(|(ticket, implementation)| {
            let action = if implementation {
                "implementation-prompt"
            } else {
                "discussion-prompt"
            };
            format!("/v1/tasks/{ticket}/{action}")
        });
        let intent_path = intent_target.and_then(|id| match intent_mode? {
            factory_protocol::intent_history::ComposerMode::Supplement
            | factory_protocol::intent_history::ComposerMode::Interject => {
                Some(format!("/v1/tasks/{id}/inputs"))
            }
            factory_protocol::intent_history::ComposerMode::Rework => {
                Some(format!("/v1/tasks/{id}/implementation-prompt"))
            }
            factory_protocol::intent_history::ComposerMode::Discussion
                if intent_state.is_some_and(|s| s.completed()) =>
            {
                Some(format!("/v1/tasks/{id}/discussion-prompt"))
            }
            factory_protocol::intent_history::ComposerMode::Discussion
                if !native_root.is_some_and(|root| {
                    app.snapshot.as_ref().is_some_and(|s| {
                        s.commands.iter().any(|c| {
                            c.session_root() == root
                                && c.agent_spec.as_ref().is_some_and(|spec| spec.discussion)
                        })
                    })
                }) =>
            {
                Some(format!("/v1/tasks/{id}/inputs"))
            }
            _ => None,
        });
        let path = intent_path
            .as_ref()
            .or(reopen_path.as_ref())
            .unwrap_or_else(|| {
                if native_queue {
                    native_path.as_ref().unwrap_or(&normal_path)
                } else {
                    &normal_path
                }
            });
        if self.request.is_none() {
            self.request = app
                .settings
                .pending
                .iter()
                .find(|r| {
                    r.server == self.draft.server
                        && (intent_path.as_ref() == Some(&r.path)
                            || r.path == normal_path
                            || r.path == idle_path
                            || native_path.as_ref() == Some(&r.path)
                            || r.path.ends_with("/discussion-prompt")
                            || r.path.ends_with("/implementation-prompt"))
                        && r.body["request_id"] == json!(self.id)
                })
                .map(|r| r.id);
        }
        let mcp_submitted = self.poll_mcp_prompt(app);
        let blocked = design::offline(app.online)
            .or(design::incompatible(incompatible))
            .or((!self.preparing_attachments.is_empty())
                .then_some(crate::tr!("Anhänge werden vorbereitet …")))
            .or(design::pending(
                self.request.is_some() || self.mcp_prompt_check.is_some(),
            ))
            .or(direct
                .as_ref()
                .map_or(session_blocked, |(blocked, _)| *blocked));
        if blocked.is_none()
            && ui.is_enabled()
            && ui.is_visible()
            && app.dialog.is_none()
            && app.image_preview.is_none()
        {
            app.session_attachment_target = Some((root, self.id));
        }
        footer.offer_attachments = true;
        footer.intent_delivery = intent_mode
            == Some(factory_protocol::intent_history::ComposerMode::Interject)
            || direct.is_none()
                && app.snapshot.as_deref().is_some_and(|s| {
                    s.commands
                        .iter()
                        .find(|c| c.session_root() == root)
                        .is_some_and(|c| c.agent_spec.as_ref().is_some_and(|spec| !spec.discussion))
                });
        footer.offer_delivery = reopen.is_none()
            && (direct.is_some()
                || footer.intent_delivery
                    && (native_queue || intent_path.is_some())
                    && blocked.is_none())
            && app
                .snapshot
                .as_deref()
                .is_some_and(|s| server_supports(s, SESSION_PROMPT_DELIVERY_CAPABILITY));
        let label =
            if intent_mode == Some(factory_protocol::intent_history::ComposerMode::Supplement) {
                crate::tr!("Ergänzen")
            } else if intent_mode == Some(factory_protocol::intent_history::ComposerMode::Rework)
                || reopen.is_some_and(|(_, implementation)| implementation)
            {
                crate::tr!("Nacharbeit anfordern")
            } else if footer.intent_delivery {
                crate::tr!("Reinrufen")
            } else {
                crate::tr!("Senden")
            };
        let (submit_from_prompt, submit) =
            session_prompt_bar_with_action(ui, root, footer, label, blocked, |ui| {
                self.show_body(ui, app)
            });
        let shortcut = ui.ctx().data_mut(|d| {
            d.remove_temp::<PromptDelivery>(egui::Id::new(("session-delivery-shortcut", root)))
        });
        let selected = footer.delivery.take();
        let delivery = if submit.clicked() {
            None
        } else {
            selected.or(shortcut)
        };
        if delivery.is_some() && !footer.offer_delivery && blocked.is_none() {
            app.project_notice(
                ToastKind::Error,
                Some(self.draft.project),
                crate::tr!("Diese Session unterstützt die Zustellaktion noch nicht."),
            );
            return None;
        }
        if footer.pick_attachments {
            app.backend.pick_attachments(self.id);
        }
        let mut submitted = mcp_submitted;
        if submit.clicked()
            || (submit.enabled()
                && (submit_from_prompt || delivery.is_some())
                && app.dialog.is_none())
        {
            let validation = if !self.has_prompt_content() {
                Err(crate::tr!("Bitte Text oder Anhänge angeben.").to_owned())
            } else {
                validate_images(&self.draft.images)
                    .and_then(|()| validate_files(&self.draft.files).map_err(str::to_string))
            };
            if let Err(error) = validation {
                app.project_notice(ToastKind::Error, Some(self.draft.project), error);
            } else {
                self.persist(app);
                let mut body =
                    if let Some((_, selection)) = direct.as_ref().filter(|_| !native_queue) {
                        json!(factory_protocol::directs::PromptDirect {
                            request_id: self.id,
                            prompt: self.draft.prompt.clone(),
                            selection: selection.clone(),
                            images: self.draft.images.clone(),
                            files: self.draft.files.clone(),
                        })
                    } else {
                        json!(PromptSession {
                            request_id: self.id,
                            prompt: self.draft.prompt.clone(),
                            images: self.draft.images.clone(),
                            files: self.draft.files.clone(),
                        })
                    };
                if intent_path.is_none()
                    && native_queue
                    && direct.is_none()
                    && app
                        .snapshot
                        .as_deref()
                        .is_some_and(|s| server_supports(s, SESSION_PROMPT_CONTINUATION_CAPABILITY))
                {
                    body["allow_continuation"] = json!(true);
                }
                if intent_path.as_ref().is_some_and(|p| p.ends_with("/inputs"))
                    || native_queue && footer.offer_delivery
                {
                    body["delivery"] = json!(delivery.unwrap_or(
                        if footer.intent_delivery
                            || intent_path.as_ref().is_some_and(|p| p.ends_with("/inputs"))
                        {
                            PromptDelivery::Steer
                        } else {
                            PromptDelivery::Queue
                        }
                    ));
                }
                let path = if intent_path.is_none()
                    && !native_queue
                    && delivery.is_some_and(|mode| mode != PromptDelivery::Queue)
                {
                    idle_path.clone()
                } else {
                    path.clone()
                };
                if direct.is_none()
                    && body
                        .pointer("/selection/optional_mcps")
                        .is_some_and(Value::is_array)
                {
                    let read = crate::model_settings::ephemeral(
                        app,
                        "GET",
                        format!("/v1/projects/{}/mcp/local", self.draft.project),
                        Value::Null,
                    );
                    self.mcp_prompt_check = Some((read, path, body));
                } else {
                    self.request =
                        Some(app.write(crate::tr!("Session prompten"), "POST", path, body));
                }
                submitted = self.request;
                if let Some(tab) = app
                    .tabs
                    .iter_mut()
                    .find(|tab| tab.root == native_root.unwrap_or(root))
                {
                    if let Some((intent, _)) = reopen {
                        tab.intent = Some(intent);
                    }
                    tab.selected_execution = None;
                    tab.follow = true;
                }
                self.dirty = true;
            }
        }
        if direct.is_some() && submitted.is_some() {
            self.release_submitted_prompt();
        }
        if self.dirty {
            self.persist(app);
            self.dirty = false;
        }
        submitted
    }

    pub(super) fn release_submitted_prompt(&mut self) {
        self.request = None;
        self.id = RequestId::new();
        self.draft.prompt.clear();
        self.draft.images.clear();
        self.draft.clipboard_images.clear();
        self.draft.files.clear();
        self.image_keys.clear();
        self.focused = false;
        self.dirty = true;
    }
}
