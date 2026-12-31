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
    pub(crate) fn is_pending(&self) -> bool {
        self.request.is_some()
    }
    pub fn fetch(&mut self, app: &mut App, path: &str) {
        if matches!(path, "/v1/model-settings" | "/v1/model-settings/setup") {
            app.backend.refresh_global_models();
            return;
        }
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
    global_scope: Option<(u64, factory_core::BootId)>,
    connected: bool,
    setup: Load<Setup>,
    pub factory: Load<FactoryModelSettings>,
    pub projects: BTreeMap<ProjectId, Load<ProjectModelSettings>>,
    project_panes: BTreeMap<ProjectId, ProjectPane>,
    prompted: bool,
    setup_wizard: bool,
    setup_access_connected: bool,
    pane: FactoryPane,
}

impl Models {
    pub(crate) fn setup_pending(&self) -> bool {
        self.connected && self.setup.value.is_none() && self.setup.error.is_none()
    }

    pub(crate) fn configuration_pending(&self) -> bool {
        self.setup_pending()
            || (self.connected
                && self.managed()
                && self.factory.value.is_none()
                && self.factory.error.is_none())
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
        self.connected = app.online;
        if self.managed() {
            let mut pane = std::mem::take(&mut self.pane);
            pane.advance_claude_save(app);
            pane.settle_defaults(app, &mut self.factory);
            if let Some((id, result)) = pane.remove_request.as_ref().and_then(|(id, request)| {
                app.responses
                    .remove(request)
                    .map(|result| (id.clone(), result))
            }) {
                pane.remove_request = None;
                match result {
                    Ok(value) => match serde_json::from_value::<FactoryModelSettings>(
                        value["settings"].clone(),
                    ) {
                        Ok(saved) => {
                            if let Some(draft) = pane.draft.as_mut() {
                                draft.revision = saved.revision;
                                draft.accesses.clone_from(&saved.accesses);
                                for model in [
                                    &mut draft.default_model,
                                    &mut draft.roles.orchestrator,
                                    &mut draft.roles.implementer,
                                    &mut draft.roles.supervisor,
                                    &mut draft.roles.memorizer,
                                    &mut draft.roles.merger,
                                    &mut draft.roles.reviewer,
                                ] {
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
                        Err(_) => {
                            app.notice_error(crate::tr!("Das Löschen wurde nicht bestätigt."))
                        }
                    },
                    Err(error) => app.notice_error(error.message),
                }
            }
            self.pane = pane;
        }
        if self.setup_wizard
            && self.setup_access_connected
            && !self.needs_setup()
            && self
                .factory
                .value
                .as_ref()
                .is_some_and(|settings| settings.default_model.is_some())
        {
            self.setup_wizard = false;
            self.setup_access_connected = false;
            if matches!(app.dialog, Some(crate::dialogs::Dialog::ModelSetupRequired)) {
                app.dialog = None;
                if app.available_projects().is_empty() {
                    app.project_editor(None);
                }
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
                    .is_some_and(|status| {
                        matches!(status.state.as_str(), "ready" | "local_only" | "checking")
                    })
            })
            .cloned()
            .collect()
    }

    pub(crate) fn access_state(&self, id: &str) -> Option<&str> {
        self.pane
            .status
            .get(id)
            .and_then(|status| status.value.as_ref())
            .map(|status| status.state.as_str())
    }
}

pub fn tick(app: &mut App) {
    let mut state = std::mem::take(&mut app.models);
    state.tick(app);
    app.models = state;
}

pub(crate) fn changed(app: &mut App, kind: &str, id: &str) {
    if kind == "models.project_changed" {
        if let Ok(project) = id.parse::<ProjectId>() {
            app.models.projects.remove(&project);
        }
    } else if kind.is_empty() || kind.starts_with("models.") {
        app.models.projects.clear();
    }
}

pub(crate) fn receive_global(
    app: &mut App,
    boot: factory_core::BootId,
    data: crate::backend::GlobalModels,
) {
    let scope = (app.backend.generation, boot);
    if app
        .models
        .global_scope
        .is_some_and(|previous| previous != scope)
    {
        app.models.setup = Default::default();
        app.models.factory = Default::default();
        app.models.projects.clear();
        app.models.pane.status.clear();
    }
    app.models.global_scope = Some(scope);
    fn apply<T: DeserializeOwned>(
        load: &mut Load<T>,
        value: Result<Value, crate::backend::Failure>,
    ) {
        load.request = None;
        match value {
            Ok(value) => match serde_json::from_value(value) {
                Ok(value) => {
                    load.value = Some(value);
                    load.error = None;
                }
                Err(_) => load.error = Some(crate::tr!("Unerwartete Antwort der Factory.").into()),
            },
            Err(error) => load.error = Some(error.message),
        }
    }
    let unmanaged = data
        .setup
        .as_ref()
        .is_ok_and(|value| value["managed"] == false);
    apply(&mut app.models.setup, data.setup);
    if unmanaged {
        app.models.factory = Default::default();
        app.models.pane.status.clear();
    }
    if let Some(settings) = data.settings {
        match settings {
            Ok(settings) => {
                // A read already in flight at save time cannot undo its receipt.
                if app
                    .models
                    .factory
                    .value
                    .as_ref()
                    .is_some_and(|current| current.revision.0 > settings.revision.0)
                {
                    return;
                }
                app.models
                    .pane
                    .status
                    .retain(|id, _| settings.accesses.iter().any(|access| &access.id == id));
                app.models.factory.value = Some(settings);
                app.models.factory.error = None;
                app.models.factory.request = None;
            }
            Err(error) => app.models.factory.error = Some(error.message),
        }
    }
    for (id, status) in data.statuses {
        apply(app.models.pane.status.entry(id).or_default(), status);
    }
    for (key, error) in data.errors {
        match key.as_str() {
            "setup" => app.models.setup.error = Some(error),
            "settings" => app.models.factory.error = Some(error),
            _ => app.models.pane.status.entry(key).or_default().error = Some(error),
        }
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/model_settings/support/seed.rs"
));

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
        [
            Self::ChatGpt,
            Self::Copilot,
            Self::OpenCodeFree,
            Self::ClaudeAgent,
        ]
        .into_iter()
        .chain(KeyModelProvider::ALL.into_iter().map(Self::Key))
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
                None if provider_id == "openai" || id.starts_with("factory-openai-") => {
                    Self::ChatGpt
                }
                None => return None,
            },
        })
    }

    fn new_access(self) -> (String, String) {
        match self {
            Self::ChatGpt | Self::Copilot => {
                let prefix = if self == Self::Copilot {
                    COPILOT_ACCESS_PREFIX
                } else {
                    "factory-openai-"
                };
                let id = format!("{prefix}{}", RequestId::new());
                let path = format!("{}/start", oauth_path(&id));
                (id, path)
            }
            Self::Key(provider) => {
                let id = provider.new_access_id();
                let path = format!("/v1/model-settings/accesses/{id}/key");
                (id, path)
            }
            Self::OpenCodeFree => (
                OPENCODE_FREE_ACCESS.into(),
                "/v1/model-settings/opencode-free".into(),
            ),
            Self::ClaudeAgent => (
                CLAUDE_AGENT_ACCESS.into(),
                "/v1/model-settings/claude-agent".into(),
            ),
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

const CLAUDE_AGENT_GUIDE: &str = "https://github.com/farion/yoloforge/blob/main/docs/managed-opencode.md#claude-agent-einrichten";

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/model_settings/support/claude_offline_runner_keeps_its_catalog_visible.rs"
));

