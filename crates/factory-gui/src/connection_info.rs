//! Connection overview using only already observed status, never credentials.
use crate::{
    app::{App, AMBER, BLUE, GREEN, MUTED, RED},
    design,
    infrastructure::{version_text, Activity},
};
use egui::{Color32, FontId, Galley};
use egui_phosphor::regular as icons;
use factory_core::{CommandId, CommandKind, ConnectionState, OpenCodeStatus, Project, ProjectId, RunnerId};
#[cfg(test)]
use factory_core::{AgentPhase, CommandState};
use factory_protocol::{project_sync, RunnerActivity, RunnerView, RunnerWork, Snapshot};
use std::collections::BTreeMap;
use std::sync::Arc;
pub(crate) use factory_protocol::network::public_peer;

pub(crate) fn via_internet(app: &App) -> bool {
    app.online && (app.server_peer.is_some_and(public_peer)
        || app.internet_tunnel_endpoint.as_ref().is_some_and(|endpoint|
            endpoint == app.server.trim_end_matches('/')))
}

pub(crate) const INTERNET_ICON: &str = egui_phosphor::regular::GLOBE;

pub(crate) fn internet_tooltip() -> &'static str {
    crate::tr!("Verbindung zur Factory übers Internet")
}

pub(crate) fn connecting_label() -> &'static str {
    crate::tr!("Verbindung wird aufgebaut...")
}

pub(crate) struct HeaderPresence {
    pub runners: Vec<RunnerView>,
    pub projects: Option<BTreeMap<ProjectId, project_sync::HeaderProject>>,
    pub activity: Option<BTreeMap<RunnerId, RunnerActivity>>,
    pub work: Option<BTreeMap<RunnerId, Vec<RunnerWork>>>,
}

fn runner_work_label(work: &RunnerWork) -> String {
    let task = match work.kind.as_str() {
        "run_agent" => work.role.as_deref().and_then(factory_core::factory_agent_name).unwrap_or_else(||
            match work.role.as_deref() {
                Some("implementer") => crate::tr!("Implementierung"),
                Some("direct") => crate::tr!("Chat"),
                Some(factory_protocol::releases::AGENT_ROLE) => crate::tr!("Projekt-Engineer"),
                _ => "OpenCode",
            }),
        "prepare_workspace" => crate::tr!("Workspace wird vorbereitet"),
        "checkpoint" | "review_checkpoint" => crate::tr!("Arbeitsstand wird gespeichert"),
        "integrate_review" => crate::tr!("Review wird integriert"),
        "target_git" => crate::tr!("Zielbranch wird abgeglichen"),
        other => other,
    };
    let mut parts = vec![task];
    parts.extend(Some(work.project.as_str()).filter(|s| !s.is_empty()));
    parts.extend(work.intent_key.as_deref().filter(|s| !s.is_empty()));
    parts.extend(work.title.as_deref().filter(|s| !s.is_empty()));
    design::single_line_title(&parts.join(" · "))
}

pub(crate) fn needs_runner_work_fallback(app: &App, id: RunnerId) -> bool {
    let presence = app.header_presence.as_ref();
    if presence.is_some_and(|p| p.work.is_some()) { return false; }
    app.online && runners(app, None).any(|details| details.runner.id == id && details.online()
        && (details.activity.running > 0 || presence.and_then(|p| p.activity.as_ref()).is_none()))
}

/// Older Presence responses only contain counters. The Infrastructure read
/// lists global agent commands, not every kind of work counted by Presence.
pub(crate) fn legacy_agent_work(snapshot: &Snapshot, runner: RunnerId) -> impl Iterator<Item = (CommandId, RunnerWork)> + '_ {
    snapshot.commands.iter().filter(move |c| {
        c.runner_id == runner && c.kind == CommandKind::RunAgent && Activity::command_running(snapshot, c)
    }).map(|c| {
        let project_id = crate::model::command_project(snapshot, c);
        let project = project_id.and_then(|id| snapshot.projects.iter().find(|p| p.id == id))
            .map(|p| p.name.clone()).or_else(|| project_id.map(|id| id.to_string())).unwrap_or_default();
        (c.id, RunnerWork { kind: "run_agent".into(), role: c.agent_spec.as_ref().map(|spec| spec.role.clone()),
            project, intent_key: c.intent_key.clone(), title: None })
    })
}

pub(crate) fn runner_work_lines(app: &App, id: RunnerId, fallback: Option<&Result<Vec<RunnerWork>, String>>) -> Vec<String> {
    if !app.online { return vec![crate::tr!("Keine Verbindung zur Factory.").into()]; }
    let Some(details) = runners(app, None).find(|details| details.runner.id == id) else {
        return vec![crate::tr!("Der Runner ist noch nicht verbunden.").into()];
    };
    if !details.online() {
        return vec![match details.connection {
            ConnectionState::Suspect => crate::tr!("Wartet auf Runner-Rückmeldung"),
            _ => crate::tr!("Runner nicht erreichbar"),
        }.into()];
    }
    let mut lines = Vec::new();
    if details.runner.release_running { lines.push(crate::tr!("Release läuft").into()); }
    if details.runner.syncing() {
        lines.push(crate::tr!("Sync läuft").into());
    }
    let presence = app.header_presence.as_ref();
    if let Some(work) = presence.and_then(|presence| presence.work.as_ref()) {
        lines.extend(work.get(&id).into_iter().flatten().map(runner_work_label));
    } else if needs_runner_work_fallback(app, id) {
        match fallback {
            None => lines.push(crate::tr!("Laufende Agentenaufträge werden geladen …").into()),
            Some(Err(error)) => lines.push(crate::tr!("Agentenaufträge konnten nicht geladen werden: {}", error)),
            Some(Ok(work)) => {
                lines.extend(work.iter().map(runner_work_label));
                if work.len() < details.activity.running || (work.is_empty() && presence.and_then(|p| p.activity.as_ref()).is_none()) {
                    lines.push(crate::tr!("Für die vollständige Auftragsliste ist ein Factory-Server-Update erforderlich.").into());
                }
            }
        }
    }
    if lines.is_empty() { lines.push(crate::tr!("Keine laufenden Tätigkeiten.").into()); }
    lines
}

pub(crate) fn runner_identity(app: &App, id: RunnerId) -> Option<(String, String)> {
    let details = runners(app, None).find(|details| details.runner.id == id)?;
    let mut metadata = details.metadata();
    if let Some(issue) = details.opencode_issue() {
        metadata.push('\n');
        metadata.push_str(issue);
    }
    Some((details.runner.name.clone(), metadata))
}

pub(crate) fn runner_dialog_metadata(app: &App, id: RunnerId) -> Option<String> {
    let details = runners(app, None).find(|details| details.runner.id == id)?;
    let runner = details.runner;
    Some(format!("{}\n{}\n{}", details.connection_label(),
        crate::infrastructure::address_with_ping(runner.ip, runner.ping_ms.filter(|_| details.online())),
        crate::tr!("Runner: {}\nOrt: {:?}\nVersion: {}\nLetzter Kontakt: {}\nOpenCode-Fähigkeit: {:?}\n{}{}",
            runner.id, runner.location, runner.version, crate::model::timestamp(runner.last_seen_unix_ms),
            runner.opencode, details.activity.text(), "")))
}

