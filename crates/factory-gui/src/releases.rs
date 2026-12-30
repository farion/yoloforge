mod dialogs;
mod live;
pub(crate) use live::changed;
#[cfg(test)]
use dialogs::{show_output,fields,compact_dialog};
pub(crate) use dialogs::show_dialog;
use crate::{
    app::{App, BLUE, GREEN, MUTED, RED, ToastKind},
    design,
    model::{Page, server_supports, timestamp},
};
use factory_core::{ProjectId, RequestId, RunnerId};
use factory_protocol::releases::*;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};
#[cfg(test)]
#[path = "../tests/unit/releases/list_loading_tests.rs"]
mod list_loading_tests;

#[derive(Default)]
pub(crate) struct State {
    pub overviews: BTreeMap<ProjectId, Overview>,
    history_pages: BTreeMap<ProjectId, Overview>,
    history_cursors: BTreeMap<ProjectId, RequestId>,
    details: BTreeMap<(ProjectId, RequestId), Detail>,
    output: Option<(ProjectId, RequestId)>,
    drafts: BTreeMap<ProjectId, Draft>,
    modal: Option<ProjectId>,
    opening_from_direct: Option<(factory_core::CommandId, ProjectId)>,
    direct_context: Option<String>,
    cancelling: Option<(ProjectId, RequestId)>,
    next: Option<(ProjectId, bool, Instant)>,
    opened_list: Option<ProjectId>,
    pending: BTreeMap<u64, Operation>,
    errors: BTreeSet<Operation>,
    live: BTreeMap<RequestId, Release>,
}

fn busy_reason(overview: &Overview) -> Option<&'static str> {
    overview.busy.then(|| {
        if overview.history.iter().any(|r| r.status == Status::Running) {
            crate::tr!("Ein anderer Release reserviert Tags und Veröffentlichung. Nach seinem Abschluss wird der Release-Start automatisch freigegeben.")
        } else {
            crate::tr!("Das Projekt ist pausiert. Projekt fortsetzen, um ein Release zu starten.")
        }
    })
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/releases/support/release_admission_reason_tracks_publication_and_automatically_clears.rs"));

