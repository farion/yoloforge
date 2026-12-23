use crate::{
    app::{App, MUTED, RED},
    design,
    model::Page,
    project_settings::{ProjectSection, ProjectSettings},
};
use factory_core::{DeviceRole, ProjectId, RequestId, RunnerId};
use factory_protocol::models::*;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
mod cloud_usage;

pub struct Load<T> {
    pub value: Option<T>,
    request: Option<u64>,
    pub error: Option<String>,
}
impl<T> Default for Load<T> {
    fn default() -> Self {
        Self {
            value: None,
            request: None,
            error: None,
        }
    }
}

impl<T: DeserializeOwned> Load<T> {
    pub(crate) fn is_pending(&self)->bool {self.request.is_some()}
    pub fn fetch(&mut self, app: &mut App, path: &str) {
        self.request = Some(ephemeral(app, "GET", path.into(), Value::Null));
        self.error = None;
    }

    pub fn settle(&mut self, app: &mut App) {
        let Some(result) = self.request.and_then(|id| app.responses.remove(&id)) else {
            return;
        };
        self.request = None;
        match result {
            Ok(value) => match serde_json::from_value(value) {
                Ok(value) => self.value = Some(value),
                Err(_) => self.error = Some(crate::tr!("Unerwartete Antwort der Factory.").into()),
            },
            Err(error) => self.error = Some(error.message),
        }
    }

    pub fn load(&mut self, app: &mut App, path: &str) {
        self.settle(app);
        if app.online && self.request.is_none() && self.error.is_none() && self.value.is_none() {
            self.fetch(app, path);
        }
    }
}

#[derive(serde::Deserialize)]
struct Setup {
    managed: bool,
}

#[derive(Default)]
pub struct Models {
    setup: Load<Setup>,
    pub factory: Load<FactoryModelSettings>,
    pub projects: BTreeMap<ProjectId, Load<ProjectModelSettings>>,
    project_panes: BTreeMap<ProjectId, ProjectPane>,
    prompted: bool,
    setup_wizard: bool,
    setup_access_connected: bool,
    next_refresh: Option<Instant>,
    next_status: Option<Instant>,
    pane: FactoryPane,
}

impl Models {
    pub(crate) fn setup_pending(&self) -> bool {
        self.setup.value.is_none() && self.setup.request.is_some()
    }

    pub(crate) fn configuration_pending(&self) -> bool {
        self.setup_pending() || (self.managed() && self.factory.value.is_none() && self.factory.request.is_some())
    }

    pub fn managed(&self) -> bool {
        self.setup.value.as_ref().is_some_and(|s| s.managed)
    }

    pub fn needs_setup(&self) -> bool {
        self.managed()
            && self
                .factory
                .value
                .as_ref()
                .is_some_and(|s| s.default_model.is_none())
    }

    fn tick(&mut self, app: &mut App) {
        self.setup.load(app, "/v1/model-settings/setup");
        if self.managed() {
            self.factory.load(app, "/v1/model-settings");
            if app.online
                && self.factory.request.is_none()
                && self.next_refresh.is_none_or(|at| at <= Instant::now())
            {
                self.factory.fetch(app, "/v1/model-settings");
                self.next_refresh = Some(Instant::now() + Duration::from_secs(15));
            }
            let mut pane = std::mem::take(&mut self.pane);
            pane.advance_claude_save(app);
            pane.settle_defaults(app, &mut self.factory, &mut self.next_refresh);
            if let Some((id, result)) = pane.remove_request.as_ref().and_then(|(id, request)| {
                app.responses.remove(request).map(|result| (id.clone(), result))
            }) {
                pane.remove_request = None;
                match result {
                    Ok(value) => match serde_json::from_value::<FactoryModelSettings>(value["settings"].clone()) {
                        Ok(saved) => {
                            if let Some(draft) = pane.draft.as_mut() {
                                draft.revision = saved.revision;
                                draft.accesses.clone_from(&saved.accesses);
                                for model in [&mut draft.default_model, &mut draft.roles.orchestrator,
                                    &mut draft.roles.implementer, &mut draft.roles.supervisor,
                                     &mut draft.roles.memorizer, &mut draft.roles.merger, &mut draft.roles.reviewer] {
                                    if model.as_ref().is_some_and(|model| model.access_id == id) {
                                        *model = None;
                                    }
                                }
                            }
                            pane.status.remove(&id);
                            self.factory.value = Some(saved);
                            self.factory.request = None;
                            self.projects.clear();
                            app.notice_success(if value["credential_removed"] == true {
                                crate::tr!("Modellzugang gelöscht.")
                            } else {
                                crate::tr!("Modellzugang entfernt. Die Factory wiederholt die Bereinigung der Zugangsdaten.")
                            });
                        }
                        Err(_) => app.notice_error(crate::tr!("Das Löschen wurde nicht bestätigt.")),
                    },
                    Err(error) => app.notice_error(error.message),
                }
            }
            if let Some(settings) = &self.factory.value {
                let checking=pane.status.values().any(|status|
                    status.value.as_ref().is_some_and(|status|status.state=="checking"));
                if checking {
                    let soon=Instant::now()+Duration::from_secs(1);
                    self.next_status=Some(self.next_status.map_or(soon,|at|at.min(soon)));
                }
                let refresh = app.online && self.next_status.is_none_or(|at| at <= Instant::now());
                if refresh {
                    self.next_status = Some(Instant::now() + Duration::from_secs(if checking {1} else {30}));
                }
                for access in &settings.accesses {
                    let status = pane.status.entry(access.id.clone()).or_default();
                    let path = format!("/v1/model-settings/accesses/{}/status", access.id);
                    status.load(app, &path);
                    if refresh && status.request.is_none() {
                        status.fetch(app, &path);
                    }
                }
                pane.status
                    .retain(|id, _| settings.accesses.iter().any(|a| &a.id == id));
            }
            self.pane = pane;
        }
        if self.setup_wizard && self.setup_access_connected && !self.needs_setup()
            && self.factory.value.as_ref().is_some_and(|settings| settings.default_model.is_some()) {
            self.setup_wizard = false;
            self.setup_access_connected = false;
            if matches!(app.dialog, Some(crate::dialogs::Dialog::ModelSetupRequired)) {
                app.dialog = None;
                if app.available_projects().is_empty() { app.project_editor(None); }
            }
        }
        if app.online && !self.prompted && self.needs_setup() && app.dialog.is_none() {
            self.prompted = true;
            self.setup_wizard = true;
            app.dialog = Some(crate::dialogs::Dialog::ModelSetupRequired);
        }
    }

    pub fn ready_catalog(&self) -> Vec<ModelAccess> {
        self.factory
            .value
            .iter()
            .flat_map(|s| &s.accesses)
            .filter(|access| {
                self.pane
                    .status
                    .get(&access.id)
                    .and_then(|s| s.value.as_ref())
                    .is_some_and(|status| matches!(status.state.as_str(), "ready" | "local_only" | "checking"))
            })
            .cloned()
            .collect()
    }

    pub(crate) fn access_state(&self, id: &str) -> Option<&str> {
        self.pane.status.get(id).and_then(|status|status.value.as_ref())
            .map(|status|status.state.as_str())
    }
}

pub fn tick(app: &mut App) {
    let mut state = std::mem::take(&mut app.models);
    state.tick(app);
    app.models = state;
}

#[cfg(test)]
pub(crate) fn seed(app: &mut App, default: bool) {
    use factory_core::Revision;
    let access = ModelAccess {
        id: "factory-test".into(),
        name: crate::tr!("OpenAI Arbeit").into(),
        models: vec!["demo".into()],
        transports: Default::default(),
    };
    app.models.setup.value = Some(Setup { managed: true });
    app.models.factory.value = Some(FactoryModelSettings {
        revision: Revision(1),
        accesses: vec![access.clone()],
        roles: RoleModels::default(),
        default_model: default.then(|| ModelSelection {
            access_id: access.id.clone(),
            model_id: "demo".into(),
        }),
    });
    app.models.pane.status.entry(access.id).or_default().value = Some(Status {
        state: "ready".into(),
    });
}

pub fn open_setup(app: &mut App) {
    app.models.prompted = true;
    app.models.setup_wizard = true;
    app.dialog = Some(crate::dialogs::Dialog::ModelSetupRequired);
}

pub(crate) fn cancel_setup(app: &mut App) {
    app.models.setup_wizard = false;
    app.models.setup_access_connected = false;
}

fn setup_access_connected(app: &mut App, model: Option<ModelSelection>) -> bool {
    if !app.models.setup_wizard { return false; }
    app.models.setup_access_connected = true;
    if let Some(model) = model {
        if let Some(settings) = &mut app.models.factory.value { settings.default_model = Some(model); }
        app.models.setup_wizard = false;
        app.models.setup_access_connected = false;
        app.dialog = None;
        if app.available_projects().is_empty() { app.project_editor(None); }
        else { app.notice_success(crate::tr!("Modellprovider eingerichtet.")); }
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
    let admin = app.access.as_ref().is_some_and(|access| access.role == DeviceRole::Admin);
    let busy = pane.naming || pane.login.is_some() || pane.key_request.is_some()
        || pane.save.is_some() || pane.defaults_reload.is_some();
    let blocked = design::offline(app.online).or(design::pending(busy))
        .or(app.models.configuration_pending().then_some(crate::tr!("Modell-Anbieter werden geladen …")))
        .or(app.access.is_none().then_some(crate::tr!("Factory-Zugang wird geprüft …")))
        .or((!admin).then_some(crate::tr!("Ein Admin-Zugang ist erforderlich.")));
    let mut chosen = app.models.factory.value.as_ref().and_then(|settings| settings.default_model.clone());
    if let Some(draft) = &pane.draft { chosen = draft.default_model.clone(); }
    if access_connected && admin && ready.iter().any(|access| access.id == CLAUDE_AGENT_ACCESS) {
        pane.refresh_claude_runners(app);
        if pane.claude_options.error.is_some() {
            // A retry must obtain fresh consent, not re-enable a stale cached grant.
            pane.claude_options.value = None;
        }
    }
    // factoryd rejects Claude Agent as default model until it runs with the Factory consent.
    let claude_unavailable = pane.claude_options.value.as_ref().is_some_and(|options| !options.factory_granted)
        && ready.iter().any(|access| access.id == CLAUDE_AGENT_ACCESS);
    let ready: Vec<_> = ready.into_iter().filter(|access| !(claude_unavailable && access.id == CLAUDE_AGENT_ACCESS)).collect();
    if claude_unavailable && chosen.as_ref().is_some_and(|model| model.access_id == CLAUDE_AGENT_ACCESS) { chosen = None; }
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
                    choice(ui, "setup-default-model", &ready, &mut chosen, crate::tr!("Modell auswählen"), blocked);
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
        let claude_blocked = chosen.as_ref().is_some_and(|model| model.access_id == CLAUDE_AGENT_ACCESS)
            && (pane.claude_options.value.is_none() || pane.claude_options.error.is_some());
        let next = design::accent_button(ui, egui::Button::new(if access_connected {
            crate::tr!("Weiter")
        } else { crate::tr!("Weiter zur Anmeldung") }), blocked
            .or((access_connected && chosen.is_none()).then_some(crate::tr!("Wähle zuerst ein Modell.")))
            .or((access_connected && claude_blocked).then(|| pane.claude_options.error.as_deref()
                .unwrap_or_else(|| crate::tr!("Claude-Freigabe der Factory wird geprüft …")))),
            crate::app::BLUE.gamma_multiply(0.7));
        #[cfg(test)]
        ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-model-setup-next"), (next.rect, next.enabled())));
        if next.clicked() {
            if access_connected {
                if let Some(mut settings) = app.models.factory.value.clone() {
                    pane.defaults_base = Some(settings.clone());
                    settings.default_model = chosen.clone();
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
        if access_connected && ui.button(crate::tr!("Anderen Provider verbinden")).clicked() {
            app.models.setup_access_connected = false;
        }
    });
    if access_connected {
        if let Some(mut settings) = app.models.factory.value.clone() {
            settings.default_model = chosen;
            pane.draft = Some(settings);
        }
    }
    app.models.pane = pane;
}

pub fn open_defaults(app: &mut App) {
    open_model_section(app, ProjectSection::DefaultModels);
}

fn open_model_section(app: &mut App, section: ProjectSection) {
    app.set_page(Page::Settings);
    app.factory_settings
        .get_or_insert_with(ProjectSettings::factory)
        .selected = section;
}

pub fn ephemeral(app: &mut App, method: &str, path: String, body: Value) -> u64 {
    let id = app.next_request;
    app.next_request += 1;
    app.in_flight.insert(id);
    // OAuth attempt responses and codes must never enter the durable outbox.
    app.backend.request(id, method.into(), path, body);
    id
}

pub fn submitted(
    path: &str,
    value: &Value,
) -> Option<(factory_protocol::SubmitTask, Option<ModelSelection>, Option<Vec<String>>)> {
    match path {
        "/v1/tasks/submit" => serde_json::from_value(value.clone())
            .ok()
            .map(|task| (task, None, None)),
        p if p == "/v1/tasks/submit-with-model" || p.starts_with("/v1/directs/") && p.contains("/finish/intent/") => {
            serde_json::from_value::<SubmitTaskWithModel>(value.clone())
                .ok()
            .map(|body| (body.submission, body.implementer, body.local_mcps))
        }
        _ => None,
    }
}

pub fn pending_task<'a>(path: &str, value: &'a Value) -> Option<&'a Value> {
    match path {
        "/v1/tasks/submit" => value.get("task"),
        p if p == "/v1/tasks/submit-with-model" || p.starts_with("/v1/directs/") && p.contains("/finish/intent/") => value.get("submission")?.get("task"),
        _ => None,
    }
}