pub(crate) fn header_project(app: &App) -> Option<&Project> {
    if let Some(tab) = app.active_tab.checked_sub(1).and_then(|i| app.tabs.get(i)) {
        app.available_projects().iter().find(|project| project.id == tab.project)
    } else {
        app.project()
    }
}

fn presence_project(app: &App, project: ProjectId) -> Option<&project_sync::HeaderProject> {
    app.header_presence.as_ref()?.projects.as_ref()?.get(&project)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RunnerSync { Current, Syncing, Pending, Blocked }

fn runner_project_sync(app: &App, runner: &RunnerView, project: ProjectId) -> Option<RunnerSync> {
    let status = runner.project_sync_status.get(&project)?;
    let blocked = presence_project(app, project).is_some_and(|s| s.conflicted)
        || crate::project_sync_view::state(app, project).is_some_and(|s|
            !s.conflict.is_empty() || s.blocked.contains_key(&runner.id.to_string()));
    Some(if blocked { RunnerSync::Blocked }
        else if status.syncing { RunnerSync::Syncing }
        else if status.repair_pending { RunnerSync::Pending }
        else if status.confirmed { RunnerSync::Current }
        else { RunnerSync::Pending })
}

fn runners(app: &App, project: Option<ProjectId>) -> impl Iterator<Item = RunnerDetails<'_>> {
    let snapshot = app.snapshot.as_deref();
    let observed = app.header_presence.as_ref();
    let runners = observed.map(|p| p.runners.as_slice())
        .or_else(|| snapshot.map(|s| s.runners.as_slice())).unwrap_or_default();
    let activity = observed.and_then(|presence| presence.activity.as_ref());
    runners.iter().filter(move |runner| !app.runner_removed(runner.id)).map(move |runner| RunnerDetails {
        runner,
        show_sync: project.is_some(),
        sync: project.and_then(|id| runner_project_sync(app, runner, id)),
        connection: if app.online { runner.connection } else { ConnectionState::Unreachable },
        activity: if let Some(activity) = activity {
            let RunnerActivity { running, waiting, queued } = activity.get(&runner.id).copied().unwrap_or_default();
            Activity { running, waiting, queued }
        } else {
            // Legacy presence does not include global command counts.
            snapshot.map(|s| Activity::from_commands(s, s.commands.iter().filter(|c| c.runner_id == runner.id)))
                .unwrap_or_default()
        },
    })
}

struct RunnerDetails<'a> {
    runner: &'a RunnerView,
    show_sync: bool,
    sync: Option<RunnerSync>,
    connection: ConnectionState,
    activity: Activity,
}

impl RunnerDetails<'_> {
    fn online(&self) -> bool {
        self.connection == ConnectionState::Online
    }

    fn working(&self) -> bool {
        self.online() && (self.runner.release_running || self.runner.syncing() || self.activity.running > 0)
    }

    fn icon(&self) -> &'static str {
        design::runner_icon(self.runner.no_intents())
    }

    fn connection_label(&self) -> &'static str {
        match self.connection {
            ConnectionState::Online if self.runner.resources.as_ref().is_some_and(|r| r.workspace_error.is_some()) =>
                crate::tr!("Arbeitsbereich nicht verfügbar"),
            ConnectionState::Online if !self.runner.issues.is_empty() =>
                crate::infrastructure::runner_issue_status(&self.runner.issues).unwrap().0,
            ConnectionState::Online => "Online",
            ConnectionState::Suspect => crate::tr!("Wartet auf Runner-Rückmeldung"),
            ConnectionState::Unreachable => crate::tr!("Offline"),
        }
    }

    fn metadata(&self) -> String {
        let version = version_text(Some(&self.runner.version), None);
        format!("{}\n{version} · {}", self.runner.name, self.connection_label())
    }

    fn opencode_issue(&self) -> Option<&'static str> {
        if !self.online() { return None; }
        match self.runner.opencode {
            OpenCodeStatus::Ready { .. } => None,
            OpenCodeStatus::Unavailable => Some(crate::tr!("OpenCode: nicht erreichbar")),
            OpenCodeStatus::Unsupported { .. } => Some(crate::tr!("OpenCode: Version nicht unterstützt")),
            OpenCodeStatus::NotConfigured => Some(crate::tr!("OpenCode: nicht eingerichtet")),
        }
    }

    fn tooltip(&self) -> ComponentTooltip {
        let sync = match self.sync {
            Some(RunnerSync::Current) if self.online() => crate::tr!("Sync aktuell"),
            Some(RunnerSync::Current) => crate::tr!("Sync zuletzt aktuell"),
            Some(RunnerSync::Syncing) if self.online() => crate::tr!("Sync läuft"),
            Some(RunnerSync::Blocked) => crate::tr!("Sync blockiert"),
            _ if self.online() => crate::tr!("Abgleich ausstehend"),
            _ => crate::tr!("Offline"),
        };
        let mut activity = Vec::new();
        if self.runner.release_running { activity.push(crate::tr!("Release läuft").into()); }
        if self.runner.syncing() && (!self.show_sync || self.sync != Some(RunnerSync::Syncing)) {
            activity.push(crate::tr!("Sync läuft").into());
        }
        if self.activity.running + self.activity.waiting + self.activity.queued > 0 {
            activity.push(self.activity.text());
        }
        let activity = activity.join(" · ");
        let activity = if self.online() || activity.is_empty() { activity } else {
            crate::tr!("{activity} (letzter Stand)", activity = activity)
        };
        let mut issues: Vec<_> = crate::infrastructure::runner_issue_lines(&self.runner.issues).collect();
        if let Some(issue) = self.opencode_issue() {
            issues.push(issue.to_owned());
        }
        if let Some(error) = self.runner.resources.as_ref().and_then(|r| r.workspace_error.as_ref()) {
            issues.push(error.clone());
        }
        ComponentTooltip {
            name: self.runner.name.clone(),
            status: self.connection_label().into(),
            status_color: match self.connection {
                ConnectionState::Online if self.runner.resources.as_ref().is_some_and(|r| r.workspace_error.is_some())
                    || !self.runner.issues.is_empty() => self.icon_color(),
                ConnectionState::Online => GREEN,
                ConnectionState::Suspect => AMBER,
                ConnectionState::Unreachable => MUTED,
            },
            version: format!("{} · {}", version_text(Some(&self.runner.version), None),
                design::runner_role_label(self.runner.no_intents())),
            sync: if self.show_sync { sync.into() } else { String::new() },
            resources: resource_lines(self.runner.resources.as_ref(), self.online()),
            activity,
            notes: issues.join("\n"),
        }
    }

    fn icon_color(&self) -> Color32 {
        // Runner health is global. Project checkout state belongs only to the
        // separate sync bar and must not recolor the same runner per window.
        match self.connection {
            ConnectionState::Unreachable => return MUTED,
            ConnectionState::Suspect => return AMBER,
            ConnectionState::Online => {}
        }
        if self.runner.resources.as_ref().is_some_and(|r| r.workspace_error.is_some()) {
            RED
        } else if let Some((_, color)) = crate::infrastructure::runner_issue_status(&self.runner.issues) {
            color
        } else if self.working() {
            BLUE
        } else if matches!(self.runner.opencode, OpenCodeStatus::Unsupported { .. }) {
            RED
        } else if self.runner.opencode == OpenCodeStatus::Unavailable {
            // Health probes repeat automatically; this is not stopped recovery.
            AMBER
        } else if self.runner.opencode == OpenCodeStatus::NotConfigured {
            AMBER
        } else {
            GREEN
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SyncBar { Unknown, Current, Syncing, Technical, Failed, Action }

pub(crate) fn pulse_color(ctx: &egui::Context, color: Color32) -> Color32 {
    if ctx.style().animation_time == 0.0 { return color; }
    ctx.request_repaint_after(std::time::Duration::from_millis(32));
    let wave = ctx.input(|i| (i.time * std::f64::consts::TAU / 1.4).cos()) as f32;
    color.gamma_multiply(0.72 + 0.28 * wave)
}

impl SyncBar {
    fn color(self, ctx: &egui::Context) -> Color32 {
        match self {
            Self::Unknown => MUTED.gamma_multiply(0.5),
            Self::Current => GREEN,
            Self::Syncing => pulse_color(ctx, BLUE),
            Self::Failed => RED,
            Self::Action => crate::app::PURPLE,
            Self::Technical => AMBER,
        }
    }
}

pub(crate) struct HeaderItem {
    icon: &'static str,
    icon_color: Color32,
    pulse_icon: bool,
    detail_color: Color32,
    sync: Option<SyncBar>,
    name: Arc<Galley>,
    detail: Arc<Galley>,
    tooltip: ComponentTooltip,
}

/// Header components share one compact, passive information layout.
struct ComponentTooltip {
    name: String,
    status: String,
    status_color: Color32,
    version: String,
    sync: String,
    resources: Vec<String>,
    activity: String,
    notes: String,
}

fn resource_lines(usage: Option<&factory_core::resources::ResourceUsage>, online: bool) -> Vec<String> {
    usage.filter(|usage| usage.valid()).map(|usage|
        crate::infrastructure::resource_display(Some(usage), online).lines.into_iter()
            .filter(|line| !line.is_empty()).collect()).unwrap_or_default()
}

impl ComponentTooltip {
    fn plain_text(&self) -> String {
        let mut text = [&self.name, &self.status, &self.version].into_iter()
            .filter(|text| !text.is_empty()).cloned().collect::<Vec<_>>().join("\n");
        for body in self.sections() {
            if !body.is_empty() { text.push_str(&format!("\n\n{body}")); }
        }
        text
    }

    fn sections(&self) -> [String; 4] {
        [
            self.sync.clone(),
            self.resources.join("\n"),
            self.activity.clone(),
            self.notes.clone(),
        ]
    }

    fn ui(&self, ui: &mut egui::Ui) {
        ui.set_max_width((ui.ctx().content_rect().width() - 32.0).clamp(64.0, 440.0));
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Label::new(egui::RichText::new(&self.name)
                .family(egui::FontFamily::Name("factory-bold".into())).strong()).wrap());
            design::compact_status_pill(ui, &self.status, self.status_color, ui.available_width().max(80.0));
        });
        if !self.version.is_empty() {
            ui.add(egui::Label::new(egui::RichText::new(&self.version).small().color(MUTED)).wrap());
        }
        for body in self.sections() {
            if body.is_empty() { continue; }
            ui.add_space(8.0);
            ui.add(egui::Label::new(body).wrap());
        }
    }

    fn show(&self, response: egui::Response) -> egui::Response {
        response.on_hover_ui(|ui| self.ui(ui))
    }
}

