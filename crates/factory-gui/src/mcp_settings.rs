use crate::{app::App, design, model_settings::ephemeral};
use factory_core::{DeviceRole, LocalMcp, ProjectId, RequestId, Revision, RunnerId};
use factory_protocol::mcp::*;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const CATALOG: &str = "/v1/mcp/local";
const CHOICES: &str = "/v1/mcp/local/choices";

#[derive(Default)]
pub struct Settings {
    catalog: Editor<LocalMcpCatalog>,
    choices: Editor<Vec<Choice>>,
    projects: BTreeMap<ProjectId, Editor<ProjectLocalMcps>>,
    remote: RemoteEditor,
    local_probe: LocalProbe,
    modal: Option<CatalogDialog>,
    add_remote: bool,
    new_local: Option<LocalMcp>,
    new_remote: Option<RemoteDraft>,
    edit_local: Option<(String, Revision, LocalMcp)>,
    local_drafts: BTreeMap<String, (Revision, LocalMcp)>,
    edit_remote: BTreeMap<String, RemoteDraft>,
    delete_remote: Option<(u64, String)>,
}

#[derive(Clone)]
enum CatalogDialog {
    Add,
    EditLocal,
    EditRemote,
    Delete {
        id: String,
        name: String,
        revision: Revision,
        remote: bool,
    },
}

#[derive(serde::Deserialize, Clone, PartialEq)]
struct Choice {
    id: String,
    name: String,
    #[serde(default)]
    remote: bool,
    #[serde(default)]
    revision: Option<Revision>,
}

struct Editor<T> {
    saved: Option<T>,
    draft: Option<T>,
    pending: Option<(u64, bool)>,
    load_failed: bool,
    dirty: bool,
    retry_at: Option<Instant>,
}

impl<T> Default for Editor<T> {
    fn default() -> Self {
        Self {
            saved: None,
            draft: None,
            pending: None,
            load_failed: false,
            dirty: false,
            retry_at: None,
        }
    }
}

impl<T: Clone + DeserializeOwned + PartialEq> Editor<T> {
    fn invalidate(&mut self) {
        self.dirty = self.saved.is_some() || self.pending.is_some();
        self.retry_at = None;
    }

    fn accept(&mut self, value: T, writing: bool) {
        // Keep the entire dirty draft, including its original revision. Rebasing
        // only its revision would let a stale GUI overwrite another device's save.
        if writing || self.draft.is_none() || self.draft == self.saved {
            self.draft = Some(value.clone());
        }
        self.saved = Some(value);
        self.retry_at = None;
        self.load_failed = false;
    }

    fn sync(&mut self, app: &mut App, path: &str) {
        // Initial loads and writes are handled by the visible editor. Background
        // reads continue even when the settings pane or MCP menu is closed.
        if self.saved.is_none() {
            return;
        }
        if let Some((id, false)) = self.pending {
            if let Some(result) = app.responses.remove(&id) {
                self.pending = None;
                if let Some(value) = result.ok().and_then(|v| serde_json::from_value(v).ok()) {
                    self.accept(value, false);
                } else {
                    self.dirty = true;
                    self.retry_at = Some(Instant::now() + Duration::from_secs(3));
                }
            }
        }
        if app.online && self.pending.is_none() && self.dirty {
            if let Some(at) = self.retry_at.filter(|at| *at > Instant::now()) {
                app.schedule_tick(at);
                return;
            }
            // Consume only events preceding this read. An event in flight
            // schedules one follow-up even if the response still looks current.
            self.dirty = false;
            self.pending = Some((ephemeral(app, "GET", path.into(), Value::Null), false));
        }
    }

    /// Returns true only for a confirmed save.
    fn refresh(&mut self, ui: &mut egui::Ui, app: &mut App, path: &str) -> bool {
        let mut saved = false;
        if let Some((id, writing)) = self.pending {
            if let Some(result) = app.responses.remove(&id) {
                self.pending = None;
                match result
                    .ok()
                    .and_then(|value| serde_json::from_value::<T>(value).ok())
                {
                    Some(value) => {
                        self.accept(value, writing);
                        if writing {
                            app.notice_success(crate::tr!("MCP-Einstellungen gespeichert."));
                            saved = true;
                        }
                    }
                    None => {
                        self.load_failed = !writing;
                        app.notice_error(if writing {
                            crate::tr!("MCP-Einstellungen konnten nicht gespeichert werden. Der Entwurf bleibt erhalten.")
                        } else {
                            crate::tr!("MCP-Einstellungen konnten nicht geladen werden.")
                        });
                    }
                }
            }
        }
        if self.saved.is_none() && self.pending.is_none() {
            if self.load_failed {
                if design::button(
                    ui,
                    egui::Button::new(crate::tr!("Erneut laden")),
                    design::offline(app.online),
                )
                .clicked()
                {
                    self.load_failed = false;
                }
            } else if app.online {
                self.pending = Some((ephemeral(app, "GET", path.into(), Value::Null), false));
            }
        }
        if self.saved.is_none() && self.pending.is_some() {
            crate::skeleton::show(ui, crate::skeleton::Kind::Form);
        }
        saved
    }

    fn save(&mut self, app: &mut App, path: &str, value: Value) {
        self.pending = Some((ephemeral(app, "PUT", path.into(), value), true));
    }
}