#[derive(Default)]
pub struct ProjectPane {
    draft: Option<ProjectModelSettings>,
}

#[cfg(test)]
#[path = "../tests/unit/model_settings/tests.rs"]
mod tests;

#[path = "model_settings/claude_runners.rs"]
mod claude_runners;
#[path = "model_settings/defaults.rs"]
mod defaults;
#[path = "model_settings/factory_dialogs.rs"]
mod factory_dialogs;
#[path = "model_settings/model_choices.rs"]
mod model_choices;
#[path = "model_settings/oauth_login.rs"]
mod oauth_login;
#[path = "model_settings/project_models.rs"]
mod project_models;
#[path = "model_settings/provider_keys.rs"]
mod provider_keys;
#[path = "model_settings/setup_wizard.rs"]
mod setup_wizard;
pub use model_choices::choice;
pub(crate) use model_choices::choice_with_width;
pub use model_choices::effective_implementer;
pub use model_choices::ephemeral;
pub use model_choices::label;
pub use model_choices::pending_task;
pub(crate) use model_choices::provider_label;
pub(crate) use model_choices::provider_name;
pub use model_choices::submitted;
pub(crate) use setup_wizard::cancel_setup;
pub use setup_wizard::open_defaults;
pub use setup_wizard::open_setup;
use setup_wizard::setup_access_connected;
pub(crate) use setup_wizard::show_setup_wizard;
mod reasoning;
pub(crate) use factory_dialogs::claude_runner_result;
use factory_dialogs::claude_runner_state;
pub(crate) use factory_dialogs::factory_defaults_can_save;
pub(crate) use factory_dialogs::factory_defaults_saving;
pub(crate) use factory_dialogs::save_factory_defaults;
pub use factory_dialogs::show_add_dialog;
pub use factory_dialogs::show_factory;
use model_choices::name_blocked;
use model_choices::roles;
use oauth_login::merge_defaults;
use oauth_login::oauth_path;
use oauth_login::oauth_pending;
pub(crate) use oauth_login::observe_completion;
use oauth_login::settled_save;
#[cfg(test)]
use oauth_login::submit_completion;
pub(crate) use project_models::confirm_project_save;
pub(crate) use project_models::discard_project_draft;
pub use project_models::load_project;
pub(crate) use project_models::project_draft;
pub use project_models::show_project;
pub(crate) use reasoning::{
    effective_reasoning, execution_label, normalize_reasoning, reasoning_choice,
};