pub(crate) fn header_runners(ui: &egui::Ui, app: &App, project: Option<ProjectId>) -> Vec<(RunnerId, HeaderItem)> {
    runners(app, project).map(|details| {
        let color = if details.online() { ui.visuals().text_color() } else { MUTED };
        let name = design::faded_single_line(ui, design::single_line_title(&details.runner.name),
            FontId::proportional(12.0), color, 120.0);
        let detail = HeaderItem::line(ui, version_text(Some(&details.runner.version), None), 11.0, MUTED, 120.0);
        let sync = match details.sync.filter(|_| details.online()) {
            Some(RunnerSync::Syncing) => SyncBar::Syncing,
            Some(RunnerSync::Current) => SyncBar::Current,
            Some(RunnerSync::Pending | RunnerSync::Blocked) => SyncBar::Technical,
            _ => SyncBar::Unknown,
        };
        (details.runner.id, HeaderItem { icon: details.icon(), icon_color: details.icon_color(), detail_color: MUTED,
             pulse_icon: details.working(),
            sync: project.map(|_| sync), name, detail, tooltip: details.tooltip() })
    }).collect()
}

fn factory_sync(app: &App, project: Option<ProjectId>) -> SyncBar {
    let Some(project) = project.filter(|_| app.online) else {
        return SyncBar::Unknown;
    };
    let Some(state) = presence_project(app, project) else { return SyncBar::Unknown; };
    if state.conflicted {
        SyncBar::Technical
    } else if app.header_presence.iter().flat_map(|presence| &presence.runners).any(|runner|
        !app.runner_removed(runner.id) && runner.connection == ConnectionState::Online
            && runner_project_sync(app, runner, project) == Some(RunnerSync::Syncing)) {
        SyncBar::Syncing
    } else if state.head.is_some() {
        SyncBar::Current
    } else {
        SyncBar::Unknown
    }
}

pub(crate) fn header_factory(ui: &egui::Ui, app: &App, project: Option<ProjectId>, status: &str, color: Color32, width: f32) -> HeaderItem {
    let detail = app.snapshot.as_ref().filter(|_| app.online).map_or_else(|| status.to_owned(),
        |snapshot| version_text(Some(&snapshot.server_version), None));
    let sync = factory_sync(app, project);
    let sync_text = match sync {
        SyncBar::Current => crate::tr!("Factory-Stand bestätigt"),
        SyncBar::Failed => crate::tr!("Sync fehlgeschlagen"),
        SyncBar::Syncing => crate::tr!("Sync läuft"),
        SyncBar::Action => crate::tr!("Zielbranch wird abgeglichen"),
        SyncBar::Technical => crate::tr!("Wartet auf Integration"),
        SyncBar::Unknown => crate::tr!("Abgleich ausstehend"),
    };
    let detail_color = if app.online { MUTED } else { color };
    let activity = runners(app, None).filter(|runner| runner.online()).fold(Activity::default(), |mut total, runner| {
        total.running += runner.activity.running;
        total.waiting += runner.activity.waiting;
        total.queued += runner.activity.queued;
        total
    });
    let tooltip = ComponentTooltip {
        name: "Factory".into(), status: status.into(),
        status_color: if app.online { GREEN } else if app.connecting { BLUE } else { MUTED },
        version: app.snapshot.as_ref().map(|s| version_text(Some(&s.server_version), None)).unwrap_or_default(),
        sync: if project.is_some() && app.online { sync_text.into() } else { String::new() },
        resources: resource_lines(app.snapshot.as_ref().and_then(|s| s.server_resources.as_ref()), app.online),
        activity: if activity.running + activity.waiting + activity.queued > 0 { activity.text() } else { String::new() },
        notes: String::new(),
    };
    HeaderItem::new(ui, icons::FACTORY, color, project.map(|_| sync), "Factory", (&detail, detail_color), width, tooltip)
}