pub(crate) fn is_running(app: &App, project: ProjectId) -> bool {
    app.releases.live.values().any(|run| run.project == project && run.status == Status::Running
        && app.releases.overviews.get(&project).is_none_or(|o|
            !o.history.iter().any(|r| r.id == run.id && r.status != Status::Running)))
    || app.releases.overviews.get(&project).is_some_and(|overview| {
        overview.history.iter().any(|release| release.status == Status::Running)
    })
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Operation {
    Overview(ProjectId),
    History(ProjectId, RequestId),
    Detail(ProjectId, RequestId),
    FixChat(ProjectId, RequestId),
}

fn start_path(project: ProjectId) -> String { format!("/v1/projects/{project}/releases") }

fn pending_write(app: &App, method: &str, path: &str) -> bool {
    app.settings.pending.iter().any(|r| r.server == app.server && r.method == method && r.path == path)
}

#[derive(Clone)]
struct Draft {
    definition: Definition,
    runner: Option<RunnerId>,
    input: Values,
    numbers: BTreeMap<String, String>,
    context: Option<String>,
}

impl Draft {
    fn refresh(&mut self, definition: Definition) {
        if self.definition == definition { return; }
        let mut next = Self::new(definition);
        for field in &next.definition.manifest.attributes {
            let previous = self.definition.manifest.attributes.iter()
                .find(|old| old.key == field.key && old.kind == field.kind);
            if previous.is_none() { continue; }
            if let Some(value) = self.input.get(&field.key) {
                if field.kind != AttributeKind::Choice
                    || value.as_str().is_some_and(|v| field.options.iter().any(|o| o == v)) {
                    next.input.insert(field.key.clone(), value.clone());
                }
            }
            if let Some(value) = self.numbers.get(&field.key) {
                next.numbers.insert(field.key.clone(), value.clone());
            }
        }
        if next.definition.manifest.runner_selection { next.runner = self.runner; }
        next.context.clone_from(&self.context);
        *self = next;
    }

    fn new(definition: Definition) -> Self {
        let mut draft = Self {
            definition,
            runner: None,
            input: Values::new(),
            numbers: BTreeMap::new(),
            context: None,
        };
        for a in &draft.definition.manifest.attributes {
            let value = a.default.clone().unwrap_or_else(|| match a.kind {
                AttributeKind::Checkbox => json!(false),
                AttributeKind::Text => json!(""),
                _ => Value::Null,
            });
            if a.kind == AttributeKind::Number {
                draft.numbers.insert(
                    a.key.clone(),
                    if value.is_null() {
                        String::new()
                    } else {
                        value.to_string()
                    },
                );
            } else {
                draft.input.insert(a.key.clone(), value);
            }
        }
        draft
    }

    fn values(&self) -> Result<Values, &'static str> {
        let mut values = self.input.clone();
        for (key, field) in &self.numbers {
            let text = field.trim();
            let value = if text.is_empty() {
                Value::Null
            } else {
                serde_json::from_str::<Value>(text).ok().filter(Value::is_number)
                    .ok_or(crate::tr!("Mindestens ein Zahlenfeld enthält keine gültige Zahl."))?
            };
            values.insert(key.clone(), value);
        }
        self.definition.manifest.values(values.clone())
            .map_err(|_| crate::tr!("Ein Pflichtwert fehlt oder entspricht nicht der Release-Konfiguration."))?;
        Ok(values)
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/releases/support/release_form_refresh_retains_typed_inputs_and_runner_across_versions.rs"));

fn allowed(app: &App) -> bool {
    blocked(app).is_none()
}

pub(crate) fn blocked(app: &App) -> Option<&'static str> {
    design::offline(app.online).or(design::incompatible(!app.snapshot.as_ref()
        .is_some_and(|s| server_supports(s, CAPABILITY))))
}

pub(crate) fn open_new_from_direct(app: &mut App, direct: &factory_protocol::directs::Direct) {
    open_context_from_direct(app, direct, "");
}

pub(crate) fn open_context_from_direct(app: &mut App, direct: &factory_protocol::directs::Direct, context: &str) {
    if !allowed(app) || !crate::directs::accepts_actions(direct) { return; }
    let project = direct.project_id;
    app.releases.opening_from_direct = Some((direct.id, project));
    app.releases.direct_context = Some(context.to_owned());
    request(app, Operation::Overview(project), "GET", start_path(project), Value::Null);
}

fn open_new(app: &mut App, project: ProjectId, definition: Definition) {
    let draft = app.releases.drafts.entry(project).or_insert_with(|| Draft::new(definition.clone()));
    draft.refresh(definition);
    app.releases.modal = Some(project);
    app.releases.next = None;
}

fn request(app: &mut App, op: Operation, method: &str, path: String, body: Value) {
    if !allowed(app) || app.releases.pending.values().any(|entry| *entry == op) {
        return;
    }
    let id = app.next_request;
    app.next_request += 1;
    app.releases.pending.insert(id, op);
    app.backend.request(id, method.into(), path, body);
}

fn open_release_project(app: &App) -> Option<ProjectId> {
    app.settings.project.filter(|_| app.page() == Page::Releases && app.active_tab == 0)
}

fn foreground_project(app: &App) -> Option<ProjectId> {
    let active_agent = app
        .active_tab
        .checked_sub(1)
        .and_then(|i| app.tabs.get(i))
        .and_then(|tab| {
            app.snapshot
                .as_ref()?
                .directs
                .iter()
                .find(|d| Some(d.id) == tab.direct_id && d.release_agent)
        })
        .map(|d| d.project_id);
    let deleting = match &app.dialog {
        Some(crate::dialogs::Dialog::Form(form)) => form.deleting_project(),
        _ => None,
    };
    app.releases.modal.or_else(|| open_release_project(app)).or(deleting).or(active_agent)
}

pub(crate) fn poll(app: &mut App) {
    if !allowed(app) {
        return;
    }
    // Opening the list is a user navigation event, not a periodic refresh.
    // Neither sidebar selection, native events nor running releases fetch it.
    let opened = open_release_project(app);
    if app.releases.opened_list != opened {
        app.releases.opened_list = opened;
        if let Some(project) = opened {
            request(app, Operation::Overview(project), "GET", start_path(project), Value::Null);
        }
    }
    // Only the explicitly opened live output still follows a running release.
    let Some((project, id)) = app.releases.output else { return; };
    if foreground_project(app) != Some(project) { return; }
    let now = Instant::now();
    if app.releases.next.is_some_and(|(last_project, was_foreground, next)| {
        last_project == project && was_foreground && now < next
    }) {
        return;
    }
    app.releases.next = Some((project, true, now + Duration::from_secs(1)));
            let needs_read = app
                .releases
                .details
                .get(&(project, id))
                .is_none_or(|d| d.release.status == Status::Running);
            if needs_read {
                request(
                    app,
                    Operation::Detail(project, id),
                    "GET",
                    detail_path(project, id),
                    Value::Null,
                );
            }
}

pub(crate) fn refresh_engineer_timeline(app: &mut App) {
    app.releases.next = None;
}

pub(crate) fn open(app: &mut App, project: ProjectId, id: RequestId) {
    app.set_project(Some(project));
    app.set_page(Page::Releases);
    app.releases.output = Some((project, id));
    app.releases.next = None;
}

fn detail_path(project: ProjectId, id: RequestId) -> String {
    format!("/v1/projects/{project}/releases/{id}")
}

fn fix_chat(app: &mut App, project: ProjectId, id: RequestId) {
    request(app, Operation::FixChat(project, id), "GET", detail_path(project, id), Value::Null);
}

fn fix_prompt(detail: &Detail) -> String {
    crate::tr!("{}\n\nRelease: {}\nRelease-ID: {}\n\nRelease-Log:\n{}",
        crate::tr!("Behebe die Ursache dieses fehlgeschlagenen Releases und ergänze passende Regressionstests. Kein Release, Deployment, Push oder Ändern von Tags."),
        release_title(&detail.release), detail.release.id, detail.log)
}

pub(crate) fn response(
    app: &mut App,
    id: u64,
    result: &Result<Value, crate::backend::Failure>,
) -> bool {
    let Some(op) = app.releases.pending.remove(&id) else {
        return false;
    };
    let (project, message, received) = match op {
        Operation::FixChat(project, release) => {
            match decode::<Detail>(result) {
                Some(detail) if detail.release.status == Status::Failed
                    && detail.release.id == release && detail.release.project == project => {
                    crate::directs::create_with_prompt(app, project, fix_prompt(&detail));
                }
                _ => app.project_notice(ToastKind::Error, Some(project),
                    crate::tr!("Release-Log konnte nicht geladen werden.")),
            }
            return true;
        }
        Operation::History(project,before) => {
            if app.releases.history_cursors.get(&project)!=Some(&before) {return true;}
            match result.as_ref().map_err(|error|error.message.clone())
                .and_then(|value|serde_json::from_value::<Overview>(value.clone()).map_err(|error|error.to_string())) {
                Ok(mut page)=>{
                    live::reconcile(app, project, &mut page, false);
                    app.releases.history_pages.insert(project,page);
                },
                Err(error)=>app.notice_error(error),
            }
            return true;
        },
        Operation::Overview(project) => {
            // Explicit list/form reads also update cached navigation metadata.
            let overview = result.as_ref()
                .map_err(|error| error.message.clone())
                .and_then(|value| serde_json::from_value(value.clone()).map_err(|error| error.to_string()));
            match overview {
                Ok(mut overview) => {
                    live::reconcile(app, project, &mut overview, true);
                    app.releases.overviews.insert(project, overview);
                    app.releases.errors.remove(&op);
                }
                Err(error) if app.releases.errors.insert(op) => {
                    app.action_errors.push((crate::overview::now_ms(), format!("Release overview: {error}")));
                    if app.action_errors.len() > 50 { app.action_errors.remove(0); }
                }
                Err(_) => {}
            }
            if let Some((direct, owner)) = app.releases.opening_from_direct.filter(|(_, owner)| *owner == project) {
                app.releases.opening_from_direct = None;
                let context = app.releases.direct_context.take().unwrap_or_default();
                if app.dialog.is_none() && app.active_tab.checked_sub(1).and_then(|i| app.tabs.get(i)).and_then(|tab| tab.direct_id) == Some(direct) {
                    let overview = app.releases.overviews.get(&owner);
                    let issue = blocked(app).or(overview_error(app, owner)).or_else(|| {
                        overview.and_then(busy_reason)
                    });
                    let definition = overview.and_then(|o| preferred(app, owner, &o.runners)).cloned();
                    match (issue, definition) {
                        (None, Some(definition)) => {
                            let tags = overview.into_iter().flat_map(|o| &o.history)
                                .filter_map(|r| r.display_tag().map(str::to_owned)).collect::<Vec<_>>();
                            let values = context_values(&context, &definition.manifest, &tags);
                            open_new(app, owner, definition);
                            if let Some(draft) = app.releases.drafts.get_mut(&owner) {
                                if !context.is_empty() && draft.context.as_ref() != Some(&context) {
                                    draft.input.extend(values);
                                    draft.context = Some(context);
                                }
                            }
                        },
                        (issue, _) => app.project_notice(ToastKind::Error, Some(owner), issue.unwrap_or(
                            crate::tr!("Kein erreichbarer Runner meldet eine gültige Release-Konfiguration."))),
                    }
                }
            }
            return true;
        }
        Operation::Detail(project, release) => (
            project,
            crate::tr!("Release-Log konnte nicht geladen werden."),
            decode(result)
                .map(|detail: Detail| {
                    live::observe(app, detail.release.clone());
                    app.releases.details.insert((project, release), detail);
                })
                .is_some(),
        ),
    };
    if received {
        app.releases.errors.remove(&op);
    } else {
        let is_poll = matches!(op, Operation::Detail(..));
        if !is_poll || app.releases.errors.insert(op) {
            if let Err(error) = result {
                app.action_errors.push((crate::overview::now_ms(), error.message.clone()));
            }
            app.project_notice(ToastKind::Error, Some(project), message);
        }
    }
    true
}

pub(crate) fn write_response(app: &mut App, id: u64, result: &mut Result<Value, crate::backend::Failure>) {
    let Some(request) = app.settings.pending.iter().find(|r| r.id == id && r.server == app.server) else { return; };
    let Some((project, tail)) = request.path.strip_prefix("/v1/projects/").and_then(|p| p.split_once('/')) else { return; };
    let Ok(project) = project.parse::<ProjectId>() else { return; };
    let is_start = request.method == "POST" && tail == "releases";
    let is_cancel = request.method == "DELETE" && tail.strip_prefix("releases/").is_some_and(|id| id.parse::<RequestId>().is_ok());
    if !is_start && !is_cancel { return; }
    app.releases.next = None;
    if is_start && result.is_ok() {
        if let Some(run) = decode::<Release>(result).filter(|run| run.project == project
            && json!(run.id) == request.body["request_id"])
        {
                let status = run.status;
                if open_release_project(app) == Some(project) {
                    app.releases.output = Some((project, run.id));
                }
                if let Some(overview) = app.releases.overviews.get_mut(&project) {
                    overview.history.retain(|r| r.id != run.id);
                    overview.history.insert(0, run);
                    overview.busy |= status == Status::Running;
                }
                app.releases.drafts.remove(&project);
                if app.releases.modal == Some(project) {
                    app.releases.modal = None;
                }
                app.releases.next = None;
                app.project_notice(
                    ToastKind::Info,
                    Some(project),
                    if status == Status::Running { crate::tr!("Release-Auftrag angenommen.") } else { pill(status, false).0 },
                );
                return;
        }
        *result = Err(crate::backend::Failure { message: "Invalid release receipt".into(), uncertain: true });
    }
    if let Err(error) = result {
        app.action_errors.push((crate::overview::now_ms(), error.message.clone()));
        if !error.uncertain {
            let message = if is_cancel {
                crate::tr!("Release-Abbruch abgelehnt. Lade den Release-Stand neu.")
            } else {
                &error.message
            };
            app.project_notice(ToastKind::Error, Some(project), message);
        }
    }
}

fn decode<T: serde::de::DeserializeOwned>(
    result: &Result<Value, crate::backend::Failure>,
) -> Option<T> {
    serde_json::from_value(result.as_ref().ok()?.clone()).ok()
}

pub(crate) fn pill(status: Status, cancel_requested: bool) -> (&'static str, egui::Color32) {
    match status {
        Status::Running if cancel_requested => (crate::tr!("Wird abgebrochen …"), BLUE),
        Status::Running => (crate::tr!("In Ausführung"), BLUE),
        Status::Succeeded => (crate::tr!("Abgeschlossen"), GREEN),
        Status::Failed => (crate::tr!("Fehlgeschlagen"), RED),
        Status::Cancelled => (crate::tr!("Abgebrochen"), MUTED),
    }
}

fn configuration(r: &AvailableRunner) -> Option<&Definition> {
    if let Configuration::Ready(def) = &r.configuration {
        Some(def)
    } else {
        None
    }
}

fn preferred<'a>(
    app: &App,
    project: ProjectId,
    runners: &'a [AvailableRunner],
) -> Option<&'a Definition> {
    let p = app
        .snapshot
        .as_ref()?
        .projects
        .iter()
        .find(|p| p.id == project)?;
    runners.iter().filter_map(|r| Some((r.id, configuration(r)?))).min_by_key(|(id, _)| (
        p.setup.as_ref().is_none_or(|s| s.runner_id != *id), *id,
    )).map(|(_, def)| def)
}

