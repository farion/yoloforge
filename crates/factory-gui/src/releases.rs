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
    cancelling: Option<(ProjectId, RequestId)>,
    next: Option<(ProjectId, bool, Instant)>,
    pending: BTreeMap<u64, Operation>,
    errors: BTreeSet<Operation>,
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

#[test]
fn release_admission_reason_tracks_publication_and_automatically_clears() {
    let mut overview = Overview {
        next_before: None,
        runners: vec![], history: vec![], busy: false, validations: vec![], handoffs: vec![],
    };
    assert_eq!(busy_reason(&overview), None);
    overview.busy = true;
    assert_eq!(busy_reason(&overview), Some(crate::tr!("Das Projekt ist pausiert. Projekt fortsetzen, um ein Release zu starten.")));
    overview.history.push(Release {
        id: RequestId::new(), project: ProjectId::new(), runner: RunnerId::new(),
        status: Status::Running, cancel_requested: false, started_unix_ms: 0, finished_unix_ms: None,
        script: String::new(), checkout_commit: Some("a".repeat(40)),
        checkout_dirty: None, tag: None, attributes: Values::new(),
    });
    assert_eq!(busy_reason(&overview), Some(crate::tr!("Ein anderer Release reserviert Tags und Veröffentlichung. Nach seinem Abschluss wird der Release-Start automatisch freigegeben.")));
    overview.history[0].status = Status::Succeeded;
    overview.busy = false;
    assert_eq!(busy_reason(&overview), None);
}