pub(crate) fn header_personal(ui: &egui::Ui, app: &App, project: &Project, width: f32) -> HeaderItem {
    let name = crate::tr!("Lokale Kopie");
    let (sync, status) = crate::project_sync_view::personal_status(app, project.id);
    let scope = &project.name;
    let icon_color = if sync == SyncBar::Current { GREEN } else { MUTED };
    HeaderItem::new(ui, icons::HARD_DRIVE, icon_color, Some(sync), name, (scope, MUTED), width,
        ComponentTooltip {
            name: name.into(),
            status: match sync {
                SyncBar::Current => crate::tr!("Bereit"),
                SyncBar::Syncing => crate::tr!("Sync läuft"),
                SyncBar::Failed => crate::tr!("Fehler"),
                SyncBar::Action => crate::tr!("Handlungsbedarf"),
                _ if !app.online => crate::tr!("Offline"),
                _ => crate::tr!("Wartend"),
            }.into(),
            status_color: match sync {
                SyncBar::Current => GREEN, SyncBar::Syncing => BLUE, SyncBar::Failed => RED,
                SyncBar::Action => crate::app::PURPLE, SyncBar::Technical => AMBER, SyncBar::Unknown => MUTED,
            },
            version: String::new(), sync: status.into(), resources: Vec::new(),
            activity: String::new(), notes: scope.clone(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{backend::Event, persistence::LocalCopy};
    use factory_protocol::DesktopPresence;

    #[test]
    fn runner_role_icons_in_headers_follow_capability_not_location_or_health() {
        for location in [factory_core::RunnerLocation::Local,factory_core::RunnerLocation::Server] {
            for no_intents in [false,true] {
                for online in [false,true] {
                    let mut app=crate::tests::fixture();
                    app.online=online;
                    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
                    let runner=&mut snapshot.runners[0];
                    runner.location=location;
                    runner.capabilities=if no_intents {
                        vec![factory_protocol::NO_INTENTS_CAPABILITY.into()]
                    } else { vec![] };
                    let expected=if no_intents {icons::CHAT_CIRCLE_TEXT} else {icons::CPU};
                    let details=runners(&app,None).next().unwrap();
                    assert_eq!(details.icon(),expected);
                    assert!(details.tooltip().plain_text().contains(design::runner_role_label(no_intents)));
                    let ctx=app.backend.context().clone();
                    let frame=ctx.run(Default::default(),|ctx| {
                        egui::CentralPanel::default().show(ctx,|ui| {
                            let (_,item)=header_runners(ui,&app,None).remove(0);
                            assert_eq!(item.icon,expected);
                            assert!(!item.name.job.text.contains(design::runner_role_label(no_intents)));
                            assert!(!item.detail.job.text.contains(design::runner_role_label(no_intents)));
                            item.show(ui);
                        });
                    });
                    assert!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
                        egui::Shape::Text(text) if text.galley.job.text==expected)));
                }
            }
        }
    }

    #[test]
    fn personal_header_icon_is_green_only_for_a_current_local_copy() {
        let mut app = crate::tests::fixture();
        let project = app.project().unwrap().clone();
        let head = "a".repeat(40);
        let path = "local-copy".to_owned();
        app.settings.local_copies.push(LocalCopy {
            import_existing: false, server: app.server.clone(), project: project.id, path: path.clone(),
        });
        app.backend.emit_for_test(Event::Presence(DesktopPresence {
            runner_work: None, server_resources: None, instances: vec![], clients: vec![],
            runners: vec![], runner_activity: None,
            project_sync: Some([(project.id, project_sync::HeaderProject {
                head: Some(head.clone()), ..Default::default()
            })].into()),
        }));
        app.receive();
        let ctx = egui::Context::default();
        let mut check = |phase, commit, online, expected_sync, expected_color| {
            app.online = online;
            app.local_copy_status.insert(project.id, project_sync::TargetReport {auto_submit_at_ms:None,
                name: "Local".into(), path: path.clone(), commit, phase,
            });
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let item = header_personal(ui, &app, &project, 120.0);
                    assert_eq!(item.icon, icons::HARD_DRIVE);
                    assert_eq!(item.sync, Some(expected_sync));
                    assert_eq!(item.icon_color, expected_color);
                });
            });
        };
        use project_sync::TargetPhase;
        check(TargetPhase::Current, Some(head.clone()), true, SyncBar::Current, GREEN);
        check(TargetPhase::Current, Some("b".repeat(40)), true, SyncBar::Technical, MUTED);
        check(TargetPhase::Current, None, true, SyncBar::Technical, MUTED);
        check(TargetPhase::Syncing, Some(head.clone()), true, SyncBar::Syncing, MUTED);
        check(TargetPhase::LocalChanges, Some(head.clone()), true, SyncBar::Action, MUTED);
        check(TargetPhase::Unavailable, Some(head.clone()), true, SyncBar::Failed, MUTED);
        check(TargetPhase::Current, Some(head), false, SyncBar::Unknown, MUTED);
    }

    #[test]
    fn component_tooltips_keep_status_version_sync_resources_and_optional_activity_separate() {
        let mut app = crate::tests::fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.commands.clear();
        snapshot.questions.clear();
        snapshot.runners[0].release_running = false;
        snapshot.runners[0].project_sync_status.clear();
        let details = runners(&app, None).next().unwrap();
        let info = details.tooltip();
        assert_eq!(info.status_color, GREEN);
        assert!(info.activity.is_empty());
        assert!(info.sync.is_empty());
        assert!(info.resources.is_empty());
        assert!(!info.plain_text().contains(crate::tr!("Aktion")));
        assert!(!info.plain_text().contains(crate::tr!("Leerlauf")));
        app.online = false;
        assert_eq!(runners(&app, None).next().unwrap().tooltip().status_color, MUTED);
        let ctx = egui::Context::default();
        app.connecting = true;
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let info = header_factory(ui, &app, None, connecting_label(), BLUE, 120.0).tooltip;
                assert_eq!(info.status_color, BLUE);
                assert!(!info.version.is_empty());
                assert!(info.activity.is_empty());
                let project = app.project().unwrap();
                let personal = header_personal(ui, &app, project, 120.0).tooltip;
                assert!(personal.version.is_empty());
                assert!(personal.resources.is_empty());
                assert!(!personal.sync.is_empty());
            });
        });
    }

    #[test]
    fn component_tooltip_layout_keeps_only_component_name_bold_without_section_headings() {
        for width in [280.0, 900.0] {
            let ctx = egui::Context::default();
            crate::app::configure_style(&ctx);
            let info = ComponentTooltip {
                name: "Test Runner".into(), status: "Online".into(), status_color: GREEN,
                version: "v1.2.3".into(), sync: "Sync aktuell".into(),
                resources: vec!["CPU 12 % · Host 30 %".into(), "RAM 358 MiB".into()],
                activity: "Reviewer".into(), notes: "Example notice".into(),
            };
            let draw = |ctx: &egui::Context| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    info.ui(ui);
                    assert!(ui.min_rect().right() <= width);
                });
            };
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 600.0))),
                ..Default::default()
            }, draw);
            let output = ctx.run(Default::default(), draw);
            let text: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t), _ => None,
            }).collect();
            let find = |label: &str| *text.iter().find(|t| t.galley.text() == label).unwrap();
            let title = find("Test Runner");
            let version = find("v1.2.3");
            let status = find("Online");
            assert!(status.pos.x > title.pos.x);
            assert!(version.pos.y > title.pos.y);
            assert!(find("Sync aktuell").pos.y > version.pos.y);
            assert!(version.galley.job.sections.iter().all(|s| s.format.color == MUTED));
            assert!(version.galley.job.sections[0].format.font_id.size < title.galley.job.sections[0].format.font_id.size);
            let mut previous = version;
            assert!(title.galley.job.sections.iter().all(|s| s.format.font_id.family
                == egui::FontFamily::Name("factory-bold".into())));
            for heading in [crate::tr!("Sync"), crate::tr!("Ressourcen"), crate::tr!("Aktivität"), crate::tr!("Hinweise")] {
                assert!(!text.iter().any(|t| t.galley.text() == heading));
                assert!(!info.plain_text().lines().any(|line| line == heading));
            }
            for body in info.sections() {
                let body = find(&body);
                assert!(body.pos.y >= previous.pos.y + previous.galley.size().y + 8.0);
                assert!(body.galley.job.sections.iter().all(|s| s.format.font_id.family
                    != title.galley.job.sections[0].format.font_id.family));
                previous = body;
            }
            assert_eq!(info.plain_text(),
                "Test Runner\nOnline\nv1.2.3\n\nSync aktuell\n\nCPU 12 % · Host 30 %\nRAM 358 MiB\n\nReviewer\n\nExample notice");
        }
    }

    #[test]
    fn component_tooltip_omits_empty_sections_in_visible_and_accessible_content() {
        let info = ComponentTooltip {
            name: "Factory".into(), status: "Online".into(), status_color: GREEN,
            version: "v1.2.3".into(), sync: String::new(), resources: Vec::new(),
            activity: String::new(), notes: String::new(),
        };
        assert_eq!(info.plain_text(), "Factory\nOnline\nv1.2.3");
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| info.ui(ui));
        });
        for shape in output.shapes {
            if let egui::Shape::Text(text) = shape.shape {
                assert!(![crate::tr!("Sync"), crate::tr!("Ressourcen"), crate::tr!("Aktivität"), crate::tr!("Hinweise")]
                    .contains(&text.galley.text()));
            }
        }
    }

    #[test]
    fn component_resources_reuse_infrastructure_and_never_present_offline_samples_as_live() {
        let usage = factory_core::resources::ResourceUsage {
            logical_cpus: None, captured_unix_ms: 1000, host_cpu_percent: Some(30.0),
            host_memory_used_bytes: 6 * 1024 * 1024 * 1024,
            host_memory_total_bytes: 16 * 1024 * 1024 * 1024,
            process_cpu_percent: Some(12.0), process_memory_bytes: 358 * 1024 * 1024,
            own_process_memory_bytes: Some(98 * 1024 * 1024),
            workspace_error: None,
        };
        assert_eq!(resource_lines(Some(&usage), true),
            crate::infrastructure::resource_display(Some(&usage), true).lines);
        assert_eq!(resource_lines(Some(&usage), false), [crate::tr!("CPU / RAM: Stand veraltet")]);
        assert!(resource_lines(None, true).is_empty());
    }

    #[test]
    fn runner_header_work_survives_synchronization_without_using_scoped_commands() {
        let mut app = crate::tests::fixture();
        let mut overview = (**app.snapshot.as_ref().unwrap()).clone();
        overview.questions.clear();
        overview.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        let mut sync = overview.clone();
        sync.commands.clear();
        sync.tickets.clear();
        let runner = overview.runners[0].id;
        let mut presence = DesktopPresence {
            runner_work: Some([(runner, vec![RunnerWork {
                kind: "run_agent".into(), role: Some("reviewer".into()), project: "Other project".into(),
                intent_key: Some("OTHER-42".into()), title: Some("Read me".into()),
            }])].into()),
            runners: overview.runners.clone(), server_resources: None, instances: vec![], clients: vec![],
            project_sync: None, runner_activity: Some([(runner, RunnerActivity { running: 1, waiting: 0, queued: 0 })].into()),
        };
        app.backend.emit_for_test(Event::Presence(presence.clone()));
        for (page, snapshot) in [(crate::model::Page::Overview, overview.clone()),
            (crate::model::Page::Synchronization, sync), (crate::model::Page::Overview, overview)] {
            app.set_page(page);
            app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
            app.receive();
            let details = runners(&app, app.settings.project).next().unwrap();
            assert!(details.working());
            assert_eq!(details.activity.running, 1);
            assert_eq!(runner_work_lines(&app, runner, None), ["Reviewer · Other project · OTHER-42 · Read me"]);
        }

        // An authoritative empty map stops the pulse even if the Overview is still stale.
        presence.runner_activity.as_mut().unwrap().clear();
        presence.runner_work.as_mut().unwrap().clear();
        app.backend.emit_for_test(Event::Presence(presence));
        app.receive();
        assert!(!runners(&app, app.settings.project).next().unwrap().working());
        assert_eq!(runner_work_lines(&app, runner, None), [crate::tr!("Keine laufenden Tätigkeiten.")]);
    }

    #[test]
    fn counts_only_presence_shows_the_selected_runners_running_agents_from_infrastructure() {
        let mut app = crate::tests::fixture();
        let mut infrastructure = (**app.snapshot.as_ref().unwrap()).clone();
        let runner = infrastructure.runners[0].id;
        infrastructure.questions.clear();
        let command = &mut infrastructure.commands[0];
        command.runner_id = runner;
        command.kind = CommandKind::RunAgent;
        command.state = CommandState::Accepted;
        command.intent_key = Some("OTHER-42".into());
        command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        let mut other = command.clone();
        other.runner_id = RunnerId::new();
        let mut waiting = command.clone();
        waiting.agent_progress.as_mut().unwrap().phase = AgentPhase::WaitingInput;
        infrastructure.commands = vec![other, waiting, command.clone()];
        app.header_presence = Some(HeaderPresence {
            runners: infrastructure.runners.clone(), projects: None, work: None,
            activity: Some([(runner, RunnerActivity { running: 1, ..Default::default() })].into()),
        });
        app.snapshot = None; // A Synchronization view need not have command context.
        assert!(needs_runner_work_fallback(&app, runner));
        assert_eq!(runner_work_lines(&app, runner, None), [crate::tr!("Laufende Agentenaufträge werden geladen …")]);
        let work: Vec<_> = legacy_agent_work(&infrastructure, runner).map(|(_, work)| work).collect();
        assert_eq!(work.len(), 1);
        assert_eq!(work[0].intent_key.as_deref(), Some("OTHER-42"));
        assert!(runner_work_lines(&app, runner, Some(&Ok(work)))[0].contains("OTHER-42"));
        assert_eq!(runner_work_lines(&app, runner, Some(&Ok(vec![]))),
            [crate::tr!("Für die vollständige Auftragsliste ist ein Factory-Server-Update erforderlich.")]);
        app.header_presence.as_mut().unwrap().work = Some(BTreeMap::new());
        assert!(!needs_runner_work_fallback(&app, runner));
    }

    #[test]
    fn runner_header_icon_pulses_only_during_online_work() {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let icon_at = |app: &App, time| {
            let mut bounds = egui::Rect::NOTHING;
            let frame = ctx.run(egui::RawInput { time: Some(time), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    bounds = header_runners(ui, app, app.settings.project)[0].1.show(ui).rect;
                });
            });
            let color = frame.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == design::RUNNER_ICON =>
                    Some(text.galley.job.sections[0].format.color),
                _ => None,
            }).expect("runner icon is painted");
            (bounds, color)
        };

        let (bounds, waiting_color) = icon_at(&app, 0.0);
        assert_eq!(icon_at(&app, 0.7), (bounds, waiting_color));

        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        assert_eq!(icon_at(&app, 1.4), (bounds, BLUE));
        assert_eq!(icon_at(&app, 2.1), (bounds, BLUE.gamma_multiply(0.44)));

        app.online = false;
        assert_eq!(icon_at(&app, 3.5).1, MUTED);
        app.online = true;
        let animation_time = ctx.style().animation_time;
        ctx.style_mut(|style| style.animation_time = 0.0);
        assert_eq!(icon_at(&app, 4.9), (bounds, BLUE));

        ctx.style_mut(|style| style.animation_time = animation_time);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
        assert_eq!(icon_at(&app, 6.3), (bounds, GREEN));
    }

    #[test]
    fn runner_header_pulses_for_a_release_independent_of_intent_commands() {
        let mut app = crate::tests::fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.commands.clear();
        let mut runners = snapshot.runners.clone();
        let assigned = runners[0].id;
        let idle = RunnerId::new();
        runners.push(RunnerView { id: idle, ..runners[0].clone() });
        runners[0].release_running = true;
        runners[0].opencode = OpenCodeStatus::Unavailable;
        let release = DesktopPresence {
            runner_work: None,
            server_resources: None, instances: vec![], clients: vec![], runners, project_sync: None, runner_activity: None,
        };
        app.backend.emit_for_test(Event::Presence(release.clone()));
        app.receive();

        let ctx = app.backend.context().clone();
        let check = |app: &App, active| {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let header = header_runners(ui, app, Some(ProjectId::new()));
                    let assigned = &header.iter().find(|(id, _)| *id == assigned).unwrap().1;
                    let idle = &header.iter().find(|(id, _)| *id == idle).unwrap().1;
                    assert_eq!(assigned.pulse_icon, active);
                    assert!(!idle.pulse_icon);
                    if active {
                        assert_eq!(assigned.icon_color, BLUE);
                        assert!(assigned.tooltip.plain_text().contains(crate::tr!("Release läuft")));
                    }
                });
            });
        };
        check(&app, true);
        assert!(runner_work_lines(&app, assigned, None).iter().any(|line| line == crate::tr!("Release läuft")));
        assert!(!runner_work_lines(&app, idle, None).iter().any(|line| line == crate::tr!("Release läuft")));
        app.online = false;
        check(&app, false);
        assert_eq!(runner_work_lines(&app, assigned, None), [crate::tr!("Keine Verbindung zur Factory.")]);
        app.online = true;

        let mut finished = release;
        finished.runners[0].release_running = false;
        app.backend.emit_for_test(Event::Presence(finished));
        app.receive();
        check(&app, false);
    }

    #[test]
    fn unreachable_runner_header_is_gray_even_with_cached_work_and_errors() {
        let mut app = crate::tests::fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let runner = &mut snapshot.runners[0];
        runner.connection = ConnectionState::Unreachable;
        runner.release_running = true;
        runner.opencode = OpenCodeStatus::Unsupported { version: "0.0".into() };
        runner.issues = vec![factory_protocol::RunnerIssue {
            retrying: Some(false), operation: "Command 123".into(), message: "Workspace storage full".into(),
        }];
        let details = runners(&app, app.settings.project).next().unwrap();
        assert_eq!(details.icon_color(), MUTED);
        assert_eq!(details.tooltip().status_color, MUTED);
        assert_eq!(details.connection_label(), crate::tr!("Offline"));
        assert!(!details.working());
    }

    #[test]
    fn runner_header_never_flashes_red_during_automatic_recovery() {
        let mut app = crate::tests::fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.commands.clear();
        snapshot.runners[0].opencode = OpenCodeStatus::Ready { version: "1.0".into() };
        let read = |app: &App| runners(app, None).next().unwrap().icon_color();
        for retrying in [None, Some(true)] {
            for operation in ["Command receive", "Command wait 123", "Command 123"] {
                for _ in 0..10 {
                    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues = vec![
                        factory_protocol::RunnerIssue { operation: operation.into(),
                            message: "Factory nicht erreichbar".into(), retrying }
                    ];
                    assert_eq!(read(&app), AMBER);
                    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues.clear();
                    assert_ne!(read(&app), RED);
                }
            }
        }
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].opencode = OpenCodeStatus::Unavailable;
        assert_eq!(read(&app), AMBER);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].opencode =
            OpenCodeStatus::Unsupported { version: "0.0".into() };
        assert_eq!(read(&app), RED);
    }

    #[test]
    fn runner_header_health_is_global_while_sync_bars_remain_project_scoped() {
        let mut app = crate::tests::fixture();
        let current = app.settings.project.unwrap();
        let pending = ProjectId::new();
        let blocked = ProjectId::new();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.commands.clear();
        let mut presence = DesktopPresence {
            runner_work: Some(BTreeMap::new()), server_resources: None, instances: vec![], clients: vec![],
            runners: snapshot.runners.clone(), runner_activity: Some(BTreeMap::new()),
            project_sync: Some([(blocked, project_sync::HeaderProject {
                conflicted: true, ..Default::default()
            })].into()),
        };
        let runner = &mut presence.runners[0];
        runner.connection = ConnectionState::Online;
        runner.opencode = OpenCodeStatus::Ready { version: "1.0".into() };
        runner.issues.clear();
        runner.resources = None;
        runner.release_running = false;
        runner.project_sync = None;
        runner.project_sync_status = [
            (current, project_sync::ProjectStatus { confirmed: true, ..Default::default() }),
            (pending, project_sync::ProjectStatus::default()),
            (blocked, project_sync::ProjectStatus::default()),
        ].into();
        let runner_id = runner.id;
        let ctx = app.backend.context().clone();
        for (connection, runtime, issue, expected) in [
            (ConnectionState::Online, OpenCodeStatus::Ready { version: "1.0".into() }, None, GREEN),
            (ConnectionState::Online, OpenCodeStatus::Unavailable, None, AMBER),
            (ConnectionState::Online, OpenCodeStatus::NotConfigured, None, AMBER),
            (ConnectionState::Online, OpenCodeStatus::Unsupported { version: "0.0".into() }, None, RED),
            (ConnectionState::Online, OpenCodeStatus::Ready { version: "1.0".into() }, Some(false), RED),
            (ConnectionState::Online, OpenCodeStatus::Ready { version: "1.0".into() }, Some(true), AMBER),
            (ConnectionState::Suspect, OpenCodeStatus::Ready { version: "1.0".into() }, None, AMBER),
            (ConnectionState::Unreachable, OpenCodeStatus::Ready { version: "1.0".into() }, None, MUTED),
        ] {
            presence.runners[0].connection = connection;
            presence.runners[0].opencode = runtime;
            presence.runners[0].issues = issue.into_iter().map(|retrying| factory_protocol::RunnerIssue {
                retrying: Some(retrying), operation: "Command".into(), message: "Storage unavailable".into(),
            }).collect();
            app.backend.emit_for_test(Event::Presence(presence.clone()));
            app.receive();
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for (project, sync) in [
                        (None, None),
                        (Some(current), Some(SyncBar::Current)),
                        (Some(pending), Some(SyncBar::Technical)),
                        (Some(blocked), Some(SyncBar::Technical)),
                    ] {
                        let (_, item) = header_runners(ui, &app, project).into_iter()
                            .find(|(id, _)| *id == runner_id).unwrap();
                        assert_eq!(item.icon_color, expected, "project {project:?}");
                        assert!(!item.pulse_icon);
                        assert_eq!(item.sync, if connection == ConnectionState::Online { sync }
                            else { project.map(|_| SyncBar::Unknown) });
                    }
                });
            });
        }
    }

    #[test]
    fn runner_header_delivery_wait_clears_on_fresh_presence_and_preserves_real_failures() {
        let mut app = crate::tests::fixture();
        let mut presence = DesktopPresence {
            runner_work: None, server_resources: None, instances: vec![], clients: vec![],
            runners: app.snapshot.as_ref().unwrap().runners.clone(), project_sync: None, runner_activity: None,
        };
        presence.runners[0].issues = vec![factory_protocol::RunnerIssue {
            retrying: None,
            operation: "Result delivery 123".into(), message: "Factory nicht erreichbar".into(),
        }];
        app.backend.emit_for_test(Event::Presence(presence.clone()));
        app.receive();
        let read = |app: &App| {
            let details = runners(app, app.settings.project).next().unwrap();
            (details.icon_color(), details.tooltip().plain_text())
        };
        assert_eq!(read(&app).0, AMBER);
        assert!(read(&app).1.contains(crate::tr!("Ergebnisübertragung ausstehend")));
        presence.runners[0].issues.push(factory_protocol::RunnerIssue {
            retrying: Some(false),
            operation: "Command 456".into(), message: "Workspace storage full".into(),
        });
        app.backend.emit_for_test(Event::Presence(presence.clone()));
        app.receive();
        assert_eq!(read(&app).0, RED);
        presence.runners[0].issues.clear();
        app.backend.emit_for_test(Event::Presence(presence));
        app.receive();
        assert_ne!(read(&app).0, AMBER);
        assert!(!read(&app).1.contains(crate::tr!("Ergebnisübertragung ausstehend")));
    }

    #[test]
    fn runner_header_marks_a_checkpoint_and_sync_in_another_project() {
        let mut app = crate::tests::fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.tickets.clear();
        snapshot.questions.clear();
        let command = &mut snapshot.commands[0];
        command.kind = factory_core::CommandKind::Checkpoint;
        command.agent_progress = None;
        let id = snapshot.runners[0].id;
        snapshot.runners[0].opencode = OpenCodeStatus::Unavailable;

        let read = |app: &App| {
            let details = runners(app, app.settings.project).next().unwrap();
            (details.working(), details.icon_color(), details.tooltip().plain_text())
        };
        let (working, color, _) = read(&app);
        assert!(working);
        assert_eq!(color, BLUE);

        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.commands[0].state = CommandState::Succeeded;
        assert!(!read(&app).0);

        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.runners[0].project_sync_status.insert(ProjectId::new(), project_sync::ProjectStatus {
            syncing: true, ..Default::default()
        });
        let (working, color, tooltip) = read(&app);
        assert!(working);
        assert_eq!(color, BLUE);
        assert!(tooltip.contains(crate::tr!("Sync läuft")));
        assert!(runner_work_lines(&app, id, None).iter().any(|line| line == crate::tr!("Sync läuft")));
        app.online = false;
        assert!(!read(&app).0);
    }

    #[test]
    fn header_sync_survives_view_snapshots_without_mixing_projects() {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let other = ProjectId::new();
        let head = "a".repeat(40);
        let mut overview = (**app.snapshot.as_ref().unwrap()).clone();
        overview.server_capabilities.push(factory_protocol::desktop_reads::CAPABILITY.into());
        overview.project_sync.insert(project, project_sync::State { head: Some(head.clone()), ..Default::default() });
        let mut intent = overview.clone();
        intent.project_sync.clear();
        intent.runners[0].project_sync = None;
        let mut runners = overview.runners.clone();
        // The global aggregate must not change the selected project's indicators.
        runners[0].project_sync = Some(project_sync::RunnerStatus { projects: 2, behind: 1, syncing: true, blocked: 0 });
        runners[0].project_sync_status.insert(project, project_sync::ProjectStatus {
            applied: Some(head.clone()), confirmed: true, ..Default::default()
        });
        runners[0].project_sync_status.insert(other, project_sync::ProjectStatus { syncing: true, ..Default::default() });
        let mut presence = DesktopPresence {
            runner_work: None,
            server_resources: None, instances: vec![], clients: vec![], runners, runner_activity: None,
            project_sync: Some([
                (project, project_sync::HeaderProject { head: Some(head.clone()),
                    integration: project_sync::IntegrationActivity {
                        waiting: 1, working: true, blocked: true, ..Default::default()
                    }, ..Default::default() }),
                (other, project_sync::HeaderProject { head: Some(head.clone()), conflicted: true, ..Default::default() }),
            ].into()),
        };
        for id in [project, other] {
            app.settings.local_copies.push(LocalCopy { import_existing: false, server: app.server.clone(), project: id, path: id.to_string() });
            app.local_copy_status.insert(id, project_sync::TargetReport {auto_submit_at_ms:None,
                name: "Local".into(), path: id.to_string(), commit: Some(head.clone()), phase: project_sync::TargetPhase::Current,
            });
        }
        app.backend.emit_for_test(Event::Presence(presence.clone()));
        for (in_intent, snapshot) in [(false, overview.clone()), (true, intent), (false, overview)] {
            if in_intent {
                app.view_intent_question(&snapshot, &snapshot.tickets[0], &snapshot.commands[0]);
                assert!(app.active_tab > 0);
            } else {
                app.active_tab = 0;
            }
            app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
            app.receive();
            let active = header_project(&app).map(|p| p.id);
            assert_eq!(active, Some(project));
            assert_eq!(factory_sync(&app, active), SyncBar::Current);
            assert_eq!(crate::project_sync_view::personal_status(&app, project).0, SyncBar::Current);
            assert_eq!(super::runners(&app, active).next().unwrap().sync, Some(RunnerSync::Current));
        }

        assert_eq!(factory_sync(&app, Some(other)), SyncBar::Technical);
        assert_eq!(crate::project_sync_view::personal_status(&app, other).0, SyncBar::Action);
        assert_eq!(super::runners(&app, Some(other)).next().unwrap().sync, Some(RunnerSync::Blocked));
        presence.project_sync.as_mut().unwrap().get_mut(&other).unwrap().conflicted = false;
        app.backend.emit_for_test(Event::Presence(presence));
        app.receive();
        assert_eq!(factory_sync(&app, Some(other)), SyncBar::Syncing);
        assert_eq!(factory_sync(&app, Some(project)), SyncBar::Current);
        assert_eq!(factory_sync(&app, None), SyncBar::Unknown);
        assert_eq!(super::runners(&app, None).next().unwrap().sync, None);
        app.online = false;
        assert_eq!(factory_sync(&app, Some(project)), SyncBar::Unknown);
        assert_eq!(crate::project_sync_view::personal_status(&app, project).0, SyncBar::Unknown);
    }
}