impl Settings {
    pub(crate) fn changed(&mut self, event: Option<&factory_protocol::FactoryEvent>) {
        match event.map(|e| e.kind.as_str()) {
            None => {
                self.catalog.invalidate();
                self.choices.invalidate();
                self.remote.entries.invalidate();
                for editor in self.projects.values_mut() {
                    editor.invalidate();
                }
            }
            Some("project.mcp.local") => {
                if let Some(id) = event.and_then(|e| e.aggregate_id.parse::<ProjectId>().ok()) {
                    if let Some(editor) = self.projects.get_mut(&id) {
                        editor.invalidate();
                    }
                }
            }
            Some("mcp.catalog") => {
                self.catalog.invalidate();
                self.choices.invalidate();
            }
            Some("mcp.remote" | "mcp.remote.removed") => {
                self.remote.entries.invalidate();
                self.choices.invalidate();
            }
            _ => {}
        }
    }
}

pub(crate) fn tick(app: &mut App) {
    let mut state = std::mem::take(&mut app.mcp_settings);
    state.catalog.sync(app, CATALOG);
    state.choices.sync(app, CHOICES);
    state.remote.entries.sync(app, REMOTE);
    for (project, editor) in &mut state.projects {
        editor.sync(app, &format!("/v1/projects/{project}/mcp/local"));
    }
    app.mcp_settings = state;
}

pub(crate) fn reconcile_selection(
    app: &App,
    project: ProjectId,
    selected: &mut Option<Vec<String>>,
) {
    if let (Some(grants), Some(selected)) = (
        app.mcp_settings
            .projects
            .get(&project)
            .and_then(|e| e.saved.as_ref()),
        selected,
    ) {
        selected.retain(|id| grants.optional.contains(id) && !grants.required.contains(id));
    }
}

pub(crate) fn receive_project(app: &mut App, project: ProjectId, grants: ProjectLocalMcps) {
    let editor = app.mcp_settings.projects.entry(project).or_default();
    // Supersede an older read before applying the pre-submit response.
    if editor.pending.is_some_and(|(_, writing)| !writing) {
        editor.pending = None;
    }
    editor.accept(grants, false);
}

#[derive(Default)]
struct LocalProbe {
    runner: Option<RunnerId>,
    target: String,
    request: Option<u64>,
    job: Option<RequestId>,
    next: Option<Instant>,
    result: Option<LocalMcpProbeStatus>,
}

mod oauth_loopback;

const REMOTE: &str = "/v1/mcp/remote";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConnectionStatus {
    Unchecked,
    Connected,
    Disconnected,
}

impl ConnectionStatus {
    fn label(self, ui: &mut egui::Ui) {
        let (text, color) = match self {
            Self::Connected => (crate::tr!("Verbunden"), crate::app::GREEN),
            Self::Disconnected => (crate::tr!("Nicht verbunden"), crate::app::RED),
            Self::Unchecked => (crate::tr!("Nicht geprüft"), crate::app::MUTED),
        };
        ui.colored_label(color, text);
    }
}

#[derive(Default)]
struct RemoteConnections {
    results: BTreeMap<String, (Revision, ConnectionStatus, Instant)>,
    pending: BTreeMap<u64, factory_core::RemoteMcpRef>,
}

#[derive(Default)]
struct RemoteEditor {
    entries: Editor<Vec<RemoteMcp>>,
    connections: RemoteConnections,
    draft: Option<RemoteDraft>,
    save: Option<u64>,
    test: Option<u64>,
    status: Option<bool>,
    verified_attempt: Option<String>,
    oauth_start: Option<u64>,
    oauth_listener: Option<std::net::TcpListener>,
    oauth_wait: Option<OAuthWait>,
    discovery: Option<(u64, String, String)>,
}

struct OAuthWait {
    attempt: String,
    until: Instant,
    poll_at: Instant,
    request: Option<u64>,
    loopback: Option<tokio::sync::oneshot::Receiver<oauth_loopback::Callback>>,
}

struct RemoteDraft {
    id: String,
    revision: factory_core::Revision,
    name: String,
    url: String,
    auth: RemoteMcpAuth,
    has_key: bool,
    key: String,
    auth_view: AuthView,
    manual_chosen: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AuthView {
    Unchecked,
    Open,
    OAuth,
    Manual,
    Saved,
}

#[cfg(test)]
#[path = "../tests/unit/mcp_settings/runner_paths.rs"]
mod runner_path_tests;
#[cfg(test)]
#[path = "../tests/unit/mcp_settings/tests.rs"]
mod tests;

#[path = "mcp_settings/catalog.rs"]
mod catalog;
#[path = "mcp_settings/local_probes.rs"]
mod local_probes;
#[path = "mcp_settings/project_grants.rs"]
mod project_grants;
#[path = "mcp_settings/remote_connections.rs"]
mod remote_connections;
use catalog::dropdown;
use catalog::new_mcp_id;
pub(crate) use catalog::settings_modal;
pub use catalog::show_catalog;
use local_probes::entry_fields;
#[cfg(test)]
use local_probes::runner_membership;
#[cfg(test)]
use local_probes::set_runner_enabled;
pub(crate) use project_grants::confirm_project_save;
pub(crate) use project_grants::discard_project_draft;
pub(crate) use project_grants::intent_names;
pub(crate) use project_grants::project_draft;
pub(crate) use project_grants::show_project;
pub use project_grants::task_choices;