pub(crate) fn is_running(app: &App, project: ProjectId) -> bool {
    app.releases.overviews.get(&project).is_some_and(|overview| {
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
        *self = next;
    }

    fn new(definition: Definition) -> Self {
        let mut draft = Self {
            definition,
            runner: None,
            input: Values::new(),
            numbers: BTreeMap::new(),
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

#[test]
fn release_form_refresh_retains_typed_inputs_and_runner_across_versions() {
    let field = |key: &str, kind| Attribute {
        key: key.into(), label: key.into(), kind, required: false,
        default: None, options: vec![],
    };
    let definition = Definition { script: "a".repeat(40), manifest_blob: None,
        manifest: Manifest { runner_selection: true,
            attributes: vec![field("TEXT", AttributeKind::Text), field("NUMBER", AttributeKind::Number)],
            ..Default::default() } };
    let mut draft = Draft::new(definition.clone());
    draft.input.insert("TEXT".into(), json!("keep"));
    draft.numbers.insert("NUMBER".into(), "1e".into());
    draft.runner = Some(RunnerId::new());
    let runner = draft.runner;
    let mut next = definition;
    next.script = "b".repeat(40);
    next.manifest_blob = Some("c".repeat(40));
    next.manifest.attributes.push(field("NEW", AttributeKind::Text));
    draft.refresh(next.clone());
    assert_eq!(draft.definition, next);
    assert_eq!(draft.input["TEXT"], json!("keep"));
    assert_eq!(draft.numbers["NUMBER"], "1e", "even unfinished numeric edits survive");
    assert_eq!(draft.runner, runner);
    next.manifest.attributes[0].kind = AttributeKind::Checkbox;
    next.manifest.attributes.retain(|a| a.key != "NUMBER");
    draft.refresh(next);
    assert_eq!(draft.input["TEXT"], json!(false), "incompatible types get their new defaults");
    assert!(!draft.numbers.contains_key("NUMBER"));
}

fn allowed(app: &App) -> bool {
    blocked(app).is_none()
}

pub(crate) fn blocked(app: &App) -> Option<&'static str> {
    design::offline(app.online).or(design::incompatible(!app.snapshot.as_ref()
        .is_some_and(|s| server_supports(s, CAPABILITY))))
}

pub(crate) fn open_new_from_direct(app: &mut App, direct: &factory_protocol::directs::Direct) {
    if !allowed(app) || !crate::directs::accepts_actions(direct) { return; }
    let project = direct.project_id;
    app.releases.opening_from_direct = Some((direct.id, project));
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
    let foreground = foreground_project(app);
    let sidebar = app.settings.project.filter(|_| app.active_tab == 0);
    let Some(project) = foreground.or(sidebar) else {
        return;
    };
    let foreground = foreground.is_some();
    let now = Instant::now();
    if app.releases.next.is_some_and(|(last_project, was_foreground, next)| {
        last_project == project && was_foreground == foreground && now < next
    }) {
        return;
    }
    // Refresh quickly while a release is visible or running, without fetching idle history every second.
    let seconds = if foreground || is_running(app, project) { 1 } else { 5 };
    app.releases.next = Some((project, foreground, now + Duration::from_secs(seconds)));
    request(
        app,
        Operation::Overview(project),
        "GET",
        format!("/v1/projects/{project}/releases"),
        Value::Null,
    );
    if let Some((owner, id)) = app.releases.output {
        if owner == project && foreground_project(app) == Some(project) {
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
                Ok(page)=>{app.releases.history_pages.insert(project,page);},
                Err(error)=>app.notice_error(error),
            }
            return true;
        },
        Operation::Overview(project) => {
            // This read also feeds the sidebar and Engineer timeline. Report failures in
            // the Releases view, not as notifications from background polling.
            let overview = result.as_ref()
                .map_err(|error| error.message.clone())
                .and_then(|value| serde_json::from_value(value.clone()).map_err(|error| error.to_string()));
            match overview {
                Ok(overview) => {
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
                if app.dialog.is_none() && app.active_tab.checked_sub(1).and_then(|i| app.tabs.get(i)).and_then(|tab| tab.direct_id) == Some(direct) {
                    let overview = app.releases.overviews.get(&owner);
                    let issue = blocked(app).or(overview_error(app, owner)).or_else(|| {
                        overview.and_then(busy_reason)
                    });
                    let definition = overview.and_then(|o| preferred(app, owner, &o.runners)).cloned();
                    match (issue, definition) {
                        (None, Some(definition)) => open_new(app, owner, definition),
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
                .map(|detail| {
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
        crate::tr!("Release-Übersicht konnte nicht aktualisiert werden. Die App versucht es erneut.")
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
    egui::ScrollArea::vertical()
        .id_salt(("release-list", project))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for release in &o.history {
                let title = release_title(release);
                let (status, color) = pill(release.status, release.cancel_requested);
                let card = ui.push_id(release.id, |ui| {
                    design::intent_list_card(ui, color.gamma_multiply(0.8), true, |ui| {
                        design::intent_list_header(ui, title, None, release.status == Status::Failed,
                            |ui, width| design::IntentCardPill::status(ui, "", status, color, None, width),
                            |ui| {
                                if design::intent_card_pill_action(ui, egui_phosphor::regular::CHAT_CIRCLE,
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
        });
    if historical && ui.button(crate::tr!("Neueste Releases")).clicked() {
        app.releases.history_pages.remove(&project);
        app.releases.history_cursors.remove(&project);
    }
    if let Some(before)=next {
        if ui.button(crate::tr!("Ältere Releases")).clicked() {
            app.releases.history_cursors.insert(project,before);
            request(app,Operation::History(project,before),"GET",format!("{}?before={before}",start_path(project)),Value::Null);
        }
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

fn show_output(ctx: &egui::Context, app: &mut App, project: ProjectId, id: RequestId) {
    let outer = ctx.content_rect().shrink(design::DIALOG_OUTER_GAP);
    let outer = egui::Rect::from_center_size(
        outer.center(), egui::vec2(outer.width().min(1100.0), outer.height()),
    );
    let frame = egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING);
    let size = (outer.size() - frame.total_margin().sum()).max(egui::Vec2::ZERO);
    let unavailable = blocked(app);
    let stopping = design::pending(pending_write(app, "DELETE", &detail_path(project, id)));
    let detail = app.releases.details.get(&(project, id));
    let run = detail.map(|d| &d.release).or_else(|| {
        app.releases.overviews.get(&project)?.history.iter().find(|r| r.id == id)
    });
    let mut cancel = false;
    let modal_id = egui::Id::new(("release-output", project, id));
    let modal = egui::Modal::new(modal_id)
        .area(egui::Modal::default_area(modal_id)
            .anchor(egui::Align2::LEFT_TOP, egui::Vec2::ZERO)
            .constrain_to(outer).default_size(outer.size()).fade_in(false))
        .frame(frame)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("output").max_rect(rect));
            let title = run.and_then(Release::display_tag).unwrap_or(crate::tr!("Release-Log"));
            let close = design::dialog_header(&mut ui, title).clicked();
            if let Some(run) = run {
                let runner = app
                    .snapshot
                    .as_ref()
                    .and_then(|s| s.runners.iter().find(|r| r.id == run.runner))
                    .map_or_else(|| run.runner.to_string(), |r| r.name.clone());
                ui.horizontal_wrapped(|ui| {
                    let (status, color) = pill(run.status, run.cancel_requested);
                    crate::app::status_badge(ui, status, color);
                    ui.label(runner);
                    if let Some(duration) = duration_label(run) { ui.label(duration); }
                    if run.status == Status::Running && !run.cancel_requested {
                        cancel = design::button(
                            ui,
                            egui::Button::new(crate::tr!("Release abbrechen …")),
                            unavailable.or(stopping),
                        ).clicked();
                    }
                });
            }
            ui.separator();
            let console = egui::Rect::from_min_max(ui.next_widget_position(), rect.max);
            ui.painter().rect_filled(console, 0, egui::Color32::BLACK);
            egui::ScrollArea::vertical()
                .id_salt("release-log")
                .max_height(console.height().max(0.0))
                .min_scrolled_height(0.0)
                .scroll_source(egui::scroll_area::ScrollSource { drag: false, ..Default::default() })
                .stick_to_bottom(run.is_some_and(|run| run.status == Status::Running))
                .auto_shrink([false, false])
                .show(&mut ui, |ui| {
                    egui::Frame::new().inner_margin(10).show(ui, |ui| {
                        let Some(detail) = detail else {
                            if let Some(reason) = unavailable {
                                ui.label(reason);
                            } else if app.releases.errors.contains(&Operation::Detail(project, id)) {
                                ui.label(crate::tr!("Release-Log konnte nicht geladen werden."));
                            } else {
                                crate::skeleton::show(ui, crate::skeleton::Kind::History);
                            }
                            return;
                        };
                        let run = &detail.release;
                         crate::conversation::activity_prefix(ui, run.status == Status::Running, |ui| {
                             ui.label(crate::tr!("Script-Version: {}", run.script));
                         });
                        if let Some(commit) = &run.checkout_commit {
                            ui.label(crate::tr!("Checkout beim Start: {}", commit));
                            if run.checkout_dirty == Some(true) {
                                ui.label(crate::tr!("Der Checkout enthielt lokale Änderungen."));
                            }
                        }
                        if run.status == Status::Failed && detail.log.contains("Runner connection lost.") {
                            ui.label(crate::tr!("Runner nicht erreichbar. Das Skript kann noch laufen."));
                        }
                        for (key, value) in &run.attributes {
                            ui.label(format!("{key}: {value}"));
                        }
                        ui.separator();
                        ui.add(
                            egui::Label::new(egui::RichText::new(&detail.log)
                                .font(egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE))
                                .color(crate::conversation::TEXT))
                                .wrap()
                                .selectable(true),
                        );
                    });
                });
            close
        });
    if modal.inner || modal.should_close() {
        app.releases.output = None;
    } else if cancel {
        app.releases.cancelling = Some((project, id));
    }
}

pub(crate) fn show_dialog(ctx: &egui::Context, app: &mut App) {
    if let Some((project, id)) = app.releases.cancelling {
        let unavailable = blocked(app);
        let (close, submit) = compact_dialog(
            ctx,
            "cancel-release",
            crate::tr!("Release abbrechen"),
            crate::tr!("Release abbrechen"),
            |ui| {
                ui.label(crate::tr!(
                    "Bereits ausgeführte Schritte werden nicht rückgängig gemacht."
                ));
                unavailable
            },
        );
        if close || submit {
            app.releases.cancelling = None;
        }
        if submit {
            app.write(
                crate::tr!("Release abbrechen …"),
                "DELETE",
                detail_path(project, id),
                Value::Null,
            );
        }
        return;
    }
    let Some(project) = app.releases.modal else {
        if let Some((project, id)) = app.releases.output {
            if foreground_project(app) == Some(project) {
                show_output(ctx, app, project, id);
            } else {
                app.releases.output = None;
            }
        }
        return;
    };
    let unavailable = blocked(app);
    let online = unavailable.is_none();
    let refresh_error = overview_error(app, project);
    let pending = pending_write(app, "POST", &start_path(project));
    let Some(draft) = app.releases.drafts.get_mut(&project) else {
        return;
    };
    let overview = app.releases.overviews.get(&project);
    if !pending && refresh_error.is_none() {
        if let Some(definition) = overview.into_iter().flat_map(|o| &o.runners)
            .find_map(configuration) {
            draft.refresh(definition.clone());
        }
    }
    let runners = overview
        .into_iter()
        .flat_map(|o| o.runners.iter())
        .cloned()
        .collect::<Vec<_>>();
    let (close, submit) = compact_dialog(
        ctx,
        "new-release",
        crate::tr!("Neues Release"),
        crate::tr!("Release starten"),
        |ui| {
            ui.label(crate::tr!("Script-Version: {}", draft.definition.script));
            if let Some(message) = refresh_error {
                ui.colored_label(RED, message);
            } else if online && runners.is_empty() {
                ui.label(crate::tr!("Kein Runner online."));
            }
            design::action_scope(ui, design::pending(pending), |ui| fields(ui, draft, &runners));
            unavailable.or(design::pending(pending)).or(refresh_error)
                .or(runners.is_empty().then_some(crate::tr!("Kein Runner online.")))
                .or(overview.and_then(busy_reason))
                .or((draft.definition.manifest.runner_selection && !runners.iter().any(|r| Some(r.id) == draft.runner))
                    .then_some(crate::tr!("Wähle einen verfügbaren Runner aus.")))
                .or_else(|| draft.values().err())
        },
    );
    if close {
        app.releases.modal = None;
    }
    if submit {
        let Ok(attributes) = draft.values() else {
            return;
        };
        let start = Start {
            request_id: RequestId::new(),
            script: draft.definition.script.clone(),
            manifest_blob: draft.definition.manifest_blob.clone(),
            runner: draft.runner,
            attributes,
        };
        app.write(
            crate::tr!("Release starten"),
            "POST",
            start_path(project),
            json!(start),
        );
    }
}

fn fields(ui: &mut egui::Ui, draft: &mut Draft, runners: &[AvailableRunner]) {
    if draft.definition.manifest.attributes.is_empty()
        && !draft.definition.manifest.runner_selection
    {
        ui.label(crate::tr!(
            "Das Release-Script wird sofort ausgeführt. Möchtest du fortfahren?"
        ));
    }
    if draft.definition.manifest.runner_selection {
        design::settings_field(ui, "Runner", |ui| {
            let name = runners
                .iter()
                .find(|r| Some(r.id) == draft.runner)
                .map_or(crate::tr!("Runner auswählen"), |r| r.name.as_str());
            let selector = design::row_dropdown(
                ui, "release-runner", name, ui.available_width(), runners.len(), |ui| {
                    for runner in runners {
                        if design::navigation_row(
                            ui, &runner.name, draft.runner == Some(runner.id), None,
                        ).clicked() {
                            draft.runner = Some(runner.id);
                            ui.close();
                        }
                    }
                },
            );
            #[cfg(test)]
            ui.data_mut(|d| d.insert_temp(
                egui::Id::new("test-release-runner"), (selector.id, selector.rect)));
            design::action_tooltip(ui, selector, None);
        });
    }
    for a in &draft.definition.manifest.attributes {
        let label = if a.required {
            format!("{} *", a.label)
        } else {
            a.label.clone()
        };
        ui.push_id(&a.key, |ui| match a.kind {
            AttributeKind::Checkbox => {
                let mut checked = draft.input[&a.key].as_bool().unwrap_or(false);
                design::action_widget(ui, egui::Checkbox::new(&mut checked, label), None);
                draft.input.insert(a.key.clone(), json!(checked));
                ui.add_space(design::SETTINGS_FIELD_GAP);
            }
            AttributeKind::Text => design::settings_field(ui, &label, |ui| {
                let mut value = draft.input[&a.key].as_str().unwrap_or_default().to_owned();
                ui.add(design::singleline(&mut value).desired_width(f32::INFINITY));
                draft.input.insert(a.key.clone(), json!(value));
            }),
            AttributeKind::Number => design::settings_field(ui, &label, |ui| {
                if let Some(value) = draft.numbers.get_mut(&a.key) {
                    ui.add(design::singleline(value).desired_width(f32::INFINITY));
                    if !value.trim().is_empty()
                        && !serde_json::from_str::<Value>(value.trim()).is_ok_and(|v| v.is_number())
                    {
                        ui.label(crate::tr!("Bitte eine Zahl eingeben."));
                    }
                }
            }),
            AttributeKind::Choice => design::settings_field(ui, &label, |ui| {
                if let Some(value) = draft.input.get_mut(&a.key) {
                    let name = value.as_str().unwrap_or(crate::tr!("Auswählen"));
                    let selector = egui::ComboBox::from_id_salt("choice")
                        .selected_text(name)
                        .show_ui(ui, |ui| {
                            if !a.required {
                                ui.selectable_value(
                                    value,
                                    Value::Null,
                                    crate::tr!("Keine Auswahl"),
                                );
                            }
                            for option in &a.options {
                                ui.selectable_value(value, json!(option), option);
                            }
                        })
                        .response
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    design::action_tooltip(ui, selector, None);
                }
            }),
        });
    }
}

fn compact_dialog(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    action: &str,
    body: impl FnOnce(&mut egui::Ui) -> Option<&'static str>,
) -> (bool, bool) {
    let viewport = ctx.content_rect();
    let frame = egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING);
    let size = design::dialog_content_size(viewport.size());
    let mut close = false;
    let mut submit = false;
    let modal = egui::Modal::new(egui::Id::new(id))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(size.x.min(440.0));
            let header = design::dialog_header(ui, title);
            close = header.clicked();
            let body_height = (size.y - ui.min_rect().height() - 68.0).max(24.0);
            let response = egui::ScrollArea::vertical()
                .max_height(body_height)
                .min_scrolled_height(0.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let blocked = body(ui);
                    (blocked, ui.min_rect().bottom())
                });
            ui.separator();
            design::dialog_footer(ui, |ui| {
                let button = design::accent_button(
                    ui,
                    egui::Button::new(action),
                    response.inner.0,
                    BLUE.gamma_multiply(0.7),
                );
                submit = button.clicked();
                close |= ui.button(crate::tr!("Schließen")).clicked();
                #[cfg(test)]
                ctx.data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new("test-release-dialog-gap"),
                        button.rect.top() - response.inner.1,
                    )
                });
            });
        });
    #[cfg(test)]
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new("test-release-dialog-rect"),
            modal.response.rect,
        )
    });
    (close || modal.should_close(), submit)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn title_explains_automatic_tag_and_keeps_existing_tags() {
        let mut run = Release {
            id: RequestId::new(), project: ProjectId::new(), runner: RunnerId::new(),
            status: Status::Running, cancel_requested: false, started_unix_ms: 0,
            finished_unix_ms: None, script: String::new(), checkout_commit: None,
            checkout_dirty: None, tag: None, attributes: Values::new(),
        };
        assert_eq!(release_title(&run), "Tag wird noch automatisch gesetzt …");
        for key in ["RESUME_TAG", "RELEASE_TAG", "TAG"] {
            run.attributes.clear();
            run.attributes.insert(key.into(), json!("v1.2.3"));
            assert_eq!(release_title(&run), "v1.2.3");
        }
        run.tag = Some("v2.0.0".into());
        assert_eq!(release_title(&run), "v2.0.0");
        run.tag = None;
        run.attributes.clear();
        for status in [Status::Succeeded, Status::Failed, Status::Cancelled] {
            run.status = status;
            assert_eq!(release_title(&run), "Kein Tag gesetzt");
        }
    }

    #[test]
    fn historical_pages_do_not_replace_live_admission_state_or_resurrect_cancelled_selection() {
        let mut app=crate::tests::fixture();
        let project=app.settings.project.unwrap();
        let before=RequestId::new();
        app.releases.overviews.insert(project,Overview {busy:true,..Default::default()});
        app.releases.history_cursors.insert(project,before);
        app.releases.pending.insert(100,Operation::History(project,before));
        assert!(response(&mut app,100,&Ok(json!(Overview::default()))));
        assert!(app.releases.overviews[&project].busy);
        assert!(app.releases.history_pages.contains_key(&project));
        app.releases.history_cursors.remove(&project);
        app.releases.history_pages.remove(&project);
        app.releases.pending.insert(101,Operation::History(project,before));
        assert!(response(&mut app,101,&Ok(json!(Overview::default()))));
        assert!(!app.releases.history_pages.contains_key(&project),"A late page cannot undo Latest releases");
    }

    #[test]
    fn engineer_timeline_excludes_integrations_without_removing_integrator_records() {
        use factory_protocol::project_checks::{Handoff, HandoffReason::*, Run};
        use crate::project_merger_view::{TimelineStep, timeline_steps};
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let runner = app.snapshot.as_ref().unwrap().runners[0].id;
        let release = |id| Release { id, project, runner, status: Status::Succeeded,
            cancel_requested: false, started_unix_ms: 10, finished_unix_ms: None, script: String::new(),
            checkout_commit: None, checkout_dirty: None, tag: None, attributes: Default::default() };
        let owned = RequestId::new();
        let unrelated = RequestId::new();
        let handoffs = [EngineerRelease, ReleaseFailed, ScriptChanges, ScriptConflict, ValidationRetry, ProductRepair]
            .into_iter().enumerate().map(|(index, reason)| Handoff {
                sequence: index as u64, at_ms: 10, reason, release: Some(owned),
                integration: (reason != EngineerRelease).then_some(1),
            }).collect::<Vec<_>>();
        let validation = Run { id: RequestId::new(), integration: 1, project, commit: "abc".into(),
            state: "failed".into(), runner: Some(runner), started_ms: 10, queued_ms: Some(5),
            finished_ms: Some(20), exit_code: Some(1), log: "test failure".into(),
            engineer: None, next_action: "repair_product".into() };
        app.releases.overviews.insert(project, Overview { next_before:None, runners: vec![], busy: false,
            history: vec![release(owned), release(unrelated)], handoffs: handoffs.clone(),
            validations: vec![validation.clone()] });
        let steps = engineer_steps(&app, project);
        assert_eq!(steps.len(), 2);
        assert!(matches!(&steps[0], TimelineStep::Handoff(event) if event.reason == EngineerRelease));
        assert!(matches!(&steps[1], TimelineStep::Release(run) if run.id == owned));
        let mut tab = App::new_session_tab(project, factory_core::CommandId::new(), "Integrator".into(), None);
        tab.merger_handoffs = handoffs;
        tab.merger_validations = vec![std::sync::Arc::new(validation)];
        let integration = timeline_steps(&tab);
        assert!(integration.iter().any(|step|matches!(step, TimelineStep::Validation(run) if run.log == "test failure")));
        assert!(integration.iter().any(|step|matches!(step, TimelineStep::ValidationHandoff(_))));
        assert_eq!(integration.iter().filter(|step|matches!(step, TimelineStep::Handoff(_))).count(), 6);
        assert!(engineer_steps(&app, ProjectId::new()).is_empty());
    }

    #[test]
    fn overview_poll_failure_is_inline_and_clears_after_recovery() {
        let mut app = crate::tests::fixture();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.protocol_version = factory_protocol::PROTOCOL_VERSION;
        snapshot.server_capabilities.push(CAPABILITY.into());
        let project = app.settings.project.unwrap();
        let refresh = |app: &mut App, result| {
            app.releases.next = None;
            let id = app.next_request;
            poll(app);
            assert!(app.releases.pending.get(&id) == Some(&Operation::Overview(project)));
            assert!(response(app, id, &result));
        };
        let overview = json!(Overview { next_before:None, runners: vec![], history: vec![], busy: false,
            validations: vec![], handoffs: vec![] });
        let failure = || Err(crate::backend::Failure { message: "HTTP 503".into(), uncertain: false });
        let notices = app.notices.len();
        app.settings.page = Page::Tasks;
        refresh(&mut app, Ok(overview.clone()));
        refresh(&mut app, failure());
        assert_eq!(app.notices.len(), notices);
        assert!(app.releases.overviews.contains_key(&project));
        assert!(overview_error(&app, ProjectId::new()).is_none());

        app.settings.page = Page::Releases;
        refresh(&mut app, failure());
        assert_eq!(app.notices.len(), notices);
        assert_eq!(app.action_errors.len(), 1);
        let message = overview_error(&app, project).unwrap();
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
        });
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.job.text == message)));

        refresh(&mut app, Ok(overview));
        assert!(overview_error(&app, project).is_none());
        refresh(&mut app, Ok(json!({"invalid": true})));
        assert!(overview_error(&app, project).is_some());
        assert_eq!(app.notices.len(), notices);
    }

    #[test]
    fn release_output_has_a_large_black_console_even_for_a_short_log() {
        let log = "Compiling release\nDone";
        for (window, expected_width) in [((500.0, 360.0), 436.0), ((1440.0, 900.0), 1100.0)] {
            let mut app = crate::tests::fixture();
            let project = app.settings.project.unwrap();
            let id = RequestId::new();
            let runner = app.snapshot.as_ref().unwrap().runners[0].id;
            app.releases.details.insert((project, id), Detail {
                release: Release {
                    id, project, runner, tag: None, status: Status::Running,
                    cancel_requested: false, started_unix_ms: 0, finished_unix_ms: None, script: "test-script".into(),
                    checkout_commit: None, checkout_dirty: None, attributes: Values::new(),
                },
                log: log.into(),
            });
            let ctx = egui::Context::default();
            crate::app::configure_style(&ctx);
            let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(window.0, window.1));
            let (output, console) = (0..2).find_map(|_| {
                let output = ctx.run(egui::RawInput { screen_rect: Some(viewport), ..Default::default() },
                    |ctx| show_output(ctx, &mut app, project, id));
                let console = output.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.fill == egui::Color32::BLACK => Some(r.rect),
                    _ => None,
                });
                console.map(|rect| (output, rect))
            }).expect("black console must be painted as soon as the modal is visible");
            assert!(viewport.shrink(design::DIALOG_OUTER_GAP).contains_rect(console));
            assert!((console.center().x - viewport.center().x).abs() <= 1.0);
            assert!(console.width() >= expected_width - 52.0, "{console:?}");
            assert!(console.height() >= viewport.height() - 270.0, "{console:?}");
            let text = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == log => Some(t),
                _ => None,
            }).expect("short log must be visible");
            assert!(console.contains_rect(text.visual_bounding_rect()));
            assert_eq!(text.galley.job.sections[0].format.font_id,
                egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE));
        }
    }

    #[test]
    fn release_script_hint_is_left_of_new_chat_only_on_releases() {
        for page in [Page::Releases, Page::Overview] {
            let mut app = crate::tests::fixture();
            app.settings.page = page;
            let ctx = app.backend.context().clone();
            let mut output = None;
            for _ in 0..3 {
                output = Some(ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO, egui::vec2(1360., 900.))),
                    ..Default::default()
                }, |ctx| app.draw_shell(ctx)));
            }
            let output = output.unwrap();
            let hint = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.job.text == crate::tr!("Release-Script ändern?") =>
                        Some(text.visual_bounding_rect()),
                _ => None,
            });
            if page == Page::Releases {
                let hint = hint.expect("release script hint must be visible");
                let button = ctx.data(|d| d.get_temp::<egui::Rect>(
                    egui::Id::new("test-header-new-chat"))).unwrap();
                let header = ctx.data(|d| d.get_temp::<egui::Rect>(
                    egui::Id::new("test-page-header"))).unwrap();
                assert!(header.contains_rect(hint));
                assert!(hint.right() < button.left());
                assert!((hint.center().y - button.center().y).abs() <= 2.);
            } else {
                assert!(hint.is_none(), "release script hint must not appear on Overview");
            }
        }
    }

    #[test]
    fn project_menu_has_no_agent_links_with_or_without_cached_direct() {
        use factory_protocol::directs::{Direct,DirectState};
        for page in [Page::Tasks,Page::Overview,Page::Synchronization,Page::Releases] {
            for cached in [false,true] {
                let mut app=crate::tests::fixture();
                app.settings.page=page;
                let project=app.settings.project.unwrap();
                let snapshot=std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
                snapshot.server_capabilities.push(CAPABILITY.into());
                snapshot.directs.clear();
                let command=&snapshot.commands[0];
                let direct=Direct { queue_wait: None, decision_pending: false,id:factory_core::CommandId::new(),project_id:project,
                    release_agent:true,reference:None,state:DirectState::Open,created_unix_ms:1,
                    stream_id:Some(command.stream_id),selection:None,root_command_id:Some(command.id),
                    current_command_id:Some(command.id),preparation_failed:false};
                if cached {snapshot.directs.push(direct.clone());}
                let ctx=app.backend.context().clone();
                let draw=|app:&mut App,events|{
                    ctx.run(egui::RawInput {
                        screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1360.,900.))),
                        events,..Default::default()
                    },|ctx|app.draw_shell(ctx))
                };
                for _ in 0..3 {let _=draw(&mut app,vec![]);}
                let (_,menu)=ctx.data(|d|d.get_temp::<(egui::Rect,egui::Rect)>(
                    egui::Id::new("test-project-controls"))).unwrap();
                let _=draw(&mut app,crate::tests::click_events(menu.center()));
                for _ in 0..2 {let _=draw(&mut app,vec![]);}
                let output=draw(&mut app,vec![]);
                let mut text=vec![];
                for shape in &output.shapes {
                    crate::tests::shape_text(&shape.shape,&mut text);
                }
                for label in [crate::tr!("Integrator öffnen"),crate::tr!("Projekt-Engineer öffnen")] {
                    assert!(!text.iter().any(|text|text==label),"{page:?}, cached={cached}: {label}");
                }
                assert_eq!(app.active_tab,0);
                if matches!(page,Page::Overview|Page::Releases) {
                    let _=draw(&mut app,crate::tests::click_events(menu.center()));
                    let button=ctx.data(|d|d.get_temp::<egui::Rect>(
                         egui::Id::new("test-header-new-chat"))).unwrap();
                    let header=ctx.data(|d|d.get_temp::<egui::Rect>(
                        egui::Id::new("test-page-header"))).unwrap();
                    assert!(header.contains_rect(button));
                    let _=draw(&mut app,crate::tests::click_events(button.center()));
                    let request = app.settings.pending.iter().find(|request| request.path == "/v1/directs")
                        .expect("header must create a new Chat, even with a cached Engineer");
                    assert_eq!(request.body["project_id"], json!(project));
                    assert!(!app.settings.pending.iter().any(|request| request.path.ends_with("/project-engineer")));
                    assert!(app.tabs.is_empty());
                }
            }
        }
    }

    #[test]
    fn engineer_animates_while_starting_and_marks_the_prompt_on_receipt() {
        use factory_core::{AgentPhase, CommandKind, CommandState};
        use factory_protocol::directs::{Direct, DirectState};
        let mut app = crate::tests::fixture();
        app.online = true;
        let project = app.settings.project.unwrap();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        let command = &mut snapshot.commands[0];
        command.kind = CommandKind::RunAgent;
        command.state = CommandState::Accepted;
        let id = command.id;
        command.agent_progress = Some(factory_protocol::directs::startup_progress(command, "session", ""));
        let direct = Direct { queue_wait: None, decision_pending: false, id: factory_core::CommandId::new(), project_id: project,
            release_agent: true, reference: None, state: DirectState::Open, created_unix_ms: 1,
            stream_id: Some(command.stream_id), selection: None, root_command_id: Some(id),
            current_command_id: Some(id), preparation_failed: false };
        snapshot.directs.push(direct.clone());
        app.open_direct(&direct);
        let index = app.active_tab - 1;
        app.queued_session_prompts.insert((direct.id, 1), (None, Some(id),
            crate::conversation::SubmittedPrompt::new("Test", std::iter::empty())));
        assert_eq!(app.top_tab_status(index).label.as_deref(), Some(crate::tr!("Erstelle Session")));
        assert!(app.top_tab_status(index).working);
        assert_eq!(app.submitted_session_prompts(index)[&1].1, crate::conversation::PENDING_PROMPT_MARKER);

        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0]
            .agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        assert_eq!(app.top_tab_status(index).label.as_deref(), Some(crate::tr!("Antwort entsteht …")));
        assert!(app.top_tab_status(index).working);
        assert_eq!(app.submitted_session_prompts(index)[&1].1, crate::app::BLUE);
    }

    #[test]
    fn release_navigation_gear_tracks_the_selected_project_from_other_pages() {
        let mut app = crate::tests::fixture();
        app.settings.page = Page::Tasks;
        let project = app.settings.project.unwrap();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.protocol_version = factory_protocol::PROTOCOL_VERSION;
        snapshot.server_capabilities.push(CAPABILITY.into());
        let mut other_project = snapshot.projects[0].clone();
        other_project.id = ProjectId::new();
        let other = other_project.id;
        snapshot.projects.push(other_project);
        let mut release = Release {
            tag: None,
            id: RequestId::new(),
            project,
            runner: snapshot.runners[0].id,
            status: Status::Running,
            cancel_requested: false,
            started_unix_ms: 0,
            finished_unix_ms: None,
            script: "test-script".into(),
            checkout_commit: None,
            checkout_dirty: None,
            attributes: Values::new(),
        };
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, time| {
            let output = ctx.run(egui::RawInput {
                time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360., 1000.))),
                ..Default::default()
            }, |ctx| app.draw_shell(ctx));
            let row: egui::Rect = ctx.data_mut(|d| d.get_temp(
                egui::Id::new(("test-project-navigation", Page::Releases)),
            )).unwrap();
            let gear = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == egui_phosphor::regular::GEAR_SIX
                    && row.contains(text.pos) => {
                    assert_eq!(text.galley.job.sections[0].format.color, BLUE);
                    Some(text.angle)
                }
                _ => None,
            });
            (row, gear)
        };
        let refresh = |app: &mut App, history, busy| {
            app.releases.next = None;
            let request = app.next_request;
            poll(app);
            assert!(app.releases.pending.get(&request) == Some(&Operation::Overview(project)));
            assert!(response(app, request, &Ok(json!(Overview { next_before:None,runners: vec![], history, busy,validations:vec![],handoffs:vec![] }))));
        };

        let _ = draw(&mut app, 0.0);
        refresh(&mut app, vec![], true);
        let (idle_row, idle) = draw(&mut app, 0.1);
        assert_eq!(idle, None); // Paused projects and non-release work can also be busy.

        refresh(&mut app, vec![release.clone()], true);
        let (running_row, first_angle) = draw(&mut app, 0.2);
        let (_, second_angle) = draw(&mut app, 0.4);
        assert_eq!(running_row, idle_row);
        assert!(second_angle.unwrap() > first_angle.unwrap());

        app.factory_flow.motion = false;
        assert_eq!(draw(&mut app, 0.6).1, Some(0.0));
        app.factory_flow.motion = true;
        app.online = false;
        assert_eq!(draw(&mut app, 0.8).1, None);
        app.online = true;
        app.set_project(Some(other));
        assert_eq!(draw(&mut app, 1.0).1, None);
        let request = app.next_request;
        poll(&mut app);
        assert!(app.releases.pending.get(&request) == Some(&Operation::Overview(other)));

        app.set_project(Some(project));
        assert!(draw(&mut app, 1.2).1.is_some());
        release.status = Status::Succeeded;
        refresh(&mut app, vec![release], false);
        assert_eq!(draw(&mut app, 1.4).1, None);
    }

    #[test]
    fn a_direct_release_action_loads_the_form_without_starting_a_release() {
        use factory_protocol::directs::{Direct, DirectState};
        let mut app = crate::tests::fixture();
        app.online = true;
        let project = app.settings.project.unwrap();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(CAPABILITY.into());
        let direct = Direct { queue_wait: None, decision_pending: false, id: factory_core::CommandId::new(), project_id: project, reference: None,
            state: DirectState::Open, created_unix_ms: 0, release_agent: false, stream_id: None,
            root_command_id: None, current_command_id: None, selection: None, preparation_failed: false };
        snapshot.directs.push(direct.clone());
        let runner = snapshot.runners[0].id;
        app.open_direct(&direct);
        let request = app.next_request;
        open_new_from_direct(&mut app, &direct);
        assert!(app.releases.pending.get(&request) == Some(&Operation::Overview(project)));
        assert!(app.releases.modal.is_none());
        let definition = Definition { script: "test-script".into(), manifest_blob: None, manifest: Manifest::default() };
        let overview = Overview { next_before:None,runners: vec![AvailableRunner {
            checks: Default::default(), id: runner, name: "Runner".into(), agent_ready: true,
            checkout: Checkout { project, branch: "main".into(), path: "/checkout".into() },
            configuration: Configuration::Ready(definition.clone()),
        }], history: vec![], busy: false, validations: vec![], handoffs: vec![] };
        assert!(response(&mut app, request, &Ok(json!(overview))));
        assert_eq!(app.releases.modal, Some(project));
        assert_eq!(app.releases.drafts[&project].definition, definition);
        assert_eq!(app.tabs[app.active_tab - 1].direct_id, Some(direct.id));
        assert!(app.settings.pending.is_empty());
    }

    #[test]
    fn new_release_stays_visible_when_runner_is_temporarily_unavailable() {
        let mut app = crate::tests::fixture();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.protocol_version = factory_protocol::PROTOCOL_VERSION;
        snapshot.server_capabilities.push(CAPABILITY.into());
        let project = app.settings.project.unwrap();
        let runner = AvailableRunner {
            checks:Default::default(),
            id: snapshot.runners[0].id,
            name: "Test-Runner".into(),
            agent_ready: true,
            checkout: Checkout {
                project,
                branch: "main".into(),
                path: "/checkout".into(),
            },
            configuration: Configuration::Ready(Definition {
                script: "test-script".into(),
                manifest_blob: None,
                manifest: Manifest::default(),
            }),
        };
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        let draw = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800., 600.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let header = egui::TopBottomPanel::top("release-header")
                        .show(ctx, |ui| new_release_button(ui, app));
                    let button = ctx.data_mut(|d| d.get_temp::<egui::Rect>(
                        egui::Id::new(("test-icon-button", crate::tr!("Neues Release"))),
                    )).unwrap();
                    assert!(header.response.rect.contains_rect(button));
                    egui::CentralPanel::default().show(ctx, |ui| show(ui, app));
                },
            )
        };
        let button_label_rect = |output: egui::FullOutput| {
            assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.job.text == crate::tr!("Neues Release"))),
                "The release list must not contain a second, text-labelled create button");
            output
                .shapes
                .into_iter()
                .find_map(|shape| match shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == egui_phosphor::regular::PLUS => {
                        Some(text.galley.rect.translate(text.pos.to_vec2()))
                    }
                    _ => None,
                })
                .expect("New release button must stay visible")
        };

        let initial_rect = button_label_rect(draw(&mut app, vec![]));
        app.releases.overviews.insert(
            project,
            Overview {
                next_before:None,
                validations:vec![],
                handoffs:vec![],
                runners: vec![runner.clone()],
                history: vec![],
                busy: true,
            },
        );
        assert_eq!(button_label_rect(draw(&mut app, vec![])), initial_rect);
        app.releases.overviews.get_mut(&project).unwrap().runners.clear();
        assert_eq!(button_label_rect(draw(&mut app, vec![])), initial_rect);
        let pos = initial_rect.center();
        crate::tests::assert_hover_tooltip(
            &ctx,
            pos,
            crate::tr!("Das Projekt ist pausiert. Projekt fortsetzen, um ein Release zu starten."),
            |events| draw(&mut app, events),
        );
        draw(&mut app, crate::tests::click_events(pos));
        assert_eq!(app.releases.modal, None);

        let overview = app.releases.overviews.get_mut(&project).unwrap();
        overview.busy = false;
        assert_eq!(button_label_rect(draw(&mut app, vec![])), initial_rect);
        draw(&mut app, crate::tests::click_events(pos));
        assert_eq!(app.releases.modal, None);

        app.releases.overviews.get_mut(&project).unwrap().runners.push(runner);
        assert_eq!(button_label_rect(draw(&mut app, vec![])), initial_rect);
        draw(&mut app, crate::tests::click_events(pos));
        assert_eq!(app.releases.modal, Some(project));
    }

    #[test]
    fn release_dialog_lists_online_runners_without_configuration_filters() {
        let mut app = crate::tests::fixture();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.protocol_version = factory_protocol::PROTOCOL_VERSION;
        snapshot.server_capabilities.push(CAPABILITY.into());
        let project = app.settings.project.unwrap();
        let definition = Definition { script: "current".into(), manifest_blob: None,
            manifest: Manifest { runner_selection: true, ..Default::default() } };
        let configurations = [
            Configuration::Ready(definition.clone()), Configuration::Missing, Configuration::Invalid,
            Configuration::Ready(Definition { script: "older".into(), ..definition.clone() }),
        ];
        let runners = configurations.into_iter().enumerate().map(|(index, configuration)| AvailableRunner {
            id: factory_core::RunnerId::new(), name: format!("Online {index}"),
            configuration, checks: Default::default(), agent_ready: false,
            checkout: Checkout { project, branch: String::new(), path: PROJECT_CHECKOUT.into() },
        }).collect::<Vec<_>>();
        app.releases.overviews.insert(project, Overview { runners: runners.clone(),
            next_before: None, history: vec![], busy: false, validations: vec![], handoffs: vec![] });
        app.releases.drafts.insert(project, Draft::new(definition));
        app.releases.modal = Some(project);
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 800.))),
            events, ..Default::default()
        }, |ctx| show_dialog(ctx, app));
        for _ in 0..3 { draw(&mut app, vec![]); }
        let (_, button) = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(
            egui::Id::new("test-release-runner"))).unwrap();
        draw(&mut app, crate::tests::click_events(button.center()));
        for _ in 0..3 { draw(&mut app, vec![]); }
        let output = draw(&mut app, vec![]);
        for runner in runners {
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.job.text == runner.name)),
                "Online Runner must remain selectable: {}", runner.name);
        }
    }

    #[test]
    fn release_runner_dropdown_uses_viewport_space_and_selects_without_scrolling() {
        for scale in [1.0, 1.5, 2.0] {
            let ctx = egui::Context::default();
            crate::app::configure_style(&ctx);
            ctx.set_pixels_per_point(scale);
            ctx.style_mut(|style| style.interaction.tooltip_delay = 0.0);
            let definition = Definition {
                script: "test-script".into(), manifest_blob: None,
                manifest: Manifest { runner_selection: true, ..Default::default() },
            };
            let project = ProjectId::new();
            let runners = (0..30).map(|index| AvailableRunner {
                checks: Default::default(), id: factory_core::RunnerId::new(),
                name: format!("Runner {index:02}"), agent_ready: true,
                checkout: Checkout { project, branch: "main".into(), path: "/checkout".into() },
                configuration: Configuration::Ready(definition.clone()),
            }).collect::<Vec<_>>();
            let mut draft = Draft::new(definition);
            // Reuse the popup across resizing and option changes, including overflow.
            for (height, count) in [(620., 2), (900., 6), (420., 30), (900., 6), (620., 2)] {
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., height));
                let draw = |draft: &mut Draft, events| ctx.run(egui::RawInput {
                    screen_rect: Some(screen), events, ..Default::default()
                }, |ctx| {
                    compact_dialog(ctx, "runner-fixture", "Neues Release", "Release starten", |ui| {
                        ui.label("Script-Version: test-script");
                        fields(ui, draft, &runners[..count]);
                        None
                    });
                });
                for _ in 0..3 { draw(&mut draft, vec![]); }
                let (id, button) = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(
                    egui::Id::new("test-release-runner"))).unwrap();
                draw(&mut draft, crate::tests::click_events(button.center()));
                for _ in 0..3 { draw(&mut draft, vec![]); }
                let output = draw(&mut draft, vec![]);
                let (scrolling, _) = ctx.data(|d| d.get_temp::<(bool, egui::Rect)>(
                    egui::Id::new(("test-row-dropdown", id)))).unwrap();
                assert_eq!(scrolling, count == 30, "height={height}, count={count}, scale={scale}");
                let popup = ctx.memory(|m| m.area_rect(id.with("popup"))).unwrap();
                assert!(screen.contains_rect(popup), "{screen:?} {popup:?}");
                if scrolling {
                    egui::Popup::close_id(&ctx, id.with("popup"));
                } else {
                    let mut last = None;
                    let mut visible = 0;
                    for shape in output.shapes {
                        if let egui::Shape::Text(text) = shape.shape {
                            if runners[..count].iter().any(|r| r.name == text.galley.job.text) {
                                let rect = text.galley.rect.translate(text.pos.to_vec2());
                                if popup.contains_rect(rect) {
                                    assert!(shape.clip_rect.contains_rect(rect), "{rect:?}");
                                    last = Some(rect);
                                    visible += 1;
                                }
                            }
                        }
                    }
                    assert_eq!(visible, count, "Every runner must fit without scrolling");
                    let last = last.expect("Runner rows must be visible");
                    // The row owns its tooltip: show the name once in the row
                    // and exactly once more in the tooltip, never twice there.
                    // A selected runner also appears in the closed selector.
                    let mut hovered = draw(&mut draft, vec![egui::Event::PointerMoved(last.center())]);
                    for _ in 0..8 {
                        hovered = draw(&mut draft, vec![]);
                    }
                    fn count_text(shape: &egui::Shape, expected: &str) -> usize {
                        match shape {
                            egui::Shape::Text(text) => usize::from(text.galley.job.text == expected),
                            egui::Shape::Vec(shapes) => shapes.iter().map(|s| count_text(s, expected)).sum(),
                            _ => 0,
                        }
                    }
                    let name = &runners[count - 1].name;
                    assert_eq!(hovered.shapes.iter().map(|s| count_text(&s.shape, name)).sum::<usize>(),
                        2 + usize::from(draft.runner == Some(runners[count - 1].id)),
                        "Runner row must have exactly one tooltip: {name}, scale={scale}");
                    draw(&mut draft, crate::tests::click_events(last.center()));
                    assert_eq!(draft.runner, Some(runners[count - 1].id));
                    assert!(!egui::Popup::is_id_open(&ctx, id.with("popup")));
                }
            }
        }
    }

    #[test]
    fn confirmation_is_compact_in_small_and_large_windows_on_first_frame() {
        for size in [egui::vec2(420., 310.), egui::vec2(1440., 900.)] {
            let ctx = egui::Context::default();
            crate::app::configure_style(&ctx);
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| {
                    compact_dialog(ctx, "fixture", "Neues Release", "Release starten", |ui| {
                        ui.label(
                            "Das Release-Script wird sofort ausgeführt. Möchtest du fortfahren?",
                        );
                        None
                    });
                },
            );
            let (rect, gap) = ctx.data_mut(|d| {
                (
                    d.get_temp::<egui::Rect>(egui::Id::new("test-release-dialog-rect"))
                        .unwrap(),
                    d.get_temp::<f32>(egui::Id::new("test-release-dialog-gap"))
                        .unwrap(),
                )
            });
            assert!(
                rect.width() <= size.x - 60.0 && rect.width() <= 490.0,
                "{rect:?}"
            );
            assert!(rect.height() < 210.0, "{rect:?}");
            assert!((10.0..45.0).contains(&gap), "{gap}");
        }
    }
}

#[cfg(test)]
mod detail_tests;