impl HeaderItem {
    const TEXT_INSET: f32 = 29.0;
    pub(crate) const MIN_WIDTH: f32 = Self::TEXT_INSET + 6.0;

    fn line(ui: &egui::Ui, text: String, size: f32, color: Color32, max_width: f32) -> Arc<Galley> {
        ui.painter().layout_job(design::elided_text_job(text, FontId::proportional(size), color, max_width, 1))
    }

    fn new(ui: &egui::Ui, icon: &'static str, icon_color: Color32, sync: Option<SyncBar>,
        name: &str, (detail, detail_color): (&str, Color32), width: f32, tooltip: ComponentTooltip) -> Self {
        let text_width = (width - Self::MIN_WIDTH).max(0.0);
        Self { icon, icon_color, pulse_icon: false, detail_color, sync, tooltip,
            name: Self::line(ui, name.into(), 12.0, ui.visuals().text_color(), text_width),
            detail: Self::line(ui, detail.into(), 11.0, detail_color, text_width),
        }
    }

    pub(crate) fn width(&self) -> f32 {
        Self::MIN_WIDTH + self.name.size().x.max(self.detail.size().x).ceil()
    }


    pub(crate) fn show(&self, ui: &mut egui::Ui) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(self.width(), design::ICON_BUTTON_SIZE), egui::Sense::click(),
        );
        if response.hovered() || response.has_focus() || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 4, design::HOVER_FILL);
        }
        let y = rect.center().y - (self.name.size().y + self.detail.size().y) / 2.0;
        let icon_x = rect.left() + 14.0;
        let line_center = if self.sync.is_some() { y + self.name.size().y / 2.0 } else { rect.center().y };
        let icon_color = if self.pulse_icon && ui.is_rect_visible(rect) {
            pulse_color(ui.ctx(), self.icon_color)
        } else {
            self.icon_color
        };
        ui.painter().text(
            egui::pos2(icon_x, line_center), egui::Align2::CENTER_CENTER,
            self.icon, FontId::proportional(18.0), icon_color,
        );
        if let Some(sync) = self.sync {
            let bar = egui::Rect::from_center_size(egui::pos2(icon_x, rect.bottom() - 9.0), egui::vec2(16.0, 4.0));
            ui.painter().rect_filled(bar, 2, sync.color(ui.ctx()));
        }
        let x = rect.left() + Self::TEXT_INSET;
        let text_painter = ui.painter().with_clip_rect(rect);
        text_painter.galley(egui::pos2(x, y), self.name.clone(), ui.visuals().text_color());
        text_painter.galley(egui::pos2(x, y + self.name.size().y), self.detail.clone(), self.detail_color);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, self.tooltip.plain_text()));
        self.tooltip.show(response.on_hover_cursor(egui::CursorIcon::PointingHand))
    }
}

