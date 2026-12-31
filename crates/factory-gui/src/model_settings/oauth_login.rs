use super::*;

impl FactoryPane {
    pub(super) fn show_login(&mut self, ctx: &egui::Context, app: &mut App) {
        let Some(mut login) = self.login.take() else {
            return;
        };
        let copilot = is_copilot_access(&login.access);
        if let Some(result) = app.responses.remove(&login.begin) {
            match result {
                Ok(value) => {
                    match serde_json::from_value(value) {
                        Ok(prompt) => {
                            let prompt: Prompt = prompt;
                            if !login.cancelling {
                                ctx.open_url(egui::OpenUrl::new_tab(&prompt.url));
                                if prompt.mode == "auto" {
                                    login.finish = Some(submit_completion(
                                        app,
                                        &login.access,
                                        &prompt.id,
                                        Value::Null,
                                    ));
                                }
                            }
                            login.prompt = Some(prompt);
                        }
                        Err(_) => {
                            app.notice(
                            if copilot { crate::tr!("Die Factory hat keine gültige GitHub-Anmeldung zurückgegeben.") }
                            else { crate::tr!("Die Factory hat keine gültige ChatGPT-Anmeldung zurückgegeben.") },
                        );
                            return;
                        }
                    }
                }
                Err(error) => {
                    if !login.cancelling
                        && !login.checking
                        && (error.uncertain || error.message.contains("HTTP 409"))
                    {
                        login.checking = true;
                        login.begin = ephemeral(app, "GET", oauth_path(&login.access), Value::Null);
                        self.login = Some(login);
                        return;
                    }
                    if !login.cancelling {
                        app.notice_error(error.message);
                    }
                    return;
                }
            }
        }
        if let Some(result) = login
            .finish
            .and_then(|id| app.responses.remove(&id))
            .filter(|r| login.cancelling || !r.as_ref().is_err_and(|error| error.uncertain))
        {
            match result {
                Ok(value) if value["cancelled"] == true => {
                    let mut factory = std::mem::take(&mut app.models.factory);
                    factory.fetch(app, "/v1/model-settings");
                    app.models.factory = factory;
                }
                Ok(value) if value["connected"] == true => {
                    self.status.remove(&login.access);
                    let automatic = serde_json::from_value::<ModelSelection>(
                        value["automatic_default"].clone(),
                    )
                    .ok();
                    let access_name = self.name.trim().to_owned();
                    if self.editing_access.as_deref() != Some(login.access.as_str()) {
                        self.name.clear();
                    }
                    let mut factory = std::mem::take(&mut app.models.factory);
                    factory.fetch(app, "/v1/model-settings");
                    app.models.factory = factory;
                    if setup_access_connected(app, automatic.clone()) {
                        // The onboarding continues directly to project creation.
                    } else if let Some(model) = automatic {
                        app.dialog = Some(crate::dialogs::Dialog::ModelDefaultsConfigured {
                            model: if access_name.is_empty() {
                                model.model_id
                            } else {
                                format!("{access_name} · {}", model.model_id)
                            },
                        });
                    } else {
                        app.notice_success(if copilot {
                            crate::tr!("GitHub Copilot verbunden.")
                        } else {
                            crate::tr!("ChatGPT-Zugang verbunden.")
                        });
                    }
                }
                Ok(value) => app.notice_error(completion_next_step(&value)),
                Err(error) => {
                    self.status.remove(&login.access);
                    if login.cancelling {
                        app.notice_error(error.message);
                    } else {
                        app.notice_error(completion_next_step(&Value::Null));
                    }
                }
            }
            return;
        }
        if login.cancelling && login.finish.is_none() {
            login.cancel(app);
        }
        let modal = egui::Modal::new(egui::Id::new("chatgpt-login"))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
            .show(ctx, |ui| {
                ui.set_width(
                    design::dialog_content_size(ctx.content_rect().size())
                        .x
                        .min(380.0),
                );
                let heading = if copilot {
                    crate::tr!("Mit GitHub verbinden")
                } else {
                    crate::tr!("Mit ChatGPT verbinden")
                };
                let close = design::dialog_header(ui, heading).clicked();
                ui.separator();
                if let Some(prompt) = &login.prompt {
                    if let Some(code) = prompt
                        .instructions
                        .strip_prefix("Enter code:")
                        .map(str::trim)
                        .filter(|code| !code.is_empty())
                    {
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                egui::Label::new(egui::RichText::new(code).monospace().size(22.0))
                                    .selectable(true)
                                    .wrap(),
                            );
                            if design::icon_button(
                                ui,
                                egui_phosphor::regular::COPY_SIMPLE,
                                crate::tr!("Code kopieren"),
                                None,
                            )
                            .clicked()
                            {
                                ui.ctx().copy_text(code.to_owned());
                            }
                        });
                    } else if !prompt.instructions.is_empty() {
                        ui.add(
                            egui::Label::new(&prompt.instructions)
                                .selectable(true)
                                .wrap(),
                        );
                    }
                    if prompt.mode == "code" && login.finish.is_none() && !login.cancelling {
                        let input = ui.add(
                            design::singleline(&mut login.code)
                                .password(true)
                                .hint_text(design::input_hint(crate::tr!(
                                    "Bestätigungscode · mit Enter senden"
                                ))),
                        );
                        if app.online
                            && !login.code.trim().is_empty()
                            && input.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            let code = std::mem::take(&mut login.code);
                            login.finish = Some(submit_completion(
                                app,
                                &login.access,
                                &prompt.id,
                                json!(code),
                            ));
                        }
                    }
                }
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(if login.cancelling {
                        crate::tr!("Anmeldung wird abgebrochen …")
                    } else if login.finish.is_some() && !app.online {
                        crate::tr!("Wartet auf Verbindung zu dieser Factory.")
                    } else if login.finish.is_some_and(|id| app.delivery_waiting(id)) {
                        crate::tr!("Die App gleicht die Zustellung automatisch ab.")
                    } else if login.prompt.is_some() && copilot {
                        crate::tr!("Warte auf GitHub …")
                    } else if login.prompt.is_some() {
                        crate::tr!("Warte auf ChatGPT …")
                    } else {
                        crate::tr!("Anmeldung wird vorbereitet …")
                    });
                });
                ui.add_space(8.0);
                let cancel = ui
                    .horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            design::button(
                                ui,
                                egui::Button::new(crate::tr!("Abbrechen")),
                                login.cancelling.then_some(crate::tr!(
                                    "Die Anmeldung wird bereits abgebrochen."
                                )),
                            )
                            .clicked()
                        })
                    })
                    .inner
                    .inner;
                (close, cancel)
            });
        if modal.inner.0 || modal.should_close() {
            if login.finish.is_some() && !login.cancelling {
                return;
            }
            if !login.cancelling {
                login.cancel(app);
            }
        } else if modal.inner.1 && !login.cancelling {
            login.cancel(app);
        }
        self.login = Some(login);
    }
}