pub(crate) fn engineer_steps(app:&App,project:ProjectId) -> Vec<crate::project_merger_view::TimelineStep> {
    use crate::project_merger_view::TimelineStep;
    let Some(overview)=app.releases.overviews.get(&project) else {return Vec::new();};
    let handoffs=|| overview.handoffs.iter().filter(|event|event.belongs_to_engineer());
    handoffs().cloned().map(TimelineStep::Handoff)
        .chain(overview.history.iter().filter(|run|handoffs().any(|event|event.release==Some(run.id)))
            .cloned().map(TimelineStep::Release)).collect()
}

pub(crate) fn output_in_session(app:&mut App,project:ProjectId,id:RequestId) {
    app.releases.output=Some((project,id));
    app.releases.next=None;
}

fn overview_error(app: &App, project: ProjectId) -> Option<&'static str> {
    (allowed(app) && app.releases.errors.contains(&Operation::Overview(project))).then(|| {
        crate::tr!("Release-Übersicht konnte nicht geladen werden. Öffne Releases erneut.")
    })
}

pub(crate) fn new_release_button(ui: &mut egui::Ui, app: &mut App) {
    let Some(project) = app.settings.project else {
        return;
    };
    let unavailable = blocked(app);
    let overview = app.releases.overviews.get(&project);
    let def = overview
        .and_then(|o| preferred(app, project, &o.runners))
        .cloned();
    let refresh_error = overview_error(app, project);
    let start_blocked = unavailable.or(refresh_error).or_else(|| match overview {
        None => Some(crate::tr!("Die Release-Konfiguration liegt noch nicht vor.")),
        Some(o) if o.busy => busy_reason(o),
        Some(_) if def.is_none() => Some(crate::tr!(
            "Kein erreichbarer Runner meldet eine gültige Release-Konfiguration."
        )),
        Some(_) => None,
    });
    let button = design::icon_button(
        ui, egui_phosphor::regular::PLUS, crate::tr!("Neues Release"), start_blocked,
    );
    if let Some(definition) = def.filter(|_| button.clicked()) {
        open_new(app, project, definition);
    }
}