pub(crate) fn internet_link_badge(
    ui: &egui::Ui,
    painter: &egui::Painter,
    center: egui::Pos2,
    id: egui::Id,
) {
    let badge = egui::Rect::from_center_size(center, egui::Vec2::splat(30.0));
    painter.circle_filled(center, 15.0, ui.visuals().window_fill());
    painter.text(
        center, egui::Align2::CENTER_CENTER, INTERNET_ICON,
        egui::FontId::proportional(22.0), BLUE,
    );
    let response = ui.interact(badge, id, egui::Sense::hover()).on_hover_text(internet_tooltip());
    response.widget_info(|| egui::WidgetInfo::labeled(
        egui::WidgetType::Label, true, internet_tooltip()));
}

pub fn show(ui: &mut egui::Ui, app: &mut App) {
    graph(ui, app.online, app.connecting, via_internet(app));
    ui.separator();
    egui::Grid::new("connection-info-details")
        .num_columns(2)
        .spacing([20.0, 12.0])
        .show(ui, |ui| {
            for (name, value) in [
                ("Server", app.server.clone()),
                (
                    crate::tr!("Verbindung"),
                    if app.online {
                        crate::tr!("Verbunden").into()
                    } else if app.connecting {
                        connecting_label().into()
                    } else {
                        crate::tr!("Nicht verbunden").into()
                    },
                ),
                (
                    crate::tr!("Serverversion"),
                    app.snapshot
                        .as_ref()
                        .map_or_else(|| crate::tr!("Unbekannt").into(), |s| s.server_version.clone()),
                ),
                (
                    crate::tr!("Offene Zustellungen"),
                    app.settings
                        .pending
                        .iter()
                        .filter(|p| p.server == app.server)
                        .count()
                        .to_string(),
                ),
            ] {
                ui.label(egui::RichText::new(name).color(MUTED));
                ui.add(egui::Label::new(value).wrap());
                ui.end_row();
            }
            if let Some(access) = &app.access {
                ui.label(egui::RichText::new(crate::tr!("Zugriff")).color(MUTED));
                ui.label(format!("{:?}", access.role));
                ui.end_row();
            }
        });
}

