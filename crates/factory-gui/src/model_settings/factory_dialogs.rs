use super::*;

pub(crate) fn claude_runner_result(app: &mut App, outcome: &crate::local_runners::Outcome) {
    let pane = &mut app.models.pane;
    let Some(saving) = pane
        .claude_save
        .as_mut()
        .filter(|saving| saving.awaiting_runner)
    else {
        return;
    };
    match outcome {
        crate::local_runners::Outcome::Finished(_)
        | crate::local_runners::Outcome::ClaudeConsentSaved(_) => {
            saving.runners.pop_front();
            saving.awaiting_runner = false;
            pane.claude_refresh = None;
        }
        // The normal report handler displays the precise process/server error.
        // Keep already applied permissions; another Save retries only missing ones.
        _ => {
            pane.claude_save = None;
        }
    }
}

pub(super) fn claude_runner_state(runner: &ClaudeRunner) -> &'static str {
    if !runner.online {
        crate::tr!("Runner offline")
    } else if !runner.catalog_ready {
        crate::tr!("OpenCode-Modellkatalog nicht erreichbar")
    } else if runner.models.is_empty() {
        crate::tr!("Keine Claude-Agent-Modelle auf diesem Runner.")
    } else {
        crate::tr!("Modelle aus OpenCode")
    }
}

pub fn show_factory(ui: &mut egui::Ui, app: &mut App, defaults_bottom: Option<f32>) {
    if app.online && app.models.factory.value.is_none() && app.models.factory.request.is_some() {
        crate::skeleton::show(ui, crate::skeleton::Kind::Form);
        return;
    }
    let mut pane = std::mem::take(&mut app.models.pane);
    pane.show(ui, app, defaults_bottom);
    app.models.pane = pane;
}

pub(crate) fn factory_defaults_can_save(app: &App) -> bool {
    app.online
        && app
            .access
            .as_ref()
            .is_some_and(|a| a.role == DeviceRole::Admin)
        && app.models.pane.defaults_reload.is_none()
        && match app.models.pane.save {
            None => app.models.pane.draft.is_some(),
            Some(id) => {
                !app.in_flight.contains(&id)
                    && app
                        .settings
                        .pending
                        .iter()
                        .any(|request| request.server == app.server && request.id == id)
            }
        }
}

pub(crate) fn factory_defaults_saving(app: &App) -> bool {
    app.models.pane.defaults_reload.is_some()
        || app
            .models
            .pane
            .save
            .is_some_and(|id| app.in_flight.contains(&id))
}

pub(crate) fn save_factory_defaults(app: &mut App) {
    if factory_defaults_can_save(app) {
        let mut pane = std::mem::take(&mut app.models.pane);
        if let Some(id) = pane.save {
            app.responses.remove(&id);
            app.retry(id);
        } else if let Some(draft) = pane.draft.clone() {
            pane.send(app, draft);
        }
        app.models.pane = pane;
    }
}