pub(super) fn submit_completion(app: &mut App, access: &str, attempt: &str, code: Value) -> u64 {
    app.write(
        crate::tr!("Anmeldung abschließen"),
        "POST",
        format!("{}/complete", oauth_path(access)),
        json!({"attempt_id":attempt,"code":code}),
    )
}

pub(super) fn oauth_pending(app: &App, access: Option<&str>) -> Option<&'static str> {
    let path = access.map(|id| format!("{}/complete", oauth_path(id)));
    app.settings
        .pending
        .iter()
        .any(|r| {
            r.server == app.server
                && crate::backend::oauth_completion_path(&r.method, &r.path)
                && path.as_ref().is_none_or(|path| r.path == *path)
        })
        .then_some(crate::tr!("Die App gleicht die Zustellung automatisch ab."))
}

pub(super) fn completion_next_step(value: &Value) -> &'static str {
    match value["state"].as_str() {
        Some("wrong_account") => crate::tr!("Starte die Anmeldung mit dem bisher für diesen Modellzugang verwendeten Konto."),
        Some("not_imported") => crate::tr!("Der Anbieter hat die Anmeldung abgeschlossen. Prüfe den Zugang und den Modellkatalog in der Factory, bevor du neu anmeldest."),
        Some("expired") => crate::tr!("Die Factory hat keinen Abschluss für diesen Versuch gespeichert. Prüfe den Modellzugang, bevor du die Anmeldung neu startest."),
        _ => crate::tr!("Prüfe zuerst den Modellzugang beim Anbieter und in der Factory. Starte die Anmeldung nur neu, wenn der Zugang nicht verbunden ist."),
    }
}

pub(crate) fn observe_completion(
    app: &mut App,
    id: u64,
    result: &Result<Value, crate::backend::Failure>,
) {
    let owned = app
        .models
        .pane
        .login
        .as_ref()
        .is_some_and(|l| l.finish == Some(id));
    match result {
        Err(error) => {
            app.action_errors
                .push((crate::overview::now_ms(), error.message.clone()));
            if app.action_errors.len() > 50 {
                app.action_errors.remove(0);
            }
            if !error.uncertain && !owned {
                app.notice_error(completion_next_step(&Value::Null));
            }
        }
        Ok(value) if !owned && value["connected"] == true => {
            app.models.factory.value = None;
            app.notice_success(crate::tr!("Modellzugang verbunden."));
        }
        Ok(value) if !owned && value["cancelled"] != true => {
            app.notice_error(completion_next_step(value))
        }
        _ => {}
    }
}

pub(super) fn merge_defaults(
    base: &FactoryModelSettings,
    draft: &FactoryModelSettings,
    mut current: FactoryModelSettings,
) -> FactoryModelSettings {
    if base.default_model != draft.default_model {
        current.default_model.clone_from(&draft.default_model);
    }
    if base.reasoning != draft.reasoning {
        current.reasoning.clone_from(&draft.reasoning);
    }
    macro_rules! changed_roles {
        ($($role:ident),* $(,)?) => { $(
            if base.roles.$role != draft.roles.$role { current.roles.$role.clone_from(&draft.roles.$role); }
        )* };
    }
    changed_roles!(
        orchestrator,
        implementer,
        reviewer,
        supervisor,
        memorizer,
        merger
    );
    current
}

impl Login {
    pub(super) fn cancel(&mut self, app: &mut App) {
        self.cancelling = true;
        self.code.clear();
        if let Some(prompt) = &self.prompt {
            self.finish = Some(ephemeral(
                app,
                "POST",
                format!("{}/cancel", oauth_path(&self.access)),
                json!({"attempt_id":prompt.id}),
            ));
        }
    }
}

pub(super) fn oauth_path(id: &str) -> String {
    let provider = if is_copilot_access(id) {
        COPILOT_INTEGRATION
    } else {
        "openai"
    };
    format!("/v1/model-settings/accesses/{id}/{provider}/oauth")
}

pub(super) fn settled_save(
    app: &mut App,
    request: Option<u64>,
) -> Option<Result<Value, crate::backend::Failure>> {
    let id = request?;
    if app
        .responses
        .get(&id)
        .is_some_and(|r| r.as_ref().is_err_and(|e| e.uncertain))
    {
        app.responses.remove(&id);
        return None;
    }
    app.responses.remove(&id)
}