pub fn actions(ui: &mut egui::Ui, app: &mut App) {
    ui.horizontal(|ui| {
        if app.connection_active() {
            let disconnect = ui.button(crate::tr!("Trennen"));
            #[cfg(test)]
            ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-connection-disconnect"), disconnect.rect));
            if disconnect.clicked() {
                app.disconnect();
            }
        }
    });
}

fn graph(ui: &mut egui::Ui, connected: bool, connecting: bool, internet: bool) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 160.0),
        egui::Sense::hover(),
    );
    let width = rect.width() / 2.0;
    let nodes = [
        (
            egui_phosphor::regular::DESKTOP,
            crate::tr!("Dieser Desktop"),
            crate::tr!("Bereit").to_string(),
            BLUE,
        ),
        (
            egui_phosphor::regular::HARD_DRIVES,
            crate::tr!("Factory-Server"),
            if connected {
                crate::tr!("Verbunden").into()
            } else if connecting {
                connecting_label().into()
            } else {
                crate::tr!("Nicht verbunden").into()
            },
            if connected { GREEN } else if connecting { BLUE } else { MUTED },
        ),
    ];
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let centers: [egui::Pos2; 2] = std::array::from_fn(|i| {
        egui::pos2(rect.left() + width * (i as f32 + 0.5), rect.top() + 42.0)
    });
    for i in 0..1 {
        let color = if connected {
            GREEN
        } else {
            MUTED.gamma_multiply(0.5)
        };
        painter.line_segment(
            [
                centers[i] + egui::vec2(34.0, 0.0),
                centers[i + 1] - egui::vec2(34.0, 0.0),
            ],
            egui::Stroke::new(2.0_f32, color),
        );
    }
    if internet {
        let center = centers[0].lerp(centers[1], 0.5);
        internet_link_badge(ui, &painter, center, ui.id().with("internet-link"));
    }
    for (i, (icon, name, status, color)) in nodes.into_iter().enumerate() {
        painter.rect_filled(
            egui::Rect::from_center_size(centers[i], egui::vec2(56.0, 56.0)),
            12,
            color.gamma_multiply(0.13),
        );
        painter.text(
            centers[i],
            egui::Align2::CENTER_CENTER,
            icon,
            egui::FontId::proportional(30.0),
            color,
        );
        painter.text(
            centers[i] + egui::vec2(0.0, 44.0),
            egui::Align2::CENTER_CENTER,
            name,
            egui::FontId::proportional(14.0),
            ui.visuals().text_color(),
        );
        painter.text(
            centers[i] + egui::vec2(0.0, 68.0),
            egui::Align2::CENTER_CENTER,
            status,
            egui::FontId::proportional(12.0),
            color,
        );
    }
}
