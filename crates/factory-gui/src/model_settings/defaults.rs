use super::*;

impl FactoryPane {
    pub(super) fn edit_request(&self) -> Option<(String, Value)> {
        let id = self.editing_access.as_ref()?;
        let mut payload = json!({"name":self.name.trim()});
        if !self.api_key.trim().is_empty() {
            payload["key"] = json!(self.api_key.trim());
        }
        if !self.endpoint.trim().is_empty() {
            payload["url"] = json!(self.endpoint.trim());
        }
        Some((format!("/v1/model-settings/accesses/{id}"), payload))
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, app: &mut App, defaults_bottom: Option<f32>) {
        if !app.models.managed() {
            if let Some(error) = &app.models.setup.error {
                ui.colored_label(RED, error);
            } else if app.models.setup.value.is_some() {
                ui.label(crate::tr!(
                    "Diese Factory wurde ohne zentralen Modell-Gateway gestartet."
                ));
            } else {
                ui.label(crate::tr!(
                    "Verbindung und OpenCode-Einrichtung werden geprüft …"
                ));
            }
            return;
        }
        let Some(saved) = app.models.factory.value.clone() else {
            ui.label(crate::tr!("Modell-Anbieter werden geladen …"));
            if let Some(error) = &app.models.factory.error {
                ui.colored_label(RED, error);
            }
            return;
        };
        let admin = app
            .access
            .as_ref()
            .is_some_and(|a| a.role == DeviceRole::Admin);
        let blocked = design::offline(app.online)
            .or((!admin).then_some(crate::tr!("Ein Admin-Zugang ist erforderlich.")))
            .or(design::saving(
                self.save.is_some() || self.defaults_reload.is_some(),
            ));
        if let Some(bottom) = defaults_bottom {
            self.show_defaults(ui, saved, blocked, bottom);
            return;
        }
        self.show_providers(ui, app, &saved, admin, blocked);
    }

    pub(super) fn settle_defaults(
        &mut self,
        app: &mut App,
        factory: &mut Load<FactoryModelSettings>,
    ) {
        if let Some((id, base, draft)) = self.defaults_reload.take() {
            match app.responses.remove(&id) {
                None => self.defaults_reload = Some((id, base, draft)),
                Some(Ok(value)) => {
                    if let Ok(current) = serde_json::from_value::<FactoryModelSettings>(value) {
                        let merged = merge_defaults(&base, &draft, current.clone());
                        factory.value = Some(current.clone());
                        factory.request = None;
                        self.defaults_base = Some(current.clone());
                        self.draft = (merged != current).then_some(merged.clone());
                        if self.draft.is_some() {
                            self.send(app, merged);
                        }
                    } else {
                        app.notice_error(crate::tr!(
                            "Die Default-Modelle konnten nicht gespeichert werden."
                        ));
                    }
                }
                Some(Err(_)) => app.notice_error(crate::tr!(
                    "Die Default-Modelle konnten nicht gespeichert werden."
                )),
            }
            return;
        }
        if self.save.is_none() {
            self.save = app
                .settings
                .pending
                .iter()
                .find(|p| p.server == app.server && p.path == "/v1/model-settings")
                .map(|p| p.id);
        }
        if let Some(result) = settled_save(app, self.save) {
            self.save = None;
            match result {
                Ok(value) => match serde_json::from_value::<FactoryModelSettings>(value) {
                    Ok(saved) => {
                        self.draft = None;
                        self.defaults_base = None;
                        factory.value = Some(saved);
                        factory.request = None;
                    }
                    Err(_) => app.project_notice(
                        crate::app::ToastKind::Warning,
                        None,
                        crate::tr!("Speichern nicht eindeutig bestätigt."),
                    ),
                },
                Err(error) => {
                    if let (Some(base), Some(draft)) = (&self.defaults_base, &self.draft) {
                        if error.message.contains("Factory HTTP 409 Conflict") {
                            let id =
                                ephemeral(app, "GET", "/v1/model-settings".into(), Value::Null);
                            self.defaults_reload = Some((id, base.clone(), draft.clone()));
                            return;
                        }
                    }
                    app.notice_error(crate::tr!(
                        "Die Default-Modelle konnten nicht gespeichert werden: {}",
                        error.message
                    ));
                }
            }
        }
    }