pub(crate) fn show(ui: &mut egui::Ui, app: &mut App) {
    let Some(project) = app.settings.project else {
        return;
    };
    if let Some(message) = overview_error(app, project) {
        ui.colored_label(RED, message);
    }
    let Some(o) = app.releases.history_pages.get(&project).or_else(||app.releases.overviews.get(&project)) else {
        if allowed(app) && overview_error(app, project).is_none() {
            crate::skeleton::show(ui, crate::skeleton::Kind::Rows);
        }
        return;
    };
    if o.history.is_empty() {
        design::list_empty_state_with_hint(ui, Page::Releases.icon(), crate::tr!("Noch keine Releases."),
            Some(crate::tr!("Bitte einen Chat, einen Release-Ablauf zu erstellen.")));
        return;
    }
    let mut picked = None;
    let mut fix = None;
    let fix_blocked = blocked(app).or_else(|| app.snapshot.as_ref()
        .and_then(|s| crate::directs::create_blocked(app, s)))
        .or(design::pending(app.releases.pending.values().any(|op| matches!(op, Operation::FixChat(..)))));
    let next=o.next_before;
    let historical=app.releases.history_pages.contains_key(&project);
    let (latest, older) = egui::ScrollArea::vertical()
        .id_salt(("release-list", project))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for release in &o.history {
                let title = release_title(release);
                let (status, color) = pill(release.status, release.cancel_requested);
                let card = ui.push_id(release.id, |ui| {
                    design::intent_list_card(ui, color.gamma_multiply(0.8), true, |ui| {
                        design::intent_list_header(ui, title, None,
                            (release.status == Status::Failed).then_some(design::ICON_BUTTON_SIZE),
                            |ui, width| design::IntentCardPill::status(ui, "", status, color, None, width),
                            |ui| {
                                if design::icon_button(ui, egui_phosphor::regular::ROBOT,
                                    crate::tr!("Release im Chat reparieren"), fix_blocked).clicked() {
                                    fix = Some(release.id);
                                }
                            });
                        design::intent_list_metadata(ui, timestamp(release.started_unix_ms));
                        if let Some(duration) = duration_label(release) {
                            design::intent_list_metadata(ui, duration);
                        }
                    })
                }).inner;
                if card.clicked() && fix.is_none() {
                    picked = Some(release.id);
                }
            }
            let latest = historical && ui.link(crate::tr!("Neueste Releases")).clicked();
            let older = next.filter(|_| ui.link(crate::tr!("Ältere Releases")).clicked());
            (latest, older)
        }).inner;
    if latest {
        app.releases.history_pages.remove(&project);
        app.releases.history_cursors.remove(&project);
        request(app, Operation::Overview(project), "GET", start_path(project), Value::Null);
    }
    if let Some(before) = older {
        app.releases.history_cursors.insert(project,before);
        request(app,Operation::History(project,before),"GET",format!("{}?before={before}",start_path(project)),Value::Null);
    }
    if let Some(id) = picked {
        app.releases.output = Some((project, id));
        app.releases.next = None;
    }
    if let Some(id) = fix {
        fix_chat(app, project, id);
    }
}

fn release_title(run: &Release) -> &str {
    run.display_tag().unwrap_or_else(|| {
        if run.status == Status::Running {
            crate::tr!("Tag wird noch automatisch gesetzt …")
        } else {
            crate::tr!("Kein Tag gesetzt")
        }
    })
}

fn duration_label(run: &Release) -> Option<String> {
    run.duration_text().map(|duration| crate::tr!("Dauer: {}", duration))
}

#[cfg(test)]
#[path = "../tests/unit/releases/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/unit/releases/detail_tests.rs"]
mod detail_tests;
