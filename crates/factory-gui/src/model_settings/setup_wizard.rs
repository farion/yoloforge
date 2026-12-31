use super::*;

pub fn open_setup(app: &mut App) {
    app.models.prompted = true;
    app.models.setup_wizard = true;
    app.dialog = Some(crate::dialogs::Dialog::ModelSetupRequired);
}

pub(crate) fn cancel_setup(app: &mut App) {
    app.models.setup_wizard = false;
    app.models.setup_access_connected = false;
}

pub(super) fn setup_access_connected(app: &mut App, model: Option<ModelSelection>) -> bool {
    if !app.models.setup_wizard {
        return false;
    }
    app.models.setup_access_connected = true;
    if let Some(model) = model {
        if let Some(settings) = &mut app.models.factory.value {
            settings.default_model = Some(model);
        }
        app.models.setup_wizard = false;
        app.models.setup_access_connected = false;
        app.dialog = None;
        if app.available_projects().is_empty() {
            app.project_editor(None);
        } else {
            app.notice_success(crate::tr!("Modellprovider eingerichtet."));
        }
    } else {
        app.dialog = Some(crate::dialogs::Dialog::ModelSetupRequired);
    }
    true
}

pub(crate) fn show_setup_wizard(ui: &mut egui::Ui, app: &mut App, height: f32) {
    app.models.setup_wizard = true;
    let ready = app.models.ready_catalog();
    let mut pane = std::mem::take(&mut app.models.pane);
    let access_connected = app.models.setup_access_connected;
    let admin = app
        .access
        .as_ref()
        .is_some_and(|access| access.role == DeviceRole::Admin);
    let busy = pane.naming
        || pane.login.is_some()
        || pane.key_request.is_some()
        || pane.save.is_some()
        || pane.defaults_reload.is_some();
    let blocked = design::offline(app.online)
        .or(design::pending(busy))
        .or(app
            .models
            .configuration_pending()
            .then_some(crate::tr!("Modell-Anbieter werden geladen …")))
        .or(app
            .access
            .is_none()
            .then_some(crate::tr!("Factory-Zugang wird geprüft …")))
        .or((!admin).then_some(crate::tr!("Ein Admin-Zugang ist erforderlich.")));
    let mut chosen = app
        .models
        .factory
        .value
        .as_ref()
        .and_then(|settings| settings.default_model.clone());
    if let Some(draft) = &pane.draft {
        chosen = draft.default_model.clone();
    }
    let mut chosen_reasoning = pane
        .draft
        .as_ref()
        .or(app.models.factory.value.as_ref())
        .and_then(|settings| settings.reasoning.get("default").cloned())
        .unwrap_or_default();
    if access_connected && admin && ready.iter().any(|access| access.id == CLAUDE_AGENT_ACCESS) {
        pane.refresh_claude_runners(app);
        if pane.claude_options.error.is_some() {
            // A retry must obtain fresh consent, not re-enable a stale cached grant.
            pane.claude_options.value = None;
        }
    }
    // factoryd rejects Claude Agent as default model until it runs with the Factory consent.
    let claude_unavailable = pane
        .claude_options
        .value
        .as_ref()
        .is_some_and(|options| !options.factory_granted)
        && ready.iter().any(|access| access.id == CLAUDE_AGENT_ACCESS);
    let ready: Vec<_> = ready
        .into_iter()
        .filter(|access| !(claude_unavailable && access.id == CLAUDE_AGENT_ACCESS))
        .collect();
    if claude_unavailable
        && chosen
            .as_ref()
            .is_some_and(|model| model.access_id == CLAUDE_AGENT_ACCESS)
    {
        chosen = None;
    }
    egui::ScrollArea::vertical().id_salt("model-setup-wizard-body")
        .max_height((height - design::SETTINGS_FOOTER_HEIGHT - 12.0).max(0.0))
        .min_scrolled_height(0.0).auto_shrink([false, true]).show(ui, |ui| {
            if access_connected {
                ui.label(egui::RichText::new(crate::tr!("Schritt 2: Default Model auswählen")).strong());
                ui.label(crate::tr!("Der Provider ist verbunden. Wähle das Standardmodell für deine Factory."));
                if ready.iter().any(|access| access.id == CLAUDE_AGENT_ACCESS) || claude_unavailable {
                    if let Some(error) = &pane.claude_options.error {
                        ui.colored_label(RED, crate::tr!("Claude-Freigabe der Factory konnte nicht geprüft werden: {}. Die Abfrage wird automatisch erneut versucht.", error));
                    }
                }
                if claude_unavailable {
                    let restart = app.server == crate::persistence::LOCAL_FACTORY_URL && app.settings.local_factory_claude_login.is_some();
                    ui.colored_label(MUTED, if restart {
                        crate::tr!("Claude Agent ist als Default Model erst nach einem Neustart von YoloForge wählbar, weil die Factory-Freigabe erst dann wirkt. Starte YoloForge neu oder verbinde einen anderen Provider.")
                    } else {
                        crate::tr!("Claude Agent ist für diese Factory nicht freigegeben und kann deshalb nicht Default Model sein. Dafür muss factoryd mit --claude-agent-config-dir laufen; verbinde sonst einen anderen Provider.")
                    });
                } else if ready.is_empty() {
                    ui.label(crate::tr!("Der Provider liefert noch keine nutzbaren Modelle. Du kannst einen anderen Provider verbinden."));
                }
                design::action_scope(ui, blocked, |ui| {
                    if choice(ui, "setup-default-model", &ready, &mut chosen, crate::tr!("Modell auswählen"), blocked) {
                        normalize_reasoning(&ready,chosen.as_ref(),&mut chosen_reasoning);
                    }
                });
                design::settings_field(ui,crate::tr!("Reasoning"),|ui| {
                    reasoning_choice(ui,"setup-default-reasoning",&ready,chosen.as_ref(),&mut chosen_reasoning,blocked);
                });
            } else {
                ui.label(egui::RichText::new(crate::tr!("Schritt 1: Modellprovider hinzufügen")).strong());
                ui.label(crate::tr!("Wähle einen Provider. Im nächsten Schritt verbindest du ihn mit derselben Anmeldung wie in den Settings."));
                ui.add_space(12.0);
                design::settings_field(ui, crate::tr!("Provider"), |ui| {
                    design::action_scope(ui, blocked, |ui| { pane.provider_picker(ui); });
                });
                ui.add_space(8.0);
                ui.label(crate::tr!("Die Factory richtet danach automatisch ein Default Model ein. Anschließend legst du dein erstes Projekt an."));
            }
            if app.access.is_none() {
                ui.horizontal(|ui| { ui.spinner(); ui.label(crate::tr!("Factory-Zugang wird geprüft …")); });
            } else if !admin {
                ui.add_space(8.0);
                ui.colored_label(MUTED, crate::tr!("Nur Factory-Admins können Zugänge und Standardmodelle ändern."));
            }
            if let Some(error) = app.models.factory.error.clone() {
                ui.colored_label(RED, error);
                if ui.button(crate::tr!("Erneut versuchen")).clicked() {
                    let mut factory = std::mem::take(&mut app.models.factory);
                    factory.fetch(app, "/v1/model-settings");
                    app.models.factory = factory;
                }
            }
        });
    ui.separator();
    design::dialog_footer(ui, |ui| {
        let claude_blocked = chosen
            .as_ref()
            .is_some_and(|model| model.access_id == CLAUDE_AGENT_ACCESS)
            && (pane.claude_options.value.is_none() || pane.claude_options.error.is_some());
        let next = design::accent_button(
            ui,
            egui::Button::new(if access_connected {
                crate::tr!("Weiter")
            } else {
                crate::tr!("Weiter zur Anmeldung")
            }),
            blocked
                .or((access_connected && chosen.is_none())
                    .then_some(crate::tr!("Wähle zuerst ein Modell.")))
                .or((access_connected && claude_blocked).then(|| {
                    pane.claude_options
                        .error
                        .as_deref()
                        .unwrap_or_else(|| crate::tr!("Claude-Freigabe der Factory wird geprüft …"))
                })),
            crate::app::BLUE.gamma_multiply(0.7),
        );
        #[cfg(test)]
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::new("test-model-setup-next"),
                (next.rect, next.enabled()),
            )
        });
        if next.clicked() {
            if access_connected {
                if let Some(mut settings) = app.models.factory.value.clone() {
                    pane.defaults_base = Some(settings.clone());
                    settings.default_model = chosen.clone();
                    settings
                        .reasoning
                        .insert("default".into(), chosen_reasoning.clone());
                    settings.reasoning.retain(|_, value| !value.is_inherited());
                    pane.draft = Some(settings.clone());
                    pane.send(app, settings);
                }
            } else {
                pane.naming = true;
                pane.focus_name = true;
                pane.editing_claude = false;
                pane.claude_runner = None;
                pane.claude_consent = Default::default();
                pane.claude_refresh = None;
            }
        }
        if access_connected
            && ui
                .button(crate::tr!("Anderen Provider verbinden"))
                .clicked()
        {
            app.models.setup_access_connected = false;
        }
    });
    if access_connected {
        if let Some(mut settings) = app.models.factory.value.clone() {
            settings.default_model = chosen;
            settings
                .reasoning
                .insert("default".into(), chosen_reasoning);
            settings.reasoning.retain(|_, value| !value.is_inherited());
            pane.draft = Some(settings);
        }
    }
    app.models.pane = pane;
}

pub fn open_defaults(app: &mut App) {
    open_model_section(app, ProjectSection::DefaultModels);
}

pub(super) fn open_model_section(app: &mut App, section: ProjectSection) {
    app.set_page(Page::Settings);
    app.factory_settings
        .get_or_insert_with(ProjectSettings::factory)
        .selected = section;
}