pub fn show_add_dialog(ctx: &egui::Context, app: &mut App) {
    let mut pane = std::mem::take(&mut app.models.pane);
    if let Some(dialog) = &mut pane.cloud_usage {
        dialog.show(ctx, app);
    }
    if let Some(result) = pane.key_request.and_then(|id| app.responses.remove(&id)) {
        pane.key_request = None;
        match result {
            Ok(value) if value["connected"] == true => {
                let edited = pane.editing_access.take().is_some() || pane.editing_claude;
                pane.api_key.clear();
                pane.claude_refresh = None;
                pane.claude_runner = None;
                pane.editing_claude = false;
                let name = std::mem::take(&mut pane.name);
                pane.naming = false;
                let mut factory = std::mem::take(&mut app.models.factory);
                factory.fetch(app, "/v1/model-settings");
                app.models.factory = factory;
                let automatic =
                    serde_json::from_value::<ModelSelection>(value["automatic_default"].clone())
                        .ok();
                if setup_access_connected(app, automatic.clone()) {
                    // The onboarding continues directly to project creation.
                } else if let Some(model) = automatic {
                    app.dialog = Some(crate::dialogs::Dialog::ModelDefaultsConfigured {
                        model: format!("{} · {}", name.trim(), model.model_id),
                    });
                } else {
                    app.notice_success(if pane.provider == Provider::ClaudeAgent {
                        crate::tr!("Claude-Agent-Zugang gespeichert.")
                    } else if edited {
                        crate::tr!("Modellzugang gespeichert.")
                    } else {
                        crate::tr!("Modellzugang verbunden.")
                    });
                }
            }
            Ok(_) => app.notice_error(crate::tr!("Der Modellzugang wurde nicht bestätigt.")),
            Err(error) => app.notice_error(error.message),
        }
    }
    if pane.remove_access.is_some() {
        pane.show_remove_dialog(ctx, app);
    } else if pane.login.is_some() {
        pane.show_login(ctx, app);
    } else if pane.naming
        && (pane.editing_access.is_some()
            || matches!(
                pane.provider,
                Provider::Key(_) | Provider::OpenCodeFree | Provider::ClaudeAgent
            ))
    {
        pane.show_key_dialog(ctx, app);
    } else if pane.naming {
        let mut close = false;
        let response = egui::Modal::new(egui::Id::new("name-model-access"))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
            .show(ctx, |ui| {
                ui.set_width(
                    design::dialog_content_size(ctx.content_rect().size())
                        .x
                        .min(380.0),
                );
                let title = if pane.provider == Provider::Copilot {
                    crate::tr!("GitHub-Copilot-Zugang benennen")
                } else {
                    crate::tr!("OpenAI-Zugang benennen")
                };
                close = design::dialog_header(ui, title).clicked();
                ui.separator();
                ui.label("Name");
                let input = ui.add(
                    design::singleline(&mut pane.name)
                        .hint_text(design::input_hint(if pane.provider == Provider::Copilot {
                            crate::tr!("z. B. Arbeit")
                        } else {
                            crate::tr!("z. B. OpenAI Arbeit")
                        }))
                        .desired_width(f32::INFINITY),
                );
                if std::mem::take(&mut pane.focus_name) {
                    input.request_focus();
                }
                let name = pane.name.trim();
                let duplicate = app.models.factory.value.as_ref().is_some_and(|settings| {
                    settings
                        .accesses
                        .iter()
                        .any(|a| a.name.trim().to_lowercase() == name.to_lowercase())
                });
                if duplicate {
                    ui.colored_label(RED, crate::tr!("Dieser Name ist bereits vergeben."));
                }
                let blocked = design::offline(app.online)
                    .or(oauth_pending(app, None))
                    .or(name_blocked(name, duplicate));
                ui.separator();
                let bottom = ui.cursor().top();
                let (submit, cancel) = design::settings_footer(ui, bottom, |ui| {
                    let submit = design::accent_button(
                        ui,
                        egui::Button::new(crate::tr!("Weiter zur Anmeldung")),
                        blocked,
                        crate::app::BLUE.gamma_multiply(0.7),
                    )
                    .clicked();
                    let cancel = ui.button(crate::tr!("Abbrechen")).clicked();
                    (submit, cancel)
                });
                close |= cancel;
                if !close
                    && blocked.is_none()
                    && (submit
                        || (input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))))
                {
                    let (access, path) = pane.provider.new_access();
                    let begin = ephemeral(app, "POST", path, json!({"name":name}));
                    pane.login = Some(Login {
                        access,
                        begin,
                        prompt: None,
                        code: String::new(),
                        finish: None,
                        cancelling: false,
                        checking: false,
                    });
                    close = true;
                }
            });
        pane.naming = !(close || response.should_close());
    } else {
        pane.show_login(ctx, app);
    }
    app.models.pane = pane;
}