pub fn effective_implementer(app: &App, project: ProjectId) -> Option<&ModelSelection> {
    let models = app.models.factory.value.as_ref()?;
    let project = app.models.projects.get(&project)?.value.as_ref()?;
    project
        .roles
        .implementer
        .as_ref()
        .or(models.roles.implementer.as_ref())
        .or(models.default_model.as_ref())
}

pub(crate) fn provider_name<'a>(catalog: &'a [ModelAccess], access_id: &str) -> Option<&'a str> {
    catalog
        .iter()
        .find(|a| a.id == access_id)
        .map(|a| a.name.as_str())
}

pub(crate) fn provider_label(access_id: &str, provider_id: &str) -> Option<&'static str> {
    Provider::of(access_id, provider_id).map(Provider::label)
}

pub fn label(catalog: &[ModelAccess], model: &ModelSelection) -> String {
    let name = provider_name(catalog, &model.access_id).unwrap_or(&model.access_id);
    format!("{} / {name}", model.model_id)
}

pub fn choice(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    catalog: &[ModelAccess],
    value: &mut Option<ModelSelection>,
    inherited: &str,
    blocked: Option<&str>,
) -> bool {
    let width = ui.available_width().clamp(132.0, 420.0);
    choice_with_width(ui, id, catalog, value, inherited, blocked, width)
}

pub(crate) fn choice_with_width(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    catalog: &[ModelAccess],
    value: &mut Option<ModelSelection>,
    inherited: &str,
    blocked: Option<&str>,
    width: f32,
) -> bool {
    let mut changed = false;
    let selected = value
        .as_ref()
        .map_or_else(|| inherited.into(), |model| label(catalog, model));
    let rows = 1 + catalog.iter().map(|access| access.models.len()).sum::<usize>();
    let response = ui.add_enabled_ui(blocked.is_none(), |ui|
        design::row_dropdown(ui, id, &selected, width, rows, |ui| {
            if design::navigation_row(ui, inherited, value.is_none(), None).clicked() {
                changed |= value.take().is_some();
                ui.close();
            }
            for access in catalog {
                for model in &access.models {
                    let next = ModelSelection {
                        access_id: access.id.clone(),
                        model_id: model.clone(),
                    };
                    let title = label(catalog, &next);
                    if design::navigation_row(ui, &title, value.as_ref() == Some(&next), None)
                        .on_hover_text(title)
                        .clicked()
                    {
                        changed |= value.as_ref() != Some(&next);
                        *value = Some(next);
                        ui.close();
                    }
                }
            }
        })).inner;
    design::action_tooltip(ui, response, blocked);
    changed
}

fn name_blocked(name: &str, duplicate: bool) -> Option<&'static str> {
    name.is_empty().then_some(crate::tr!("Gib einen Namen ein."))
        .or((name.len() > 120 || name.chars().any(char::is_control)).then_some(crate::tr!("Der Name darf höchstens 120 Bytes und keine Steuerzeichen enthalten.")))
        .or(duplicate.then_some(crate::tr!("Dieser Name ist bereits vergeben.")))
}

fn roles(ui: &mut egui::Ui, scope: &str, catalog: &[ModelAccess], models: &mut RoleModels, blocked: Option<&str>) {
    for (name, selection) in [
        ("Orchestrator", &mut models.orchestrator),
        ("Implementer", &mut models.implementer),
        ("Reviewer", &mut models.reviewer),
        ("Supervisor", &mut models.supervisor),
        ("Memorizer", &mut models.memorizer),
        ("Integrator", &mut models.merger),
    ] {
        design::settings_field(ui, name, |ui| {
            choice(ui, (scope, name), catalog, selection, "Default", blocked);
        });
    }
}

#[derive(serde::Deserialize)]
struct Status {
    state: String,
}

#[derive(serde::Deserialize)]
struct Prompt {
    #[serde(rename = "attemptID")]
    id: String,
    url: String,
    instructions: String,
    mode: String,
}

struct Login {
    access: String,
    begin: u64,
    prompt: Option<Prompt>,
    code: String,
    finish: Option<u64>,
    cancelling: bool,
    checking: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Provider {
    #[default]
    ChatGpt,
    Copilot,
    OpenCodeFree,
    ClaudeAgent,
    Key(KeyModelProvider),
}

impl Provider {
    fn available() -> impl Iterator<Item = Self> {
        [Self::ChatGpt, Self::Copilot, Self::OpenCodeFree, Self::ClaudeAgent].into_iter().chain(KeyModelProvider::ALL.into_iter().map(Self::Key))
    }

    fn label(self) -> &'static str {
        match self {
            Self::ChatGpt => "OpenAI (ChatGPT)",
            Self::Copilot => "GitHub Copilot",
            Self::OpenCodeFree => crate::tr!("OpenCode (kostenlos)"),
            Self::ClaudeAgent => "Claude Agent (OpenCode)",
            Self::Key(provider) => provider.label(),
        }
    }

    fn of(access_id: &str, provider_id: &str) -> Option<Self> {
        Some(match access_id {
            CLAUDE_AGENT_ACCESS => Self::ClaudeAgent,
            OPENCODE_FREE_ACCESS => Self::OpenCodeFree,
            id if is_copilot_access(id) => Self::Copilot,
            id => match KeyModelProvider::from_access_id(id) {
                Some(provider) => Self::Key(provider),
                None if provider_id == "openai" || id.starts_with("factory-openai-") => Self::ChatGpt,
                None => return None,
            },
        })
    }

    fn new_access(self) -> (String, String) {
        match self {
            Self::ChatGpt | Self::Copilot => {
                let prefix = if self == Self::Copilot { COPILOT_ACCESS_PREFIX } else { "factory-openai-" };
                let id = format!("{prefix}{}", RequestId::new());
                let path = format!("{}/start", oauth_path(&id));
                (id, path)
            }
            Self::Key(provider) => {
                let id = provider.new_access_id();
                let path = format!("/v1/model-settings/accesses/{id}/key");
                (id, path)
            }
            Self::OpenCodeFree => (OPENCODE_FREE_ACCESS.into(), "/v1/model-settings/opencode-free".into()),
            Self::ClaudeAgent => (CLAUDE_AGENT_ACCESS.into(), "/v1/model-settings/claude-agent".into()),
        }
    }
}

#[derive(Default)]
struct FactoryPane {
    cloud_usage: Option<cloud_usage::Dialog>,
    draft: Option<FactoryModelSettings>,
    defaults_base: Option<FactoryModelSettings>,
    defaults_reload: Option<(u64, FactoryModelSettings, FactoryModelSettings)>,
    save: Option<u64>,
    name: String,
    api_key: String,
    endpoint: String,
    claude_options: Load<ClaudeRunnerOptions>,
    claude_refresh: Option<Instant>,
    claude_runner: Option<RunnerId>,
    claude_consent: crate::claude_consent::Selection,
    claude_save: Option<ClaudeSave>,
    editing_claude: bool,
    editing_access: Option<String>,
    key_request: Option<u64>,
    remove_access: Option<(String, String)>,
    remove_request: Option<(String, u64)>,
    naming: bool,
    focus_name: bool,
    provider: Provider,
    status: BTreeMap<String, Load<Status>>,
    login: Option<Login>,
}

struct ClaudeSave {
    server: String,
    name: String,
    login: Option<std::path::PathBuf>,
    runners: std::collections::VecDeque<RunnerId>,
    awaiting_runner: bool,
}

pub(crate) fn claude_runner_result(app: &mut App, outcome: &crate::local_runners::Outcome) {
    let pane = &mut app.models.pane;
    let Some(saving) = pane.claude_save.as_mut().filter(|saving| saving.awaiting_runner) else { return };
    match outcome {
        crate::local_runners::Outcome::Finished(_) | crate::local_runners::Outcome::ClaudeConsentSaved(_) => {
            saving.runners.pop_front();
            saving.awaiting_runner = false;
            pane.claude_refresh = None;
        }
        // The normal report handler displays the precise process/server error.
        // Keep already applied permissions; another Save retries only missing ones.
        _ => { pane.claude_save = None; }
    }
}

fn claude_runner_state(runner: &ClaudeRunner) -> &'static str {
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

const CLAUDE_AGENT_GUIDE: &str = "https://github.com/farion/yoloforge/blob/main/docs/managed-opencode.md#claude-agent-einrichten";

#[test]
fn claude_offline_runner_keeps_its_catalog_visible() {
    let runner = ClaudeRunner {
        id: RunnerId::new(), name: "Arbeit".into(), online: false,
        catalog_ready: false, models: vec!["opus".into()],
    };
    assert_eq!(claude_runner_state(&runner), crate::tr!("Runner offline"));
    assert_eq!(runner.models.join(", "), "opus");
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
    app.online && app.access.as_ref().is_some_and(|a| a.role == DeviceRole::Admin)
        && app.models.pane.defaults_reload.is_none()
        && match app.models.pane.save {
            None => app.models.pane.draft.is_some(),
            Some(id) => !app.in_flight.contains(&id) && app.settings.pending.iter()
                .any(|request| request.server == app.server && request.id == id),
        }
}