    pub(super) fn show_providers(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        saved: &FactoryModelSettings,
        admin: bool,
        blocked: Option<&str>,
    ) {
        if admin && saved.accesses.iter().any(|a| a.id == CLAUDE_AGENT_ACCESS) {
            self.refresh_claude_runners(app);
        }
        if !admin {
            ui.colored_label(
                MUTED,
                crate::tr!("Nur Factory-Admins können Zugänge und Standardmodelle ändern."),
            );
        }
        ui.add_space(8.0);
        design::section_heading(ui, crate::tr!("Anbieter hinzufügen"));
        ui.horizontal_wrapped(|ui| {
            let blocked = blocked.or(design::pending(
                self.login.is_some() || self.key_request.is_some() || self.claude_save.is_some(),
            ));
            ui.add_enabled_ui(blocked.is_none(), |ui| {
                design::disabled_tooltip(self.provider_picker(ui), blocked);
                let already_added = saved.accesses.iter().any(|access| {
                    (self.provider == Provider::OpenCodeFree && access.id == OPENCODE_FREE_ACCESS)
                        || (self.provider == Provider::ClaudeAgent
                            && access.id == CLAUDE_AGENT_ACCESS)
                });
                if design::button(
                    ui,
                    egui::Button::new(crate::tr!("Hinzufügen")),
                    blocked.or(already_added
                        .then_some(crate::tr!("Dieser Anbieter ist bereits hinzugefügt."))),
                )
                .clicked()
                {
                    self.naming = true;
                    self.focus_name = true;
                    self.editing_claude = false;
                    self.editing_access = None;
                    self.name.clear();
                    self.api_key.clear();
                    self.endpoint.clear();
                    self.claude_runner = None;
                    self.claude_consent = Default::default();
                    self.claude_refresh = None;
                }
            });
        });
        ui.add_space(12.0);
        design::section_heading(ui, crate::tr!("Vorhandene Zugänge"));
        if saved.accesses.is_empty() {
            ui.colored_label(MUTED, crate::tr!("Noch keine Zugänge verbunden."));
        }
        for access in &saved.accesses {
            let status = self.status.entry(access.id.clone()).or_default();
            status.load(
                app,
                &format!("/v1/model-settings/accesses/{}/status", access.id),
            );
            ui.push_id(&access.id, |ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), design::LIST_ROW_HEIGHT),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        let blocked =
                            blocked
                                .or(oauth_pending(app, Some(&access.id)))
                                .or(design::pending(
                                    self.login.is_some()
                                        || self.remove_request.is_some()
                                        || self.key_request.is_some()
                                        || self.claude_save.is_some(),
                                ));
                        let remove = design::icon_button(
                            ui,
                            egui_phosphor::regular::TRASH,
                            crate::tr!("Modellzugang löschen"),
                            blocked.or(design::pending(self.key_request.is_some())),
                        );
                        if remove.clicked() {
                            self.remove_access = Some((access.id.clone(), access.name.clone()));
                        }
                        if access.id != CLAUDE_AGENT_ACCESS && admin {
                            let edit = design::icon_button(
                                ui,
                                egui_phosphor::regular::PENCIL_SIMPLE,
                                crate::tr!("Modellzugang bearbeiten"),
                                blocked,
                            );
                            #[cfg(test)]
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(
                                    egui::Id::new(("test-provider-edit", &access.id)),
                                    edit.rect,
                                )
                            });
                            if edit.clicked() {
                                self.provider =
                                    Provider::of(&access.id, "").unwrap_or(Provider::ChatGpt);
                                self.editing_access = Some(access.id.clone());
                                self.editing_claude = false;
                                self.name = access.name.clone();
                                self.endpoint.clear();
                                self.api_key.clear();
                                self.focus_name = true;
                                self.naming = true;
                            }
                        }
                        if KeyModelProvider::from_access_id(&access.id)
                            == Some(KeyModelProvider::Gemini)
                            && admin
                        {
                            if design::icon_button(
                                ui,
                                egui_phosphor::regular::GAUGE,
                                crate::tr!("Gemini-Kontingentanzeige einrichten"),
                                blocked,
                            )
                            .clicked()
                            {
                                cloud_usage::Dialog::open(
                                    &mut self.cloud_usage,
                                    &access.id,
                                    &access.name,
                                    &app.server,
                                );
                            }
                        }
                        if access.id == CLAUDE_AGENT_ACCESS && admin {
                            if design::icon_button(
                                ui,
                                egui_phosphor::regular::PENCIL_SIMPLE,
                                crate::tr!("Claude-Agent-Zugang bearbeiten"),
                                blocked,
                            )
                            .clicked()
                            {
                                self.provider = Provider::ClaudeAgent;
                                self.name = access.name.clone();
                                self.endpoint.clear();
                                self.api_key.clear();
                                self.claude_runner =
                                    self.claude_options.value.as_ref().and_then(|o| o.selected);
                                self.claude_consent = Default::default();
                                self.claude_refresh = None;
                                self.editing_claude = true;
                                self.editing_access = None;
                                self.naming = true;
                            }
                            let label = match self.claude_options.value.as_ref() {
                                Some(o) => {
                                    match o.runners.iter().find(|r| Some(r.id) == o.selected) {
                                        Some(r) => {
                                            format!("{} · {}", r.name, claude_runner_state(r))
                                        }
                                        None => {
                                            crate::tr!("Wartet auf Claude-Modelle eines Runners.")
                                                .to_owned()
                                        }
                                    }
                                }
                                None => self.claude_options.error.clone().unwrap_or_else(|| {
                                    crate::tr!("Lokale Runner werden geladen …").to_owned()
                                }),
                            };
                            design::InfoTooltip::new(&access.name, &label)
                                .section(crate::tr!("Models"), access.models.join(", "))
                                .show(
                                    ui.add(
                                        egui::Label::new(egui::RichText::new(&label).color(MUTED))
                                            .truncate(),
                                    ),
                                );
                        } else {
                            match status.value.as_ref().map(|status| status.state.as_str()) {
                                Some("checking") => {
                                    ui.colored_label(MUTED, crate::tr!("Wird geprüft …"));
                                }
                                Some("local_only") => {
                                    ui.colored_label(MUTED, crate::tr!("Nur lokale Runner"));
                                }
                                Some("ready") => {
                                    ui.colored_label(crate::app::GREEN, crate::tr!("Verbunden"));
                                }
                                Some(_)
                                    if matches!(
                                        access.id.as_str(),
                                        OPENCODE_FREE_ACCESS | CLAUDE_AGENT_ACCESS
                                    ) || KeyModelProvider::from_access_id(&access.id)
                                        .is_some() =>
                                {
                                    ui.colored_label(RED, crate::tr!("Zugang nicht verfügbar"));
                                }
                                Some(state) => {
                                    let action = if state == "not_connected"
                                        && is_copilot_access(&access.id)
                                    {
                                        crate::tr!("Mit GitHub verbinden")
                                    } else if state == "not_connected" {
                                        crate::tr!("Mit ChatGPT verbinden")
                                    } else {
                                        crate::tr!("Erneut anmelden")
                                    };
                                    if design::button(ui, egui::Button::new(action), blocked)
                                        .clicked()
                                    {
                                        let begin = ephemeral(
                                            app,
                                            "POST",
                                            oauth_path(&access.id),
                                            Value::Null,
                                        );
                                        self.login = Some(Login {
                                            access: access.id.clone(),
                                            begin,
                                            prompt: None,
                                            code: String::new(),
                                            finish: None,
                                            cancelling: false,
                                            checking: false,
                                        });
                                    }
                                    if state != "not_connected" {
                                        ui.colored_label(RED, crate::tr!("Zugang nicht verfügbar"));
                                    }
                                }
                                None => {
                                    ui.colored_label(
                                        MUTED,
                                        status
                                            .error
                                            .as_deref()
                                            .unwrap_or(crate::tr!("Wird geprüft …")),
                                    );
                                }
                            }
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(egui::RichText::new(&access.name).strong())
                                    .truncate(),
                            )
                            .on_hover_text(&access.name);
                        });
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(
                                egui::Id::new(("test-provider-row", &access.id)),
                                ui.min_rect(),
                            )
                        });
                    },
                );
            });
        }
    }

    pub(super) fn show_defaults(
        &mut self,
        ui: &mut egui::Ui,
        saved: FactoryModelSettings,
        blocked: Option<&str>,
        bottom: f32,
    ) {
        let mut draft = self.draft.clone().unwrap_or_else(|| saved.clone());
        let state = |a: &ModelAccess| {
            self.status
                .get(&a.id)
                .and_then(|s| s.value.as_ref())
                .map(|s| s.state.as_str())
        };
        let ready: Vec<_> = saved
            .accesses
            .iter()
            .filter(|a| matches!(state(a), Some("ready" | "local_only" | "checking")))
            .cloned()
            .collect();
        egui::ScrollArea::vertical()
            .id_salt("factory-default-models-fields")
            .max_height((bottom - ui.cursor().top()).max(0.0))
            .show(ui, |ui| {
                if saved
                    .accesses
                    .iter()
                    .all(|a| matches!(state(a), Some("not_connected" | "unavailable")))
                {
                    ui.label(
                        egui::RichText::new(crate::tr!("Verbinde zuerst einen Anbieter."))
                            .color(MUTED),
                    );
                    ui.add_space(6.0);
                }
                model_choices::model_reasoning_row(
                    ui,
                    "factory-default",
                    crate::tr!("Standardmodell"),
                    &ready,
                    &mut draft.default_model,
                    draft.reasoning.entry("default".into()).or_default(),
                    None,
                    crate::tr!("Nicht eingerichtet"),
                    blocked,
                );
                draft.reasoning.retain(|_, value| !value.is_inherited());
                ui.add_space(16.0);
                design::section_heading(ui, crate::tr!("Agenten Overrides"));
                ui.label(
                    egui::RichText::new(crate::tr!("Überschreibe die Modelle pro Agent"))
                        .color(MUTED),
                );
                ui.add_space(6.0);
                ui.add_enabled_ui(blocked.is_none(), |ui| {
                    roles(
                        ui,
                        "factory-models",
                        &ready,
                        &mut draft.roles,
                        &mut draft.reasoning,
                        &RoleModels::default(),
                        draft.default_model.as_ref(),
                        blocked,
                    );
                });
            });
        let base = self.defaults_base.get_or_insert(saved);
        self.draft = (draft != *base).then_some(draft);
        if self.draft.is_none() {
            self.defaults_base = None;
        }
    }

    pub(super) fn send(&mut self, app: &mut App, settings: FactoryModelSettings) {
        self.save = Some(app.write(
            crate::tr!("Factory-Modelle speichern"),
            "PUT",
            "/v1/model-settings".into(),
            json!(SetFactoryModels {
                request_id: RequestId::new(),
                settings
            }),
        ));
    }
}