pub(crate) fn factory_defaults_saving(app: &App) -> bool {
    app.models.pane.defaults_reload.is_some() || app.models.pane.save.is_some_and(|id| app.in_flight.contains(&id))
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
    if let Some(dialog)=&mut pane.cloud_usage {dialog.show(ctx,app);}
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
                let automatic = serde_json::from_value::<ModelSelection>(value["automatic_default"].clone()).ok();
                if setup_access_connected(app, automatic.clone()) {
                    // The onboarding continues directly to project creation.
                } else if let Some(model) = automatic {
                    app.dialog = Some(crate::dialogs::Dialog::ModelDefaultsConfigured {
                        model: format!("{} · {}", name.trim(), model.model_id),
                    });
                } else {
                    app.notice_success(if pane.provider == Provider::ClaudeAgent {
                        crate::tr!("Claude-Agent-Zugang gespeichert.")
                    } else if edited { crate::tr!("Modellzugang gespeichert.") }
                    else { crate::tr!("Modellzugang verbunden.") });
                }
            }
            Ok(_) => app.notice_error(crate::tr!("Der Modellzugang wurde nicht bestätigt.")),
            Err(error) => app.notice_error(error.message),
        }
    }
    if pane.remove_access.is_some() {
        pane.show_remove_dialog(ctx, app);
    } else if pane.naming && (pane.editing_access.is_some() || matches!(pane.provider, Provider::Key(_) | Provider::OpenCodeFree | Provider::ClaudeAgent)) {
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
                let title = if pane.provider == Provider::Copilot { crate::tr!("GitHub-Copilot-Zugang benennen") }
                    else { crate::tr!("OpenAI-Zugang benennen") };
                close = design::dialog_header(ui, title).clicked();
                ui.separator();
                ui.label("Name");
                let input = ui.add(
                    design::singleline(&mut pane.name)
                        .hint_text(design::input_hint(if pane.provider == Provider::Copilot {
                            crate::tr!("z. B. Arbeit")
                        } else { crate::tr!("z. B. OpenAI Arbeit") }))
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
                let blocked = design::offline(app.online).or(oauth_pending(app, None)).or(name_blocked(name, duplicate));
                ui.separator();
                let bottom = ui.cursor().top();
                let (submit, cancel) = design::settings_footer(ui, bottom, |ui| {
                    let submit = design::accent_button(
                        ui, egui::Button::new(crate::tr!("Weiter zur Anmeldung")), blocked,
                        crate::app::BLUE.gamma_multiply(0.7),
                    ).clicked();
                    let cancel = ui.button(crate::tr!("Abbrechen")).clicked();
                    (submit, cancel)
                });
                close |= cancel;
                if !close && blocked.is_none()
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

impl FactoryPane {
    fn claude_source(&self) -> Option<RunnerId> {
        let options = self.claude_options.value.as_ref()?;
        // Keep the existing catalogue source stable; consent is independent of it.
        options.selected.or_else(|| options.runners.iter()
            .find(|runner| runner.online && runner.catalog_ready && !runner.models.is_empty())
            .map(|runner| runner.id))
    }

    fn begin_claude_save(&mut self, app: &mut App) -> anyhow::Result<()> {
        let login = crate::claude_consent::login_dir();
        let rows = crate::claude_consent::rows(app, self.claude_options.value.as_ref(), login.as_deref());
        let selected = self.claude_consent.selected(&rows);
        let factory_changed = selected.contains(&crate::claude_consent::Target::Factory);
        if factory_changed {
            let mut settings = app.settings.clone();
            settings.local_factory_claude_login = login.clone();
            // Persist before announcing success.
            crate::persistence::save_settings(&settings)?;
            app.settings.local_factory_claude_login = login.clone();
            app.notice(crate::tr!("Factory-Freigabe gespeichert. Sie wirkt nach einem Neustart von YoloForge; laufende Aufträge werden nicht unterbrochen."));
        }
        let runners: std::collections::VecDeque<_> = selected.into_iter().filter_map(|target| match target {
            crate::claude_consent::Target::Runner(id) => Some(id),
            crate::claude_consent::Target::Factory => None,
        }).collect();
        self.claude_save = Some(ClaudeSave { server: app.server.clone(), name: self.name.trim().into(),
            login, runners, awaiting_runner: false });
        self.advance_claude_save(app);
        Ok(())
    }

    fn advance_claude_save(&mut self, app: &mut App) {
        let Some(mut saving) = self.claude_save.take() else { return };
        if saving.server != app.server {
            app.notice_error(crate::tr!("Claude-Freigabe gestoppt: Die verbundene Factory wurde gewechselt."));
            return;
        }
        if saving.awaiting_runner {
            self.claude_save = Some(saving);
            return;
        }
        if !app.online || app.local_runners_busy || !app.backend.is_connected() {
            self.claude_save = Some(saving);
            return;
        }
        if let Some(id) = saving.runners.front().copied() {
            let Some(login) = saving.login.clone() else {
                app.notice_error(crate::tr!("Zuerst lokal claude auth login ausführen"));
                return;
            };
            app.manage_local_runners(crate::local_runners::Action::GrantClaude { id, login });
            saving.awaiting_runner = true;
            self.claude_save = Some(saving);
            return;
        }
        self.refresh_claude_runners(app);
        if let Some(runner) = self.claude_source() {
            self.claude_runner = Some(runner);
            self.key_request = Some(ephemeral(app, "POST", "/v1/model-settings/claude-agent".into(),
                json!({"name":saving.name,"runner_id":runner})));
        } else {
            // Persist the provider independently of its first real catalogue.
            self.key_request = Some(ephemeral(app, "POST", "/v1/model-settings/claude-agent".into(),
                json!({"name":saving.name,"runner_id":null})));
        }
    }

    fn refresh_claude_runners(&mut self, app: &mut App) {
        self.claude_options.settle(app);
        let now = Instant::now();
        if app.online && self.claude_options.request.is_none()
            && self.claude_refresh.is_none_or(|next| now >= next) {
            self.claude_options.fetch(app, "/v1/model-settings/claude-agent");
            self.claude_refresh = Some(now + Duration::from_secs(5));
        }
    }

    fn show_remove_dialog(&mut self, ctx: &egui::Context, app: &mut App) {
        let Some((id, name)) = self.remove_access.as_ref() else { return };
        let response = egui::Modal::new(egui::Id::new("remove-model-access"))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
            .show(ctx, |ui| {
                ui.set_width(design::dialog_content_size(ctx.content_rect().size()).x.min(440.0));
                let close = design::dialog_header(ui, crate::tr!("Modellzugang löschen")).clicked();
                ui.separator();
                ui.label(crate::tr!("„{}“ und seine Zugangsdaten aus der Factory löschen?", name));
                ui.separator();
                let bottom = ui.cursor().top();
                design::settings_footer(ui, bottom, |ui| {
                    let remove = design::accent_button(ui, egui::Button::new(crate::tr!("Löschen")),
                        design::offline(app.online).or(design::pending(self.remove_request.is_some())), RED.gamma_multiply(0.7));
                    #[cfg(test)]
                    ctx.data_mut(|data| data.insert_temp(egui::Id::new("test-model-remove-confirm"), remove.rect));
                    (remove.clicked(), close || ui.button(crate::tr!("Abbrechen")).clicked())
                })
            });
        let (confirm, cancel) = response.inner;
        if confirm {
            let request = ephemeral(app, "DELETE", format!("/v1/model-settings/accesses/{id}"), Value::Null);
            self.remove_request = Some((id.clone(), request));
        }
        if confirm || cancel || response.should_close() {
            self.remove_access = None;
        }
    }

    fn provider_picker(&mut self, ui: &mut egui::Ui) -> egui::Response {
        let count = Provider::available().count() as f32;
        let row_spacing = 2.0;
        let rows_height = count * (design::PICKER_ROW_HEIGHT + row_spacing);
        let viewport = ui.ctx().content_rect();
        let anchor = ui.cursor().top();
        let room = (anchor - viewport.top())
            .max(viewport.bottom() - anchor - ui.spacing().interact_size.y);
        egui::ComboBox::from_id_salt("add-model-provider")
            .selected_text(self.provider.label())
            .width(ui.available_width().min(260.0))
            .height(rows_height.min((room - 24.0).max(design::PICKER_ROW_HEIGHT)))
            .show_ui(ui, |ui| {
                ui.spacing_mut().item_spacing.y = row_spacing;
                for provider in Provider::available() {
                    if design::picker_row(ui, provider.label(), provider == self.provider)
                        .clicked()
                    {
                        if provider != self.provider {
                            self.api_key.clear();
                            self.endpoint.clear();
                        }
                        self.provider = provider;
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    fn show_key_dialog(&mut self, ctx: &egui::Context, app: &mut App) {
        let claude = self.provider == Provider::ClaudeAgent;
        if claude { self.refresh_claude_runners(app); }
        let provider = match self.provider {
            Provider::Key(provider) => Some(provider),
            Provider::OpenCodeFree | Provider::ClaudeAgent => None,
            _ if self.editing_access.is_some() => None,
            _ => return,
        };
        let mut close = false;
        let response = egui::Modal::new(egui::Id::new("key-model-access"))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
            .show(ctx, |ui| {
                let size = design::dialog_content_size(ctx.content_rect().size());
                ui.set_width(size.x.min(440.0));
                let max_bottom = ui.cursor().top() + size.y;
                let title = if self.editing_claude { crate::tr!("Claude-Agent-Zugang bearbeiten").to_owned() }
                    else if self.editing_access.is_some() { crate::tr!("{} bearbeiten", self.provider.label()) }
                    else { crate::tr!("{} hinzufügen", self.provider.label()) };
                close = design::dialog_header(ui, &title).clicked();
                ui.separator();
                let pending = self.key_request.is_some() || self.claude_save.is_some();
                let max_height = design::settings_body_height(ui, max_bottom).max(24.0);
                let body = egui::ScrollArea::vertical().id_salt("provider-fields")
                    .max_height(max_height).auto_shrink([false, true]).show(ui, |ui| {
                    design::action_scope(ui, design::saving(pending), |ui| {
                    design::settings_field(ui, "Name", |ui| {
                        let input = ui.add(design::singleline(&mut self.name)
                            .hint_text(design::input_hint(crate::tr!("z. B. Arbeit")))
                            .desired_width(f32::INFINITY));
                         if std::mem::take(&mut self.focus_name) {
                             input.request_focus();
                         }
                         #[cfg(test)]
                         ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-provider-form-name"), input.rect));
                    });
                     if provider.and_then(KeyModelProvider::endpoint_env).is_some() {
                         let example = if provider == Some(KeyModelProvider::Ollama) {
                            "http://localhost:11434"
                        } else {
                            "http://litellm:4000"
                        };
                        design::settings_field(ui, crate::tr!("Server-URL"), |ui| {
                            ui.add(design::singleline(&mut self.endpoint)
                                .hint_text(design::input_hint(if self.editing_access.is_some() {
                                    crate::tr!("Leer lassen, um die gespeicherte Server-URL zu behalten")
                                } else { example }))
                                .desired_width(f32::INFINITY));
                            ui.label(egui::RichText::new(crate::tr!("Die URL muss vom Factory-Server erreichbar sein.")).color(MUTED));
                        });
                    }
                     if let Some(provider) = provider {
                         let key_label = if provider.key_optional() {
                             crate::tr!("API-Schlüssel (optional)")
                         } else {
                             crate::tr!("API-Schlüssel")
                         };
                         design::settings_field(ui, key_label, |ui| {
                             ui.add(design::singleline(&mut self.api_key)
                                 .password(true)
                                  .hint_text(design::input_hint(if self.editing_access.is_some() {
                                      crate::tr!("Leer lassen, um den gespeicherten Schlüssel zu behalten")
                                  } else { crate::tr!("API-Schlüssel einfügen") }))
                                 .desired_width(f32::INFINITY));
                             if provider == KeyModelProvider::Gemini {
                                 let link = ui.hyperlink_to(crate::tr!("Schlüssel in Google AI Studio erstellen"), "https://aistudio.google.com/apikey");
                                 design::action_tooltip(ui, link, None);
                             } else if provider == KeyModelProvider::OpenCodeConsole {
                                 let link = ui.hyperlink_to(crate::tr!("API-Schlüssel in der OpenCode Console erstellen"), "https://opencode.ai/console");
                                 design::action_tooltip(ui, link, None);
                                 ui.colored_label(MUTED, crate::tr!("Die Nutzung wird über das Guthaben in der OpenCode Console abgerechnet."));
                             }
                         });
                      } else if claude {
                          let explanation = ui.add(egui::Label::new(crate::tr!("Claude braucht Zugriff auf deine bestehende Claude-Code-Anmeldung. Wähle aus, wer sie verwenden darf. Alle ausgewählten Dienste nutzen dein Claude-Abo.")).wrap());
                          #[cfg(not(test))]
                          let _ = explanation;
                          #[cfg(test)]
                          ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-claude-explanation"), explanation.rect));
                          ui.add_space(8.0);
                          let login = crate::claude_consent::login_dir();
                          let rows = crate::claude_consent::rows(app, self.claude_options.value.as_ref(), login.as_deref());
                          self.claude_consent.show(ui, &rows);
                          if let Some(saving) = &self.claude_save {
                              ui.add(egui::Label::new(if !app.online {
                                  crate::tr!("Wartet auf Verbindung zu dieser Factory.")
                              } else if !saving.runners.is_empty() {
                                  crate::tr!("Claude-Freigaben werden gespeichert …")
                              } else {
                                  crate::tr!("Modelle werden geladen …")
                              }).wrap());
                          }
                          if let Some(error) = &self.claude_options.error {
                              ui.colored_label(RED, error);
                          } else if self.claude_options.value.is_none() {
                              ui.colored_label(MUTED, crate::tr!("Factory und Runner werden geladen …"));
                          }
                          let link = ui.hyperlink_to(crate::tr!("Anleitung: Claude Agent einrichten"), CLAUDE_AGENT_GUIDE);
                          design::action_tooltip(ui, link, None);
                      } else if self.editing_access.is_none() {
                          ui.colored_label(MUTED, crate::tr!("Keine Anmeldung und kein API-Schlüssel nötig. Manche Modelle speichern Eingaben zur Modellverbesserung."));
                     }
                    });
                    let name = self.name.trim();
                    let duplicate = app.models.factory.value.as_ref().is_some_and(|settings| {
                        settings.accesses.iter().any(|a| self.editing_access.as_deref() != Some(a.id.as_str())
                            && !(claude && a.id == CLAUDE_AGENT_ACCESS)
                            && a.name.trim().to_lowercase() == name.to_lowercase())
                    });
                    if duplicate {
                        ui.colored_label(RED, crate::tr!("Dieser Name ist bereits vergeben."));
                    }
                    duplicate
                });
                #[cfg(test)]
                ctx.data_mut(|d| {
                    let mut visible = body.inner_rect;
                    visible.set_height(visible.height().min(body.content_size.y));
                    d.insert_temp(egui::Id::new("test-provider-form-body"), visible);
                });
                let name = self.name.trim();
                let key = self.api_key.trim();
                let endpoint = self.endpoint.trim();
                let login = crate::claude_consent::login_dir();
                let rows = crate::claude_consent::rows(app, self.claude_options.value.as_ref(), login.as_deref());
                let claude_can_save = self.claude_source().is_some() || rows.iter().any(|row| row.granted)
                    || !self.claude_consent.selected(&rows).is_empty();
                let blocked = design::offline(app.online).or(design::saving(pending)).or(name_blocked(name, body.inner))
                    .or((!app.access.as_ref().is_some_and(|access| access.role == DeviceRole::Admin))
                        .then_some(crate::tr!("Ein Admin-Zugang ist erforderlich.")))
                    .or((claude && app.local_runners_busy).then_some(crate::tr!("Lokale Runner werden bereits verwaltet.")))
                    .or((claude && !claude_can_save).then_some(crate::tr!("Wähle eine mögliche lokale Freigabe oder richte Claude auf einem Runner ein.")))
                    .or((self.editing_access.is_none() && provider.is_some_and(|p| !p.key_optional()) && key.is_empty()).then_some(crate::tr!("Gib den API-Schlüssel ein.")))
                    .or((!endpoint.is_empty() && !endpoint.starts_with("https://") && !endpoint.starts_with("http://"))
                        .then_some(crate::tr!("Der Endpunkt muss mit http:// oder https:// beginnen.")))
                    .or((key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic())).then_some(crate::tr!("Prüfe das Format des API-Schlüssels.")));
                ui.separator();
                let bottom = ui.cursor().top();
                let (save, cancel) = design::settings_footer(ui, bottom, |ui| {
                    let save = design::settings_save_button(ui, blocked);
                    #[cfg(test)]
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-provider-form-save"), (save.rect, save.enabled())));
                    let cancel = design::button(ui, egui::Button::new(crate::tr!("Abbrechen")), design::saving(pending));
                    #[cfg(test)]
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-provider-form-cancel"), cancel.rect));
                    if pending {
                        ui.spinner().on_hover_text(if self.claude_save.as_ref().is_some_and(|saving| !saving.runners.is_empty()) {
                            crate::tr!("Claude-Freigaben werden gespeichert …")
                        } else if provider.is_some() {
                            crate::tr!("API-Schlüssel wird geprüft …")
                        } else {
                            crate::tr!("Modelle werden geladen …")
                        });
                    }
                    (save.clicked(), cancel.clicked())
                });
                close |= cancel;
                if save && !close {
                    if claude {
                        if let Err(error) = self.begin_claude_save(app) {
                            app.notice_error(format!("{error:#}"));
                        }
                        return;
                    }
                    if let Some((path, payload)) = self.edit_request() {
                        self.key_request = Some(ephemeral(app, "PUT", path, payload));
                        return;
                    }
                    let (_, path) = self.provider.new_access();
                    let payload = if let Some(provider) = provider {
                        let url = (provider.endpoint_env().is_some() && !endpoint.is_empty()).then_some(endpoint);
                        json!({"name":name,"key":key,"url":url})
                    } else {
                        json!({"name":name})
                    };
                    self.key_request = Some(ephemeral(app, "POST", path, payload));
                }
            });
        // Closing the window never cancels a consent operation already being applied.
        if close || response.should_close() { self.naming = false; }
    }

    fn edit_request(&self) -> Option<(String, Value)> {
        let id = self.editing_access.as_ref()?;
        let mut payload = json!({"name":self.name.trim()});
        if !self.api_key.trim().is_empty() { payload["key"] = json!(self.api_key.trim()); }
        if !self.endpoint.trim().is_empty() { payload["url"] = json!(self.endpoint.trim()); }
        Some((format!("/v1/model-settings/accesses/{id}"), payload))
    }

    fn show(&mut self, ui: &mut egui::Ui, app: &mut App, defaults_bottom: Option<f32>) {
        if !app.models.managed() {
            if let Some(error) = &app.models.setup.error {
                ui.colored_label(RED, error);
            } else if app.models.setup.value.is_some() {
                ui.label(crate::tr!("Diese Factory wurde ohne zentralen Modell-Gateway gestartet."));
            } else {
                ui.label(crate::tr!("Verbindung und OpenCode-Einrichtung werden geprüft …"));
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
        let admin = app.access.as_ref().is_some_and(|a| a.role == DeviceRole::Admin);
        let blocked = design::offline(app.online).or((!admin).then_some(crate::tr!("Ein Admin-Zugang ist erforderlich.")))
            .or(design::saving(self.save.is_some() || self.defaults_reload.is_some()));
        if let Some(bottom) = defaults_bottom {
            self.show_defaults(ui, saved, blocked, bottom);
            return;
        }
        self.show_providers(ui, app, &saved, admin, blocked);
    }

    fn settle_defaults(&mut self, app: &mut App, factory: &mut Load<FactoryModelSettings>, next_refresh: &mut Option<Instant>) {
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
                        if self.draft.is_some() { self.send(app, merged); }
                    } else {
                        app.notice_error(crate::tr!("Die Default-Modelle konnten nicht gespeichert werden."));
                    }
                }
                Some(Err(_)) => app.notice_error(crate::tr!("Die Default-Modelle konnten nicht gespeichert werden.")),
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
                        *next_refresh = None;
                    }
                    Err(_) => app.project_notice(crate::app::ToastKind::Warning, None, crate::tr!("Speichern nicht eindeutig bestätigt.")),
                },
                Err(error) => {
                    if let (Some(base), Some(draft)) = (&self.defaults_base, &self.draft) {
                        if error.message.contains("Factory HTTP 409 Conflict") {
                            let id = ephemeral(app, "GET", "/v1/model-settings".into(), Value::Null);
                            self.defaults_reload = Some((id, base.clone(), draft.clone()));
                            return;
                        }
                    }
                    app.notice_error(crate::tr!("Die Default-Modelle konnten nicht gespeichert werden: {}", error.message));
                }
            }
        }
    }

    fn show_providers(&mut self, ui: &mut egui::Ui, app: &mut App, saved: &FactoryModelSettings, admin: bool, blocked: Option<&str>) {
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
            let blocked = blocked.or(design::pending(self.login.is_some() || self.key_request.is_some() || self.claude_save.is_some()));
            ui.add_enabled_ui(blocked.is_none(), |ui| {
                design::disabled_tooltip(self.provider_picker(ui), blocked);
                let already_added = saved.accesses.iter().any(|access|
                    (self.provider == Provider::OpenCodeFree && access.id == OPENCODE_FREE_ACCESS)
                    || (self.provider == Provider::ClaudeAgent && access.id == CLAUDE_AGENT_ACCESS));
                if design::button(ui, egui::Button::new(crate::tr!("Hinzufügen")), blocked
                    .or(already_added.then_some(crate::tr!("Dieser Anbieter ist bereits hinzugefügt.")))).clicked() {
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
                    egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let blocked = blocked.or(oauth_pending(app, Some(&access.id)))
                        .or(design::pending(self.login.is_some() || self.remove_request.is_some()
                            || self.key_request.is_some() || self.claude_save.is_some()));
                    let remove = design::icon_button(ui, egui_phosphor::regular::TRASH,
                        crate::tr!("Modellzugang löschen"), blocked.or(design::pending(self.key_request.is_some())));
                    if remove.clicked() {
                        self.remove_access = Some((access.id.clone(), access.name.clone()));
                    }
                    if access.id != CLAUDE_AGENT_ACCESS && admin {
                        let edit = design::icon_button(ui, egui_phosphor::regular::PENCIL_SIMPLE,
                            crate::tr!("Modellzugang bearbeiten"), blocked);
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-provider-edit", &access.id)), edit.rect));
                        if edit.clicked() {
                            self.provider = Provider::of(&access.id, "").unwrap_or(Provider::ChatGpt);
                            self.editing_access = Some(access.id.clone());
                            self.editing_claude = false;
                            self.name = access.name.clone();
                            self.endpoint.clear();
                            self.api_key.clear();
                            self.focus_name = true;
                            self.naming = true;
                        }
                    }
                    if KeyModelProvider::from_access_id(&access.id)==Some(KeyModelProvider::Gemini) && admin {
                        if design::icon_button(ui,egui_phosphor::regular::GAUGE,
                            crate::tr!("Gemini-Kontingentanzeige einrichten"),blocked).clicked() {
                            cloud_usage::Dialog::open(&mut self.cloud_usage,&access.id,&access.name,&app.server);
                        }
                    }
                    if access.id == CLAUDE_AGENT_ACCESS && admin {
                        if design::icon_button(ui, egui_phosphor::regular::PENCIL_SIMPLE,
                            crate::tr!("Claude-Agent-Zugang bearbeiten"), blocked).clicked() {
                            self.provider = Provider::ClaudeAgent;
                            self.name = access.name.clone();
                            self.endpoint.clear();
                            self.api_key.clear();
                            self.claude_runner = self.claude_options.value.as_ref().and_then(|o| o.selected);
                            self.claude_consent = Default::default();
                            self.claude_refresh = None;
                            self.editing_claude = true;
                            self.editing_access = None;
                            self.naming = true;
                        }
                        let label = match self.claude_options.value.as_ref() {
                            Some(o) => match o.runners.iter().find(|r| Some(r.id) == o.selected) {
                                Some(r) => format!("{} · {}", r.name, claude_runner_state(r)),
                                None => crate::tr!("Wartet auf Claude-Modelle eines Runners.").to_owned(),
                            },
                            None => self.claude_options.error.clone().unwrap_or_else(|| crate::tr!("Lokale Runner werden geladen …").to_owned()),
                        };
                        design::InfoTooltip::new(&access.name, &label)
                            .section(crate::tr!("Models"), access.models.join(", "))
                            .show(ui.add(egui::Label::new(egui::RichText::new(&label).color(MUTED)).truncate()));
                     } else { match status.value.as_ref().map(|status| status.state.as_str()) {
                         Some("checking") => {ui.colored_label(MUTED,crate::tr!("Wird geprüft …"));}
                        Some("local_only") => { ui.colored_label(MUTED, crate::tr!("Nur lokale Runner")); }
                        Some("ready") => {
                            ui.colored_label(crate::app::GREEN, crate::tr!("Verbunden"));
                        }
                        Some(_) if matches!(access.id.as_str(), OPENCODE_FREE_ACCESS | CLAUDE_AGENT_ACCESS) || KeyModelProvider::from_access_id(&access.id).is_some() => {
                            ui.colored_label(RED, crate::tr!("Zugang nicht verfügbar"));
                        }
                        Some(state) => {
                            let action = if state == "not_connected" && is_copilot_access(&access.id) {
                                crate::tr!("Mit GitHub verbinden")
                            } else if state == "not_connected" {
                                crate::tr!("Mit ChatGPT verbinden")
                            } else {
                                crate::tr!("Erneut anmelden")
                            };
                            if design::button(ui, egui::Button::new(action), blocked).clicked()
                            {
                                let begin = ephemeral(app, "POST", oauth_path(&access.id), Value::Null);
                                self.login = Some(Login {
                                    access: access.id.clone(), begin, prompt: None, code: String::new(),
                                    finish: None, cancelling: false, checking: false,
                                });
                            }
                            if state != "not_connected" {
                                ui.colored_label(RED, crate::tr!("Zugang nicht verfügbar"));
                            }
                        }
                        None => {
                            ui.colored_label(
                                MUTED,
                                status.error.as_deref().unwrap_or(crate::tr!("Wird geprüft …")),
                            );
                        }
                    } }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(&access.name).strong()).truncate())
                            .on_hover_text(&access.name);
                    });
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-provider-row", &access.id)), ui.min_rect()));
                });
            });
        }
    }

    fn show_defaults(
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
                design::section_heading(ui, crate::tr!("Standardmodell"));
                if saved
                    .accesses
                    .iter()
                    .all(|a| matches!(state(a), Some("not_connected" | "unavailable")))
                {
                    ui.label(egui::RichText::new(crate::tr!("Verbinde zuerst einen Anbieter.")).color(MUTED));
                    ui.add_space(6.0);
                }
                ui.add_enabled_ui(blocked.is_none(), |ui| {
                    choice(
                        ui,
                        "factory-default",
                        &ready,
                        &mut draft.default_model,
                        crate::tr!("Nicht eingerichtet"),
                        blocked,
                    );
                });
                ui.add_space(16.0);
                design::section_heading(ui, crate::tr!("Agenten Overrides"));
                ui.label(egui::RichText::new(crate::tr!("Überschreibe die Modelle pro Agent")).color(MUTED));
                ui.add_space(6.0);
                ui.add_enabled_ui(blocked.is_none(), |ui| {
                    roles(ui, "factory-models", &ready, &mut draft.roles, blocked);
                });
            });
        let base = self.defaults_base.get_or_insert(saved);
        self.draft = (draft != *base).then_some(draft);
        if self.draft.is_none() { self.defaults_base = None; }
    }

    fn send(&mut self, app: &mut App, settings: FactoryModelSettings) {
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

    fn show_login(&mut self, ctx: &egui::Context, app: &mut App) {
        let Some(mut login) = self.login.take() else {
            return;
        };
        let copilot = is_copilot_access(&login.access);
        if let Some(result) = app.responses.remove(&login.begin) {
            match result {
                Ok(value) => match serde_json::from_value(value) {
                    Ok(prompt) => {
                        let prompt: Prompt = prompt;
                        if !login.cancelling {
                            ctx.open_url(egui::OpenUrl::new_tab(&prompt.url));
                            if prompt.mode == "auto" {
                                login.finish = Some(submit_completion(
                                    app,
                                    &login.access, &prompt.id, Value::Null,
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
                },
                Err(error) => {
                    if !login.cancelling && !login.checking && (error.uncertain || error.message.contains("HTTP 409")) {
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
        if let Some(result) = login.finish.and_then(|id| app.responses.remove(&id))
            .filter(|r| login.cancelling || !r.as_ref().is_err_and(|error| error.uncertain)) {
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
                    self.name.clear();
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
                        app.notice_success(if copilot { crate::tr!("GitHub Copilot verbunden.") }
                            else { crate::tr!("ChatGPT-Zugang verbunden.") });
                    }
                }
                Ok(value) => app.notice_error(completion_next_step(&value)),
                Err(error) => {
                    self.status.remove(&login.access);
                    if login.cancelling { app.notice_error(error.message); }
                    else { app.notice_error(completion_next_step(&Value::Null)); }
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
                let heading = if copilot { crate::tr!("Mit GitHub verbinden") } else { crate::tr!("Mit ChatGPT verbinden") };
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
                                .hint_text(design::input_hint(
                                    crate::tr!("Bestätigungscode · mit Enter senden"),
                                )),
                        );
                        if app.online
                            && !login.code.trim().is_empty()
                            && input.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            let code = std::mem::take(&mut login.code);
                            login.finish = Some(submit_completion(
                                app,
                                &login.access, &prompt.id, json!(code),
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
                let cancel = ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        design::button(ui, egui::Button::new(crate::tr!("Abbrechen")),
                            login.cancelling.then_some(crate::tr!("Die Anmeldung wird bereits abgebrochen.")))
                            .clicked()
                    })
                })
                .inner
                .inner;
                (close, cancel)
            });
        if modal.inner.0 || modal.should_close() {
            if login.finish.is_some() && !login.cancelling { return; }
            if !login.cancelling { login.cancel(app); }
        } else if modal.inner.1 && !login.cancelling {
            login.cancel(app);
        }
        self.login = Some(login);
    }
}

fn submit_completion(app: &mut App, access: &str, attempt: &str, code: Value) -> u64 {
    app.write(crate::tr!("Anmeldung abschließen"), "POST", format!("{}/complete", oauth_path(access)),
        json!({"attempt_id":attempt,"code":code}))
}

fn oauth_pending(app: &App, access: Option<&str>) -> Option<&'static str> {
    let path = access.map(|id| format!("{}/complete", oauth_path(id)));
    app.settings.pending.iter().any(|r| r.server == app.server
        && crate::backend::oauth_completion_path(&r.method, &r.path)
        && path.as_ref().is_none_or(|path| r.path == *path))
        .then_some(crate::tr!("Die App gleicht die Zustellung automatisch ab."))
}

fn completion_next_step(value: &Value) -> &'static str {
    match value["state"].as_str() {
        Some("wrong_account") => crate::tr!("Starte die Anmeldung mit dem bisher für diesen Modellzugang verwendeten Konto."),
        Some("not_imported") => crate::tr!("Der Anbieter hat die Anmeldung abgeschlossen. Prüfe den Zugang und den Modellkatalog in der Factory, bevor du neu anmeldest."),
        Some("expired") => crate::tr!("Die Factory hat keinen Abschluss für diesen Versuch gespeichert. Prüfe den Modellzugang, bevor du die Anmeldung neu startest."),
        Some("status_unsupported") => crate::tr!("Diese Factory kann den OAuth-Abschluss nicht abfragen. Aktualisiere die Factory und prüfe den Modellzugang, bevor du neu anmeldest."),
        _ => crate::tr!("Prüfe zuerst den Modellzugang beim Anbieter und in der Factory. Starte die Anmeldung nur neu, wenn der Zugang nicht verbunden ist."),
    }
}

pub(crate) fn observe_completion(app: &mut App, id: u64, result: &Result<Value, crate::backend::Failure>) {
    let owned = app.models.pane.login.as_ref().is_some_and(|l| l.finish == Some(id));
    match result {
        Err(error) => {
            app.action_errors.push((crate::overview::now_ms(), error.message.clone()));
            if app.action_errors.len() > 50 { app.action_errors.remove(0); }
            if !error.uncertain && !owned { app.notice_error(completion_next_step(&Value::Null)); }
        }
        Ok(value) if !owned && value["connected"] == true => {
            app.models.factory.value = None;
            app.notice_success(crate::tr!("Modellzugang verbunden."));
        }
        Ok(value) if !owned && value["cancelled"] != true => app.notice_error(completion_next_step(value)),
        _ => {}
    }
}

fn merge_defaults(base: &FactoryModelSettings, draft: &FactoryModelSettings, mut current: FactoryModelSettings) -> FactoryModelSettings {
    if base.default_model != draft.default_model { current.default_model.clone_from(&draft.default_model); }
    macro_rules! changed_roles {
        ($($role:ident),* $(,)?) => { $(
            if base.roles.$role != draft.roles.$role { current.roles.$role.clone_from(&draft.roles.$role); }
        )* };
    }
    changed_roles!(orchestrator, implementer, reviewer, supervisor, memorizer, merger);
    current
}

impl Login {
    fn cancel(&mut self, app: &mut App) {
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

fn oauth_path(id: &str) -> String {
    let provider = if is_copilot_access(id) { COPILOT_INTEGRATION } else { "openai" };
    format!("/v1/model-settings/accesses/{id}/{provider}/oauth")
}

fn settled_save(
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

#[derive(Default)]
pub struct ProjectPane {
    draft: Option<ProjectModelSettings>,
}

pub fn load_project(app: &mut App, id: ProjectId) {
    let mut load = app.models.projects.remove(&id).unwrap_or_default();
    load.load(app, &format!("/v1/projects/{id}/models"));
    app.models.projects.insert(id, load);
}

pub fn show_project(ui: &mut egui::Ui, app: &mut App, id: ProjectId, bottom: f32) {
    let mut pane = app.models.project_panes.remove(&id).unwrap_or_default();
    pane.show(ui, app, id, bottom);
    app.models.project_panes.insert(id, pane);
}

impl ProjectPane {
    pub fn show(&mut self, ui: &mut egui::Ui, app: &mut App, project: ProjectId, bottom: f32) {
        if !app.models.managed() {
            ui.label(crate::tr!("Zentrale Modellzugänge sind für diese Factory nicht aktiv."));
            return;
        }
        let had_load_error = app.models.projects.get(&project).is_some_and(|load| load.error.is_some());
        load_project(app, project);
        let load_error = app.models.projects.get(&project).is_some_and(|load| load.error.is_some());
        if load_error && !had_load_error {
            app.project_notice(crate::app::ToastKind::Error, Some(project), crate::tr!("Projektmodelle konnten nicht geladen werden."));
        }
        let ready = app.models.ready_catalog();
        let Some(factory) = app.models.factory.value.as_ref() else {
            ui.label(crate::tr!("Modellkatalog lädt …"));
            return;
        };
        let Some(saved) = app
            .models
            .projects
            .get(&project)
            .and_then(|load| load.value.as_ref())
        else {
            if load_error {
                if design::button(ui, egui::Button::new(crate::tr!("Erneut laden")), design::offline(app.online)).clicked() {
                    app.models.projects.get_mut(&project).unwrap().error = None;
                }
            } else if app.online {
                ui.label(crate::tr!("Projektmodelle laden …"));
            }
            return;
        };
        let path = format!("/v1/projects/{project}/models");
        let mut draft = self.draft.clone().or_else(|| crate::project_settings::saved_pane_draft::<SetProjectModels>(app, &path)
            .map(|mut draft| { draft.settings.revision = saved.revision; draft.settings }))
            .unwrap_or_else(|| saved.clone());
        let editable = app.online;
        egui::ScrollArea::vertical()
            .id_salt(("project-models-fields", project))
            .max_height((bottom - ui.cursor().top()).max(0.0))
            .show(ui, |ui| {
                design::section_heading(ui, crate::tr!("Standardmodell"));
                let default = factory.default_model.as_ref()
                    .map_or_else(|| crate::tr!("Nicht eingerichtet").into(), |model| label(&factory.accesses, model));
                ui.label(crate::tr!("Aus der Factory: {default}", default = default));
                ui.add_space(16.0);
                design::section_heading(ui, crate::tr!("Agenten-Overrides"));
                ui.label(crate::tr!("Ohne eigene Auswahl gilt das jeweilige Rollenmodell der Factory."));
                ui.add_space(6.0);
                ui.add_enabled_ui(editable, |ui| {
                    roles(ui, "project-models", &ready, &mut draft.roles, design::offline(editable))
                });
            });
        self.draft = (draft != *saved).then(|| draft.clone());
    }
}

pub(crate) fn project_draft(app: &App, project: ProjectId) -> Option<Value> {
    let settings = app.models.project_panes.get(&project)?.draft.as_ref()?;
    Some(json!(SetProjectModels { request_id: RequestId::new(), settings: settings.clone() }))
}

pub(crate) fn discard_project_draft(app: &mut App, project: ProjectId) {
    if let Some(pane) = app.models.project_panes.get_mut(&project) {
        pane.draft = None;
    }
}

pub(crate) fn confirm_project_save(app: &mut App, project: ProjectId, value: Value) -> bool {
    let Ok(settings) = serde_json::from_value(value) else { return false; };
    app.models.projects.entry(project).or_default().value = Some(settings);
    discard_project_draft(app, project);
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn provider_edit_dialog_updates_existing_access_without_requiring_secrets_or_login() {
        for provider in Provider::available().filter(|p| *p != Provider::ClaudeAgent) {
            let mut app = crate::tests::fixture();
            seed(&mut app, true);
            app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
            let (id, _) = provider.new_access();
            let settings = app.models.factory.value.as_mut().unwrap();
            settings.accesses[0].id = id.clone();
            settings.accesses[0].name = "Arbeit".into();
            app.models.pane.status.entry(id.clone()).or_default().value = Some(Status { state: "ready".into() });
            let ctx = app.backend.context().clone();
            let frame = |app: &mut App, events| ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
                events, ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show_factory(ui, app, None));
                show_add_dialog(ctx, app);
            });
            let click = |pos| vec![egui::Event::PointerMoved(pos),
                egui::Event::PointerButton { pos, pressed: true, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE },
                egui::Event::PointerButton { pos, pressed: false, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE }];
            let _ = frame(&mut app, vec![]);
            let edit = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-provider-edit", &id)))).unwrap();
            let _ = frame(&mut app, click(edit.center()));
            let _ = frame(&mut app, vec![]);
            assert_eq!(app.models.pane.editing_access.as_deref(), Some(id.as_str()));
            assert_eq!(app.models.pane.name, "Arbeit");
            assert!(app.models.pane.api_key.is_empty());
            assert!(app.models.pane.endpoint.is_empty());
            let (save, enabled) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-form-save"))).unwrap();
            assert!(enabled, "{} must allow keeping the stored credentials", provider.label());
            assert!(save.bottom() <= 700.0);
            assert_eq!(app.models.pane.edit_request(), Some((format!("/v1/model-settings/accesses/{id}"), json!({"name":"Arbeit"}))));
            app.models.pane.name = "Neu".into();
            let _ = frame(&mut app, click(save.center()));
            let request = app.models.pane.key_request.expect("Save must submit the edit");
            assert!(app.models.pane.login.is_none(), "Editing must not start OAuth");
            app.responses.insert(request, Ok(json!({"connected":true})));
            let _ = frame(&mut app, vec![]);
            assert!(!app.models.pane.naming);
            assert!(app.models.pane.editing_access.is_none());
            assert!(app.models.pane.api_key.is_empty());
        }
    }

    #[test]
    fn provider_edit_payload_only_replaces_explicitly_entered_credentials() {
        let mut pane = FactoryPane { editing_access: Some("stable-id".into()),
            name: " Arbeit ".into(), ..Default::default() };
        assert_eq!(pane.edit_request().unwrap().1, json!({"name":"Arbeit"}));
        pane.api_key = " new-key ".into();
        pane.endpoint = " http://localhost:4000 ".into();
        let (path, body) = pane.edit_request().unwrap();
        assert_eq!(path, "/v1/model-settings/accesses/stable-id");
        assert_eq!(body, json!({"name":"Arbeit","key":"new-key","url":"http://localhost:4000"}));
    }

    #[test]
    fn provider_edit_keeps_failed_draft_and_actions_visible_and_validates_names() {
        for size in [egui::vec2(640.0, 480.0), egui::vec2(1280.0, 1000.0)] {
            let mut app = crate::tests::fixture();
            seed(&mut app, true);
            app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
            let id = KeyModelProvider::LiteLlm.new_access_id();
            let access = &mut app.models.factory.value.as_mut().unwrap().accesses[0];
            access.id = id.clone();
            access.name = "Belegt".into();
            app.models.pane = FactoryPane {
                provider: Provider::Key(KeyModelProvider::LiteLlm), editing_access: Some(id.clone()),
                name: "Neue Arbeit".into(), api_key: "replacement-key".into(),
                endpoint: "http://localhost:4000".into(), naming: true, key_request: Some(777),
                ..Default::default()
            };
            app.responses.insert(777, Err(crate::backend::Failure {
                message: "Factory HTTP 503".into(), uncertain: false,
            }));
            let ctx = app.backend.context().clone();
            let frame = |app: &mut App| ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            }, |ctx| show_add_dialog(ctx, app));
            for _ in 0..3 {
                let _ = frame(&mut app);
                let (save, _) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-form-save"))).unwrap();
                let body = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-provider-form-body"))).unwrap();
                assert!(body.bottom() <= save.top());
                assert!(save.bottom() <= size.y && save.right() <= size.x);
            }
            assert!(ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-form-save"))).unwrap().1);
            assert!(app.models.pane.naming);
            assert!(app.models.pane.key_request.is_none());
            assert_eq!(app.models.pane.name, "Neue Arbeit");
            assert_eq!(app.models.pane.api_key, "replacement-key");
            assert_eq!(app.models.pane.endpoint, "http://localhost:4000");
            app.models.factory.value.as_mut().unwrap().accesses.push(ModelAccess {
                id: "another".into(), name: "Privat".into(), models: vec![], transports: Default::default(),
            });
            app.models.pane.name = "pRiVaT".into();
            let _ = frame(&mut app);
            let enabled = || ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-form-save"))).unwrap().1;
            assert!(!enabled(), "Another access's name must not be reused");
            app.models.pane.name = "Belegt".into();
            let _ = frame(&mut app);
            assert!(enabled(), "The edited access's own name is valid");
            app.access = None;
            let _ = frame(&mut app);
            assert!(!enabled(), "Only admins can save provider edits");
            assert_eq!(app.models.pane.editing_access.as_deref(), Some(id.as_str()));
        }
    }

    #[test]
    fn claude_saved_consent_without_catalog_can_be_saved_again() {
        let mut app = crate::tests::fixture();
        app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
        app.server = crate::persistence::LOCAL_FACTORY_URL.into();
        app.settings.local_factory_claude_login = Some(std::path::PathBuf::from("C:/claude"));
        let mut pane = FactoryPane { provider: Provider::ClaudeAgent,
            name: "Claude Arbeit".into(), naming: true, ..Default::default() };
        pane.claude_options.value = Some(ClaudeRunnerOptions {
            selected: None, factory_granted: false, runners: vec![],
        });
        let ctx = app.backend.context().clone();
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| pane.show_key_dialog(ctx, &mut app));
        }
        let (_, enabled) = ctx.data(|data| data.get_temp::<(egui::Rect, bool)>(
            egui::Id::new("test-provider-form-save"))).unwrap();
        assert!(enabled, "Persisted consent must not block retrying provider registration");
        assert!(pane.claude_source().is_none());
    }

    #[test]
    fn claude_registration_completion_clears_form_and_displays_pending_provider() {
        let mut app = crate::tests::fixture();
        seed(&mut app, true);
        app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
        app.models.pane.provider = Provider::ClaudeAgent;
        app.models.pane.name = "Claude Arbeit".into();
        app.models.pane.naming = true;
        app.models.pane.key_request = Some(123);
        app.responses.insert(123, Ok(json!({"connected":true,"automatic_default":null})));
        let ctx = app.backend.context().clone();
        show_add_dialog(&ctx, &mut app);
        assert!(app.models.pane.name.is_empty());
        assert!(!app.models.pane.naming);
        assert!(app.models.pane.key_request.is_none());
        let mut settings = app.models.factory.value.clone().unwrap();
        settings.accesses.push(ModelAccess { id: CLAUDE_AGENT_ACCESS.into(), name: "Claude Arbeit".into(),
            models: vec![], transports: Default::default() });
        let request = app.models.factory.request.unwrap();
        app.responses.insert(request, Ok(serde_json::to_value(&settings).unwrap()));
        let mut factory = std::mem::take(&mut app.models.factory);
        factory.settle(&mut app);
        app.models.factory = factory;
        let mut pane = std::mem::take(&mut app.models.pane);
        pane.claude_options.value = Some(ClaudeRunnerOptions {
            selected: None, factory_granted: false, runners: vec![],
        });
        let mut text = vec![];
        for shape in ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui|
                pane.show_providers(ui, &mut app, &settings, true, None));
        }).shapes {
            crate::tests::shape_text(&shape.shape, &mut text);
        }
        assert!(text.iter().any(|text| text.contains("Claude Arbeit")), "{text:?}");
        assert!(text.iter().any(|text| text.contains(crate::tr!("Wartet auf Claude-Modelle eines Runners."))), "{text:?}");
    }

    #[test]
    fn claude_grants_advance_one_at_a_time_and_stop_after_a_concrete_error() {
        let mut app = crate::tests::fixture();
        let first = RunnerId::new();
        let second = RunnerId::new();
        app.models.pane.claude_save = Some(ClaudeSave {
            server: app.server.clone(), name: "Claude".into(), login: None,
            runners: [first, second].into(), awaiting_runner: true,
        });
        claude_runner_result(&mut app, &crate::local_runners::Outcome::Finished(None));
        let saving = app.models.pane.claude_save.as_mut().unwrap();
        assert_eq!(saving.runners, [second]);
        assert!(!saving.awaiting_runner);
        saving.awaiting_runner = true;
        claude_runner_result(&mut app, &crate::local_runners::Outcome::Failed {
            diagnostic: "Runner port already in use".into(), message: None,
        });
        assert!(app.models.pane.claude_save.is_none());
    }

    #[test]
    fn claude_dialog_puts_consent_below_name_and_keeps_actions_outside_scroll_area() {
        for size in [egui::vec2(640.0, 480.0), egui::vec2(1280.0, 1000.0)] {
            let mut app = crate::tests::fixture();
            let ctx = app.backend.context().clone();
            let mut pane = FactoryPane { provider: Provider::ClaudeAgent,
                name: "Claude".into(), naming: true, ..Default::default() };
            pane.claude_options.value = Some(ClaudeRunnerOptions {
                selected: None, factory_granted: false,
                runners: (0..12).map(|i| ClaudeRunner {
                    id: RunnerId::new(), name: format!("Remote Runner {i}"), online: false,
                    catalog_ready: false, models: vec![],
                }).collect(),
            });
            for _ in 0..3 {
                let _ = ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                }, |ctx| pane.show_key_dialog(ctx, &mut app));
                let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(id))).unwrap();
                let name = rect("test-provider-form-name");
                let explanation = rect("test-claude-explanation");
                let body = rect("test-provider-form-body");
                let save = rect("test-settings-save");
                let cancel = rect("test-provider-form-cancel");
                assert!(name.bottom() <= explanation.top());
                assert!(body.bottom() <= save.top(), "{body:?} {save:?}");
                assert!(cancel.right() <= save.left());
                assert!(save.bottom() <= size.y && save.right() <= size.x);
            }
            assert!(app.settings.local_factory_claude_login.is_none());
            assert!(pane.claude_save.is_none()); // Rendering alone never grants consent.
        }
    }

    use super::*;

    #[test]
    fn setup_wizard_hides_claude_default_until_factory_consent_is_active() {
        let mut app = crate::tests::fixture();
        app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
        seed(&mut app, false);
        let claude = ModelAccess { id: CLAUDE_AGENT_ACCESS.into(), name: "Claude".into(), models: vec!["opus".into()], transports: Default::default() };
        app.models.factory.value.as_mut().unwrap().accesses.push(claude.clone());
        app.models.pane.status.entry(claude.id).or_default().value = Some(Status { state: "ready".into() });
        app.models.setup_access_connected = true;
        app.server = crate::persistence::LOCAL_FACTORY_URL.into();
        app.settings.local_factory_claude_login = Some("/claude".into());
        let draw = |app: &mut App, granted: Option<bool>| {
            app.models.pane.claude_options.value = granted.map(|factory_granted| ClaudeRunnerOptions { selected: None, runners: vec![], factory_granted });
            app.models.pane.draft = None;
            if let Some(settings) = &mut app.models.factory.value {
                settings.default_model = Some(ModelSelection { access_id: CLAUDE_AGENT_ACCESS.into(), model_id: "opus".into() });
            }
            let mut text = vec![];
            for shape in app.backend.context().clone().run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show_setup_wizard(ui, app, 600.0));
            }).shapes { crate::tests::shape_text(&shape.shape, &mut text); }
            let next = app.backend.context().data_mut(|data| data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-model-setup-next"))).unwrap().1;
            (text, app.models.pane.draft.as_ref().and_then(|draft| draft.default_model.clone()), next)
        };
        let (text, chosen, _) = draw(&mut app, Some(false));
        assert!(text.iter().any(|s| s.contains("erst nach einem Neustart von YoloForge")), "{text:?}");
        assert!(chosen.is_none());
        let (text, chosen, next) = draw(&mut app, Some(true));
        assert!(!text.iter().any(|s| s.contains("Neustart")));
        assert_eq!(chosen.unwrap().access_id, CLAUDE_AGENT_ACCESS);
        assert!(next);
        let (_, chosen, next) = draw(&mut app, None);
        assert_eq!(chosen.unwrap().access_id, CLAUDE_AGENT_ACCESS);
        assert!(!next, "Claude stays unconfirmed until the Factory consent is known");
        app.settings.local_factory_claude_login = None;
        let (text, _, _) = draw(&mut app, Some(false));
        assert!(text.iter().any(|s| s.contains("--claude-agent-config-dir")), "{text:?}");
    }

    #[test]
    fn setup_wizard_blocks_claude_after_consent_query_failure_and_recovers() {
        let mut app = crate::tests::fixture();
        app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
        seed(&mut app, false);
        let other = app.models.factory.value.as_ref().unwrap().accesses[0].id.clone();
        app.models.factory.value.as_mut().unwrap().accesses.push(ModelAccess {
            id: CLAUDE_AGENT_ACCESS.into(), name: "Claude".into(), models: vec!["opus".into()], transports: Default::default(),
        });
        app.models.pane.status.entry(CLAUDE_AGENT_ACCESS.into()).or_default().value = Some(Status { state: "ready".into() });
        app.models.setup_access_connected = true;
        let draw = |app: &mut App, access: &str| {
            app.models.pane.draft = None;
            app.models.factory.value.as_mut().unwrap().default_model = Some(ModelSelection {
                access_id: access.into(), model_id: if access == CLAUDE_AGENT_ACCESS { "opus" } else { "demo" }.into(),
            });
            let mut text = vec![];
            for shape in app.backend.context().clone().run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show_setup_wizard(ui, app, 600.0));
            }).shapes { crate::tests::shape_text(&shape.shape, &mut text); }
            let next = app.backend.context().data_mut(|data| data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-model-setup-next"))).unwrap().1;
            (text, next)
        };
        // A failed refresh must also block a previously granted, cached consent.
        for granted in [None, Some(true)] {
            app.models.pane.claude_options.value = granted.map(|factory_granted| ClaudeRunnerOptions {
                selected: None, runners: vec![], factory_granted,
            });
            app.models.pane.claude_options.request = Some(71);
            app.models.pane.claude_refresh = Some(Instant::now() + Duration::from_secs(5));
            app.responses.insert(71, Err(crate::backend::Failure { message: "Factory HTTP 503".into(), uncertain: false }));
            let (text, next) = draw(&mut app, CLAUDE_AGENT_ACCESS);
            assert!(!next, "A failed consent query must not permit saving Claude");
            assert!(text.iter().any(|s| s.contains("Factory HTTP 503") && s.contains("automatisch erneut")), "{text:?}");
            assert!(draw(&mut app, &other).1, "Other providers remain usable");
        }
        // The existing refresh retries automatically, clearing the error while loading.
        app.models.pane.claude_refresh = None;
        assert!(!draw(&mut app, CLAUDE_AGENT_ACCESS).1);
        assert!(app.models.pane.claude_options.error.is_none());
        let request = app.models.pane.claude_options.request.unwrap();
        app.responses.insert(request, Ok(json!({ "selected": null, "runners": [], "factory_granted": true })));
        assert!(draw(&mut app, CLAUDE_AGENT_ACCESS).1, "A successful retry enables Claude again");
    }

    #[test]
    fn rejected_default_models_show_the_factory_reason() {
        let mut app = crate::tests::fixture();
        let mut pane = FactoryPane { save: Some(7), ..Default::default() };
        app.responses.insert(7, Err(crate::backend::Failure {
            message: "Claude Agent als Merger oder Standardmodell: factoryd lokal mit --claude-agent-config-dir starten (Factory HTTP 400)".into(),
            uncertain: false }));
        let mut factory = Load::default();
        pane.settle_defaults(&mut app, &mut factory, &mut None);
        assert!(app.notices.iter().any(|notice| notice.0.contains("--claude-agent-config-dir")));
    }

    #[test]
    fn defaults_conflict_only_reapplies_user_changed_fields() {
        let model = |id: &str| ModelSelection { access_id: "test".into(), model_id: id.into() };
        let base = FactoryModelSettings { revision: factory_core::Revision(1), default_model: Some(model("base")), roles: Default::default(), accesses: vec![] };
        let mut draft = base.clone();
        draft.default_model = Some(model("user-default"));
        draft.roles.reviewer = Some(model("user-reviewer"));
        let mut latest = base.clone();
        latest.revision = factory_core::Revision(2);
        latest.roles.implementer = Some(model("remote-implementer"));
        latest.roles.merger = Some(model("remote-merger"));
        let merged = merge_defaults(&base, &draft, latest.clone());
        assert_eq!(merged.revision, latest.revision);
        assert_eq!(merged.default_model, draft.default_model);
        assert_eq!(merged.roles.reviewer, draft.roles.reviewer);
        assert_eq!(merged.roles.implementer, latest.roles.implementer);
        assert_eq!(merged.roles.merger, latest.roles.merger);
    }

    #[test]
    fn device_login_opens_browser_once_and_starts_waiting_automatically() {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let mut pane = FactoryPane::default();
        pane.login = Some(Login {
            access: "factory-test".into(),
            begin: 123,
            prompt: None,
            code: String::new(),
            finish: None,
            cancelling: false,
            checking: false,
        });
        app.responses.insert(
            123,
            Ok(json!({
                "attemptID":"demo","url":"https://auth.openai.com/codex/device",
                "instructions":"Enter code: DEMO-CODE","mode":"auto"
            })),
        );
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            pane.show_login(ctx, &mut app)
        });
        assert_eq!(
            frame
                .platform_output
                .commands
                .iter()
                .filter(|command| matches!(command, egui::OutputCommand::OpenUrl(_)))
                .count(),
            1
        );
        let finish = pane
            .login
            .as_ref()
            .unwrap()
            .finish
            .expect("automatic OAuth completion");
        assert!(app.in_flight.contains(&finish));
        assert_eq!(app.settings.pending[0].body, json!({"attempt_id":"demo"}));
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            pane.show_login(ctx, &mut app)
        });
        assert!(!frame
            .platform_output
            .commands
            .iter()
            .any(|command| matches!(command, egui::OutputCommand::OpenUrl(_))));
        assert_eq!(pane.login.as_ref().unwrap().finish, Some(finish));
        let button: egui::Rect = ctx
            .data_mut(|data| {
                data.get_temp(egui::Id::new(("test-icon-button", crate::tr!("Code kopieren"))))
            })
            .unwrap();
        let pos = button.center();
        let frame = ctx.run(
            egui::RawInput {
                events: vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| pane.show_login(ctx, &mut app),
        );
        assert!(frame.platform_output.commands.iter().any(
            |command| matches!(command, egui::OutputCommand::CopyText(code) if code == "DEMO-CODE")
        ));
    }

    #[test]
    fn memorizer_and_merger_model_selections_are_visible_in_factory_and_project_settings() {
        let mut app = crate::tests::fixture();
        seed(&mut app, true);
        let project = app.project().unwrap().id;
        app.models.projects.entry(project).or_default().value = Some(ProjectModelSettings {
            revision: factory_core::Revision(1),
            roles: RoleModels::default(),
        });
        let ctx = app.backend.context().clone();
        for (mut pane, section) in [
            (ProjectSettings::factory(), ProjectSection::DefaultModels),
            (ProjectSettings::new(project), ProjectSection::Models),
        ] {
            pane.selected = section;
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 900.0))),
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| pane.show(ui, &mut app, 730.0));
            });
            for role in ["Memorizer", "Integrator", "Reviewer"] {
                assert!(output.shapes.iter().any(|s| matches!(
                    &s.shape, egui::epaint::Shape::Text(text) if text.galley.job.text == role
                )), "{role} not visible");
            }
        }
    }

    #[test]
    fn default_model_and_project_settings_pin_save_to_the_bottom_right() {
        let mut app = crate::tests::fixture();
        seed(&mut app, true);
        let ctx = app.backend.context().clone();
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(950.0, 620.0),
            )),
            ..Default::default()
        };
        let id = app.project().unwrap().id;
        for (mut settings, section) in [
            (ProjectSettings::factory(), ProjectSection::Models),
            (ProjectSettings::factory(), ProjectSection::DefaultModels),
            (ProjectSettings::new(id), ProjectSection::General),
        ] {
            settings.selected = section;
            for _ in 0..2 {
                let _ = ctx.run(input(), |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| settings.show(ui, &mut app, 410.0));
                });
            }
            let (save, (_, _, pane)): (egui::Rect, (f32, egui::Rect, egui::Rect)) =
                ctx.data_mut(|d| {
                    (
                        d.get_temp(egui::Id::new("test-settings-save")).unwrap(),
                        d.get_temp(egui::Id::new("test-settings-geometry")).unwrap(),
                    )
                });
            assert!(
                (pane.right() - save.right()).abs() < 2.0,
                "{pane:?} {save:?}"
            );
            let bottom = if settings.project.is_some() {
                ctx.data_mut(|d| d.get_temp::<f32>(egui::Id::new("test-project-footer-bottom")).unwrap())
            } else {
                let cancel = ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-factory-settings-cancel")).unwrap());
                assert!(cancel.right() < save.left() && cancel.center().y == save.center().y);
                assert!(pane.bottom() < save.top(), "{pane:?} {save:?}");
                ctx.data_mut(|d| d.get_temp::<f32>(egui::Id::new("test-factory-settings-footer-bottom")).unwrap())
            };
            assert!((-1.0..=12.0).contains(&(bottom - save.bottom())), "{bottom} {save:?}");
        }
    }

    #[test]
    fn first_login_opens_confirmation_then_default_models() {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let mut pane = FactoryPane::default();
        pane.login = Some(Login {
            access: "factory-test".into(),
            begin: 98,
            prompt: None,
            code: String::new(),
            finish: Some(99),
            cancelling: false,
            checking: false,
        });
        app.responses.insert(
            99,
            Ok(json!({"connected":true,
            "automatic_default":{"access_id":"factory-test","model_id":"discovered-model"}})),
        );
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            pane.show_login(ctx, &mut app);
        });
        let mut dialog = app.dialog.take().unwrap();
        assert!(
            matches!(&dialog, crate::dialogs::Dialog::ModelDefaultsConfigured { model } if model == "discovered-model")
        );
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            dialog.show(ctx, &mut app);
        });
        let _ = ctx.run(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                assert!(dialog.show(ctx, &mut app));
            },
        );
        assert!(matches!(
            app.dialog,
            Some(crate::dialogs::Dialog::FactorySettings)
        ));
        assert_eq!(
            app.factory_settings.as_ref().unwrap().selected,
            ProjectSection::DefaultModels
        );
    }

    #[test]
    fn oauth_failure_is_shown_as_toast_not_as_inline_error() {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let mut pane = FactoryPane::default();
        let request = 123;
        pane.login = Some(Login {
            access: "factory-test".into(),
            begin: request,
            prompt: None,
            code: String::new(),
            finish: None,
            cancelling: false,
            checking: false,
        });
        app.responses.insert(
            request,
            Err(crate::backend::Failure {
                message: "Die ChatGPT-Anmeldung konnte nicht gestartet werden.".into(),
                uncertain: false,
            }),
        );
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            pane.show_login(ctx, &mut app);
        });
        assert!(pane.login.is_none());
        assert_eq!(
            app.notices.last().unwrap().0,
            "Die ChatGPT-Anmeldung konnte nicht gestartet werden."
        );
    }

    #[test]
    fn oauth_completion_journals_only_attempt_and_reconciles_after_restart() {
        let mut app = crate::tests::fixture();
        let id = submit_completion(&mut app, "factory-test", "test", json!("not-a-real-code"));
        assert!(app.in_flight.contains(&id));
        let persisted = serde_json::to_string(&app.settings).unwrap();
        assert!(!persisted.contains("not-a-real-code"));
        let mut restarted = crate::tests::fixture();
        restarted.settings = serde_json::from_str(&persisted).unwrap();
        assert_eq!(restarted.settings.pending[0].body, json!({"attempt_id":"test"}));
        let snapshot = restarted.snapshot.as_deref().unwrap().clone();
        restarted.backend.emit_for_test(crate::backend::Event::Snapshot(Ok(snapshot)));
        restarted.receive();
        assert!(restarted.in_flight.contains(&id));
        restarted.backend.emit_for_test(crate::backend::Event::Request(id, Ok(json!({"connected":true}))));
        restarted.receive();
        assert!(restarted.settings.pending.is_empty());
    }

    #[test]
    fn api_key_provider_draft_is_masked_and_never_persisted() {
        let mut app = crate::tests::fixture();
        crate::i18n::set_language(crate::i18n::Language::German);
        seed(&mut app, false);
        let pane = &mut app.models.pane;
        pane.provider = Provider::Key(KeyModelProvider::Gemini);
        pane.naming = true;
        pane.name = "Gemini Test".into();
        pane.api_key = "dummy-secret-for-render-test".into();
        let ctx = app.backend.context().clone();
        let render = |app: &mut App| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 600.0),
                    )),
                    ..Default::default()
                },
                |ctx| show_add_dialog(ctx, app),
            )
        };
        let _ = render(&mut app);
        fn text_of(shape: &egui::epaint::Shape, text: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(value) => text.push(value.galley.job.text.clone()),
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().for_each(|shape| text_of(shape, text));
                }
                _ => {}
            }
        }
        let mut text = Vec::new();
        for shape in render(&mut app).shapes {
            text_of(&shape.shape, &mut text);
        }
        assert!(text.iter().any(|text| text == crate::tr!("API-Schlüssel")), "{text:?}");
        assert!(text.iter().any(|text| text == crate::tr!("Speichern")), "{text:?}");
        assert!(!text.iter().any(|text| text.contains("dummy-secret")));
        assert!(!serde_json::to_string(&app.settings).unwrap().contains("dummy-secret"));
        assert!(!text.iter().any(|text| text == crate::tr!("Server-URL")));
        let rect = |id| ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(id))).unwrap();
        let body = rect("test-provider-form-body");
        let save = rect("test-settings-save");
        let cancel = rect("test-provider-form-cancel");
        assert!(body.bottom() < cancel.top() && cancel.right() <= save.left(),
            "body {body:?}, cancel {cancel:?}, save {save:?}");
        for provider in [KeyModelProvider::LiteLlm, KeyModelProvider::Ollama] {
            app.models.pane.provider = Provider::Key(provider);
            let mut text = Vec::new();
            for shape in render(&mut app).shapes {
                text_of(&shape.shape, &mut text);
            }
            assert!(text.iter().any(|text| text == crate::tr!("Server-URL")), "{provider:?}");
            assert_eq!(
                text.iter().any(|text| text == crate::tr!("API-Schlüssel (optional)")),
                provider == KeyModelProvider::Ollama,
            );
        }
        app.models.pane.provider = Provider::OpenCodeFree;
        let mut text = Vec::new();
        for shape in render(&mut app).shapes {
            text_of(&shape.shape, &mut text);
        }
        assert!(!text.iter().any(|text| text == crate::tr!("API-Schlüssel")
            || text == crate::tr!("API-Schlüssel (optional)") || text == crate::tr!("Server-URL")));
        app.models.pane.provider = Provider::Key(KeyModelProvider::OpenCodeConsole);
        let mut text = Vec::new();
        for shape in render(&mut app).shapes {
            text_of(&shape.shape, &mut text);
        }
        assert!(text.iter().any(|text| text == crate::tr!("API-Schlüssel")));
        assert!(!text.iter().any(|text| text == crate::tr!("Server-URL")));
    }

    #[test]
    fn copilot_is_available_as_a_direct_oauth_provider() {
        assert!(Provider::available().any(|provider| provider == Provider::Copilot));
        let (access, path) = Provider::Copilot.new_access();
        assert!(is_copilot_access(&access));
        assert_eq!(path, format!("/v1/model-settings/accesses/{access}/github-copilot/oauth/start"));
    }

    #[test]
    fn onboarding_reuses_key_and_oauth_completion_and_opens_only_the_first_project_wizard() {
        for oauth in [false, true] {
            for existing_projects in [false, true] {
                let mut app = crate::tests::fixture();
                seed(&mut app, false);
                app.models.setup_wizard = true;
                app.models.prompted = true;
                app.dialog = Some(crate::dialogs::Dialog::ModelSetupRequired);
                if !existing_projects {
                    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).projects.clear();
                    app.settings.project = None;
                    app.settings.cached_projects.clear();
                }
                app.models.pane.name = "My provider".into();
                if oauth {
                    app.models.pane.login = Some(Login {
                        access: "factory-openai-new".into(), begin: 701, prompt: None, code: String::new(),
                        finish: Some(700), cancelling: false, checking: false,
                    });
                } else {
                    app.models.pane.provider = Provider::OpenCodeFree;
                    app.models.pane.naming = true;
                    app.models.pane.key_request = Some(700);
                }
                let automatic = ModelSelection { access_id: "new-provider".into(), model_id: "new-model".into() };
                app.responses.insert(700, Ok(json!({"connected":true,"automatic_default":automatic})));
                let ctx = app.backend.context().clone();
                let _ = ctx.run(egui::RawInput::default(), |ctx| show_add_dialog(ctx, &mut app));
                assert!(!app.models.needs_setup());
                assert_eq!(app.models.factory.value.as_ref().unwrap().default_model, Some(automatic));
                assert!(app.factory_settings.is_none());
                assert!(app.settings.pending.is_empty(), "Provider completion must not create the project yet");
                if existing_projects {
                    assert!(app.dialog.is_none());
                } else {
                    assert!(matches!(app.dialog, Some(crate::dialogs::Dialog::Form(ref form)) if form.path == "/v1/projects"));
                }
            }
        }
    }

    #[test]
    fn checking_provider_preserves_sidebar_quota_across_frames() {
        let mut app=crate::tests::fixture();
        seed(&mut app,true);
        let ctx=app.backend.context().clone();
        crate::ai_providers::poll(&mut app,&ctx);
        crate::ai_providers::receive(&mut app,0,Ok(vec![factory_protocol::provider_usage::ProviderUsage {
            access_id:"factory-test".into(),provider_id:"openai".into(),name:"Work".into(),
            checked_unix_ms:Some(1),
            windows:vec![factory_protocol::provider_usage::UsageWindow {
                scope:None,duration_seconds:18000,remaining_percent:77.0,resets_unix_ms:None}],
            ..Default::default()
        }]));
        for state in ["ready","checking","checking","ready"] {
            app.models.pane.status.get_mut("factory-test").unwrap().value=Some(Status {state:state.into()});
            let _=ctx.run(egui::RawInput::default(),|ctx| {
                egui::CentralPanel::default().show(ctx,|ui|crate::ai_providers::menu(ui,&app));
            });
            let (_,remaining,_)=ctx.data(|data|data.get_temp::<(egui::Rect,Option<f64>,egui::Color32)>(
                egui::Id::new(("test-provider-bar","factory-test"))).unwrap());
            assert_eq!(remaining,app.online.then_some(77.0),"{state}");
        }
    }

    #[test]
    fn connected_provider_remains_in_sidebar_when_quota_route_is_missing_or_empty() {
        for failed in [false,true] {
            let mut app=crate::tests::fixture();
            let id="factory-openai-legacy".to_string();
            app.models.factory.value=Some(FactoryModelSettings {
                revision:factory_core::Revision(0),roles:RoleModels::default(),default_model:None,
                accesses:vec![ModelAccess {id:id.clone(),name:"OpenAI".into(),
                    models:vec!["native-model".into()],transports:Default::default()}],
            });
            app.models.pane.status.entry(id.clone()).or_default().value=
                Some(Status {state:"ready".into()});
            let ctx=app.backend.context().clone();
            crate::ai_providers::poll(&mut app,&ctx);
            crate::ai_providers::receive(&mut app,0,if failed {
                Err(crate::backend::Failure {message:"HTTP 404: quota route missing".into(),uncertain:false})
            } else {Ok(Vec::new())});
            let output=ctx.run(egui::RawInput::default(),|ctx| {
                egui::CentralPanel::default().show(ctx,|ui| {
                    ui.set_width(220.0);
                    crate::ai_providers::menu(ui,&app);
                });
            });
            let (_,remaining,color)=ctx.data(|data|data.get_temp::<(egui::Rect,Option<f64>,egui::Color32)>(
                egui::Id::new(("test-provider-bar",&id))).expect("Connected OpenAI must have a sidebar bar"));
            assert_eq!(remaining,None);
            assert_eq!(color,crate::app::MUTED);
            let labels=output.shapes.iter().filter_map(|shape|match &shape.shape {
                egui::epaint::Shape::Text(text)=>Some(text.galley.text()),_=>None,
            }).collect::<Vec<_>>();
            assert!(labels.contains(&"OpenAI"));
            assert!(!labels.iter().any(|label|matches!(*label,"Keine aktiven Provider"|"No active providers")));
        }
    }

    #[test]
    fn claude_agent_catalog_status_enables_native_model_selection() {
        let mut state = Models::default();
        let (id, path) = Provider::ClaudeAgent.new_access();
        state.factory.value = Some(FactoryModelSettings {
            revision: factory_core::Revision(0), roles: RoleModels::default(), default_model: None,
            accesses: vec![ModelAccess { id: id.clone(), name: "Claude Agent".into(),
                models: vec!["opus".into()], transports: Default::default() }],
        });
        assert_eq!(path, "/v1/model-settings/claude-agent");
        assert!(state.ready_catalog().is_empty());
        state.pane.status.entry(id).or_default().value = Some(Status { state: "local_only".into() });
        assert_eq!(state.ready_catalog()[0].models, ["opus"]);
    }

    #[test]
    fn provider_menu_shows_all_choices_at_full_width_without_scrolling() {
        let ctx = egui::Context::default();
        let mut pane = FactoryPane::default();
        let mut button = egui::Rect::NOTHING;
        let mut frame = |events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0))),
            events, ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                button = pane.provider_picker(ui).rect;
            });
        });
        let _ = frame(vec![]);
        drop(frame);
        assert!(button.width() >= 250.0);
        let pos = button.center();
        let mut frame = |events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0))),
            events, ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| { pane.provider_picker(ui); });
        });
        let click = |pressed| egui::Event::PointerButton {
            pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
        };
        let _ = frame(vec![egui::Event::PointerMoved(pos), click(true), click(false)]);
        let output = frame(vec![]);
        for provider in Provider::available() {
            assert!(output.shapes.iter().any(|s| match &s.shape {
                egui::epaint::Shape::Text(text) => text.galley.job.text == provider.label()
                    && text.galley.elided == false
                    && s.clip_rect.contains_rect(text.galley.rect.translate(text.pos.to_vec2())),
                _ => false,
            }), "{} wasn't fully visible: {:?}", provider.label(), output.shapes.iter().filter_map(|s| {
                match &s.shape {
                    egui::epaint::Shape::Text(text) if text.galley.job.text == provider.label() => {
                        Some((s.clip_rect, text.galley.rect.translate(text.pos.to_vec2()), text.galley.elided))
                    }
                    _ => None,
                }
            }).collect::<Vec<_>>());
        }
    }

    #[test]
    fn provider_trash_requires_confirmation() {
        let mut app = crate::tests::fixture();
        seed(&mut app, true);
        app.access = Some(factory_protocol::AccessView {
            role: DeviceRole::Admin, device_id: None, runner_id: None,
        });
        let ctx = app.backend.context().clone();
        let frame = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0))),
            events, ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| show_factory(ui, app, None));
            show_add_dialog(ctx, app);
        });
        let click = |pos| {
            let button = |pressed| egui::Event::PointerButton {
                pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
            };
            vec![egui::Event::PointerMoved(pos), button(true), button(false)]
        };
        let rect = |id| ctx.data_mut(|d| d.get_temp::<egui::Rect>(id)).unwrap();
        let _ = frame(&mut app, vec![]);
        let trash = rect(egui::Id::new(("test-icon-button", crate::tr!("Modellzugang löschen"))));
        assert!(trash.top() < 220.0, "Access rows must sit at the top of the list: {trash:?}");
        let _ = frame(&mut app, click(trash.center()));
        assert!(app.models.pane.remove_access.is_some());
        assert!(app.models.pane.remove_request.is_none());
        let _ = frame(&mut app, vec![]);
        let confirm = rect(egui::Id::new("test-model-remove-confirm"));
        let _ = frame(&mut app, click(confirm.center()));
        assert_eq!(app.models.pane.remove_request.as_ref().unwrap().0, "factory-test");
        assert!(app.models.pane.remove_access.is_none());
    }

    #[test]
    fn same_model_on_two_accounts_has_different_display_labels() {
        let mut app = crate::tests::fixture();
        seed(&mut app, true);
        let catalog = &mut app.models.factory.value.as_mut().unwrap().accesses;
        catalog.push(ModelAccess {
            id: "factory-private".into(),
            name: "OpenAI Privat".into(),
            models: vec!["demo".into()],
            transports: Default::default(),
        });
        let model = |id: &str| ModelSelection {
            access_id: id.into(),
            model_id: "demo".into(),
        };
        assert_eq!(
            label(catalog, &model("factory-test")),
            format!("demo / {}", crate::tr!("OpenAI Arbeit"))
        );
        assert_eq!(
            label(catalog, &model("factory-private")),
            "demo / OpenAI Privat"
        );
    }

    #[test]
    fn add_access_dialog_only_asks_for_a_name_and_keeps_it_on_close() {
        let mut app = crate::tests::fixture();
        seed(&mut app, false);
        app.models.pane.naming = true;
        app.models.pane.name = "OpenAI Privat".into();
        let ctx = app.backend.context().clone();
        let mut text = Vec::new();
        fn collect(shape: &egui::epaint::Shape, text: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(value) => text.push(value.galley.job.text.clone()),
                egui::epaint::Shape::Vec(children) => {
                    children.iter().for_each(|child| collect(child, text))
                }
                _ => {}
            }
        }
        let render = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900.0, 600.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| show_add_dialog(ctx, app),
            )
        };
        let _ = render(&mut app, vec![]);
        for shape in render(&mut app, vec![]).shapes {
            collect(&shape.shape, &mut text);
        }
        assert!(text.iter().any(|s| s == "Name"));
        assert!(text
            .iter()
            .any(|s| s.contains(crate::tr!("Weiter zur Anmeldung"))));
        assert!(!text.iter().any(|s| s.contains("Modell-ID")));
        let _ = render(
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!app.models.pane.naming);
        assert_eq!(app.models.pane.name, "OpenAI Privat");
        assert!(app.settings.pending.is_empty());
    }
}
