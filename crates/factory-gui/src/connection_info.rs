//! Connection overview using only already observed status, never credentials.
use crate::{
    app::{App, AMBER, BLUE, GREEN, MUTED, RED},
    design,
    infrastructure::{version_text, Activity},
};
use egui::{Color32, FontId, Galley};
use egui_phosphor::regular as icons;
use factory_core::{ConnectionState, OpenCodeStatus, Project, ProjectId, RunnerId};
#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/connection_info/support/imports_10.rs"
));
pub(crate) use factory_protocol::network::public_peer;
use factory_protocol::{project_sync, RunnerActivity, RunnerView, RunnerWork};
use std::collections::BTreeMap;
use std::sync::Arc;

pub(crate) fn via_internet(app: &App) -> bool {
    app.online
        && (app.server_peer.is_some_and(public_peer)
            || app
                .internet_tunnel_endpoint
                .as_ref()
                .is_some_and(|endpoint| endpoint == app.server.trim_end_matches('/')))
}

pub(crate) const INTERNET_ICON: &str = egui_phosphor::regular::GLOBE;

pub(crate) fn internet_tooltip() -> &'static str {
    crate::tr!("Verbindung zur Factory übers Internet")
}

pub(crate) fn connecting_label() -> &'static str {
    crate::tr!("Verbindung wird aufgebaut...")
}

pub(crate) struct HeaderPresence {
    pub connected_desktops: Option<Vec<factory_core::RequestId>>,
    pub runners: Vec<RunnerView>,
    pub projects: Option<BTreeMap<ProjectId, project_sync::HeaderProject>>,
    pub activity: Option<BTreeMap<RunnerId, RunnerActivity>>,
    pub work: Option<BTreeMap<RunnerId, Vec<RunnerWork>>>,
}

fn runner_work_label(work: &RunnerWork) -> String {
    let task = match work.kind.as_str() {
        "run_agent" => work
            .role
            .as_deref()
            .and_then(factory_core::factory_agent_name)
            .unwrap_or_else(|| match work.role.as_deref() {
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

pub(crate) fn runner_work_lines(app: &App, id: RunnerId) -> Vec<String> {
    if !app.online {
        return vec![crate::tr!("Keine Verbindung zur Factory.").into()];
    }
    let Some(details) = runners(app, None).find(|details| details.runner.id == id) else {
        return vec![crate::tr!("Der Runner ist noch nicht verbunden.").into()];
    };
    if !details.online() {
        return vec![match details.connection {
            ConnectionState::Suspect => crate::tr!("Wartet auf Runner-Rückmeldung"),
            _ => crate::tr!("Runner nicht erreichbar"),
        }
        .into()];
    }
    let mut lines = Vec::new();
    if details.runner.release_running {
        lines.push(crate::tr!("Release läuft").into());
    }
    if details.runner.syncing() {
        lines.push(crate::tr!("Sync läuft").into());
    }
    let presence = app.header_presence.as_ref();
    if let Some(work) = presence.and_then(|presence| presence.work.as_ref()) {
        lines.extend(work.get(&id).into_iter().flatten().map(runner_work_label));
    }
    if lines.is_empty() {
        lines.push(crate::tr!("Keine laufenden Tätigkeiten.").into());
    }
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
        app.available_projects()
            .iter()
            .find(|project| project.id == tab.project)
    } else {
        app.project()
    }
}

fn presence_project(app: &App, project: ProjectId) -> Option<&project_sync::HeaderProject> {
    app.header_presence
        .as_ref()?
        .projects
        .as_ref()?
        .get(&project)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RunnerSync {
    Current,
    Syncing,
    AutoSubmit,
    Pending,
    Blocked,
}

fn runner_project_sync(app: &App, runner: &RunnerView, project: ProjectId) -> Option<RunnerSync> {
    let status = runner.project_sync_status.get(&project);
    let blocked = presence_project(app, project).is_some_and(|s| s.conflicted)
        || crate::project_sync_view::state(app, project).is_some_and(|s| {
            !s.conflict.is_empty() || s.blocked.contains_key(&runner.id.to_string())
        });
    Some(if blocked {
        RunnerSync::Blocked
    } else if status.is_some_and(|s| s.syncing) {
        RunnerSync::Syncing
    } else if status.is_some_and(|s| s.repair_pending) {
        RunnerSync::Pending
    } else if crate::project_sync_view::runner_auto_submit(app, project, runner.id) {
        RunnerSync::AutoSubmit
    } else if status?.confirmed {
        RunnerSync::Current
    } else {
        RunnerSync::Pending
    })
}

fn runners(app: &App, project: Option<ProjectId>) -> impl Iterator<Item = RunnerDetails<'_>> {
    let snapshot = app.snapshot.as_deref();
    let observed = app.header_presence.as_ref();
    let runners = observed
        .map(|p| p.runners.as_slice())
        .or_else(|| snapshot.map(|s| s.runners.as_slice()))
        .unwrap_or_default();
    let activity = observed.and_then(|presence| presence.activity.as_ref());
    runners
        .iter()
        .filter(move |runner| !app.runner_removed(runner.id))
        .map(move |runner| RunnerDetails {
            runner,
            show_sync: project.is_some(),
            sync: project.and_then(|id| runner_project_sync(app, runner, id)),
            connection: if app.online {
                runner.connection
            } else {
                ConnectionState::Unreachable
            },
            activity: if let Some(activity) = activity {
                let RunnerActivity {
                    running,
                    waiting,
                    queued,
                } = activity.get(&runner.id).copied().unwrap_or_default();
                Activity {
                    running,
                    waiting,
                    queued,
                }
            } else {
                // Legacy presence does not include global command counts.
                snapshot
                    .map(|s| {
                        Activity::from_commands(
                            s,
                            s.commands.iter().filter(|c| c.runner_id == runner.id),
                        )
                    })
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

    fn icon(&self) -> &'static str {
        design::runner_icon(self.runner.no_intents())
    }

    fn connection_label(&self) -> &'static str {
        match self.connection {
            ConnectionState::Online => "Online",
            ConnectionState::Suspect | ConnectionState::Unreachable => crate::tr!("Offline"),
        }
    }

    fn metadata(&self) -> String {
        let version = version_text(Some(&self.runner.version), None);
        format!(
            "{}\n{version} · {}",
            self.runner.name,
            self.connection_label()
        )
    }

    fn opencode_issue(&self) -> Option<&'static str> {
        if !self.online() {
            return None;
        }
        match self.runner.opencode {
            OpenCodeStatus::Ready { .. } => None,
            OpenCodeStatus::Unavailable => Some(crate::tr!("OpenCode: nicht erreichbar")),
            OpenCodeStatus::Unsupported { .. } => {
                Some(crate::tr!("OpenCode: Version nicht unterstützt"))
            }
            OpenCodeStatus::NotConfigured => Some(crate::tr!("OpenCode: nicht eingerichtet")),
        }
    }

    fn tooltip(&self) -> ComponentTooltip {
        let sync = match self.sync {
            Some(RunnerSync::Current) if self.online() => crate::tr!("Sync aktuell"),
            Some(RunnerSync::Current) => crate::tr!("Sync zuletzt aktuell"),
            Some(RunnerSync::Syncing) if self.online() => crate::tr!("Sync läuft"),
            Some(RunnerSync::AutoSubmit) if self.online() => {
                crate::tr!("Lokale Änderungen – warte auf automatische Übernahme")
            }
            Some(RunnerSync::Blocked) => crate::tr!("Sync blockiert"),
            _ if self.online() => crate::tr!("Abgleich ausstehend"),
            _ => crate::tr!("Offline"),
        };
        let mut activity = Vec::new();
        if self.runner.release_running {
            activity.push(crate::tr!("Release läuft").into());
        }
        if self.runner.syncing() && (!self.show_sync || self.sync != Some(RunnerSync::Syncing)) {
            activity.push(crate::tr!("Sync läuft").into());
        }
        if self.activity.running + self.activity.waiting + self.activity.queued > 0 {
            activity.push(self.activity.text());
        }
        let activity = activity.join(" · ");
        let activity = if self.online() || activity.is_empty() {
            activity
        } else {
            crate::tr!("{activity} (letzter Stand)", activity = activity)
        };
        ComponentTooltip {
            name: self.runner.name.clone(),
            status: self.connection_label().into(),
            status_color: self.icon_color(),
            version: format!(
                "{} · {}",
                version_text(Some(&self.runner.version), None),
                design::runner_role_label(self.runner.no_intents())
            ),
            sync: if self.show_sync {
                sync.into()
            } else {
                String::new()
            },
            resources: resource_lines(self.runner.resources.as_ref(), self.online()),
            activity,
            notes: self.opencode_issue().unwrap_or_default().into(),
        }
    }

    fn icon_color(&self) -> Color32 {
        // Availability, Git synchronization and operational diagnostics are
        // independent signals. Only the server's transport state colors the icon.
        match self.connection {
            ConnectionState::Online => GREEN,
            ConnectionState::Suspect | ConnectionState::Unreachable => MUTED,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SyncBar {
    Unknown,
    Current,
    Syncing,
    AutoSubmit,
    Technical,
    Failed,
    Action,
}

pub(crate) fn pulse_color(ctx: &egui::Context, color: Color32) -> Color32 {
    if !crate::design::animations_enabled(ctx) {
        return color;
    }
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
            Self::AutoSubmit => BLUE,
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

fn resource_lines(
    usage: Option<&factory_core::resources::ResourceUsage>,
    online: bool,
) -> Vec<String> {
    usage
        .filter(|usage| usage.valid())
        .map(|usage| {
            crate::infrastructure::resource_display(Some(usage), online)
                .lines
                .into_iter()
                .filter(|line| !line.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

impl ComponentTooltip {
    fn plain_text(&self) -> String {
        let mut text = [&self.name, &self.status, &self.version]
            .into_iter()
            .filter(|text| !text.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        for body in self.sections() {
            if !body.is_empty() {
                text.push_str(&format!("\n\n{body}"));
            }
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
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&self.name)
                        .family(egui::FontFamily::Name("factory-bold".into()))
                        .strong(),
                )
                .wrap(),
            );
            design::compact_status_pill(
                ui,
                &self.status,
                self.status_color,
                ui.available_width().max(80.0),
            );
        });
        if !self.version.is_empty() {
            ui.add(
                egui::Label::new(egui::RichText::new(&self.version).small().color(MUTED)).wrap(),
            );
        }
        for body in self.sections() {
            if body.is_empty() {
                continue;
            }
            ui.add_space(8.0);
            ui.add(egui::Label::new(body).wrap());
        }
    }

    fn show(&self, response: egui::Response) -> egui::Response {
        response.on_hover_ui(|ui| self.ui(ui))
    }
}

pub(crate) fn header_runners(
    ui: &egui::Ui,
    app: &App,
    project: Option<ProjectId>,
) -> Vec<(RunnerId, HeaderItem)> {
    runners(app, project)
        .map(|details| {
            let color = if details.online() {
                ui.visuals().text_color()
            } else {
                MUTED
            };
            let name = design::faded_single_line(
                ui,
                design::single_line_title(&details.runner.name),
                FontId::proportional(12.0),
                color,
                120.0,
            );
            let detail = HeaderItem::line(
                ui,
                version_text(Some(&details.runner.version), None),
                11.0,
                MUTED,
                120.0,
            );
            let sync = match details.sync.filter(|_| details.online()) {
                Some(RunnerSync::Syncing) => SyncBar::Syncing,
                Some(RunnerSync::AutoSubmit) => SyncBar::AutoSubmit,
                Some(RunnerSync::Current) => SyncBar::Current,
                Some(RunnerSync::Pending | RunnerSync::Blocked) => SyncBar::Technical,
                _ => SyncBar::Unknown,
            };
            (
                details.runner.id,
                HeaderItem {
                    icon: details.icon(),
                    icon_color: details.icon_color(),
                    detail_color: MUTED,
                    pulse_icon: false,
                    sync: project.map(|_| sync),
                    name,
                    detail,
                    tooltip: details.tooltip(),
                },
            )
        })
        .collect()
}

fn factory_sync(app: &App, project: Option<ProjectId>) -> SyncBar {
    let Some(project) = project.filter(|_| app.online) else {
        return SyncBar::Unknown;
    };
    let Some(state) = presence_project(app, project) else {
        return SyncBar::Unknown;
    };
    if state.conflicted {
        SyncBar::Technical
    } else if app
        .header_presence
        .iter()
        .flat_map(|presence| &presence.runners)
        .any(|runner| {
            !app.runner_removed(runner.id)
                && runner.connection == ConnectionState::Online
                && runner_project_sync(app, runner, project) == Some(RunnerSync::Syncing)
        })
    {
        SyncBar::Syncing
    } else if state.head.is_some() {
        SyncBar::Current
    } else {
        SyncBar::Unknown
    }
}

pub(crate) fn header_factory(
    ui: &egui::Ui,
    app: &App,
    project: Option<ProjectId>,
    status: &str,
    color: Color32,
    width: f32,
) -> HeaderItem {
    let detail = app.snapshot.as_ref().filter(|_| app.online).map_or_else(
        || status.to_owned(),
        |snapshot| version_text(Some(&snapshot.server_version), None),
    );
    let sync = factory_sync(app, project);
    let sync_text = match sync {
        SyncBar::Current => crate::tr!("Factory-Stand bestätigt"),
        SyncBar::Failed => crate::tr!("Sync fehlgeschlagen"),
        SyncBar::Syncing => crate::tr!("Sync läuft"),
        SyncBar::AutoSubmit => crate::tr!("Lokale Änderungen – warte auf automatische Übernahme"),
        SyncBar::Action => crate::tr!("Zielbranch wird abgeglichen"),
        SyncBar::Technical => crate::tr!("Wartet auf Integration"),
        SyncBar::Unknown => crate::tr!("Abgleich ausstehend"),
    };
    let detail_color = if app.online { MUTED } else { color };
    let activity = runners(app, None).filter(|runner| runner.online()).fold(
        Activity::default(),
        |mut total, runner| {
            total.running += runner.activity.running;
            total.waiting += runner.activity.waiting;
            total.queued += runner.activity.queued;
            total
        },
    );
    let tooltip = ComponentTooltip {
        name: "Factory".into(),
        status: status.into(),
        status_color: if app.online {
            GREEN
        } else if app.connecting {
            BLUE
        } else {
            MUTED
        },
        version: app
            .snapshot
            .as_ref()
            .map(|s| version_text(Some(&s.server_version), None))
            .unwrap_or_default(),
        sync: if project.is_some() && app.online {
            sync_text.into()
        } else {
            String::new()
        },
        resources: resource_lines(
            app.snapshot
                .as_ref()
                .and_then(|s| s.server_resources.as_ref()),
            app.online,
        ),
        activity: if activity.running + activity.waiting + activity.queued > 0 {
            activity.text()
        } else {
            String::new()
        },
        notes: String::new(),
    };
    HeaderItem::new(
        ui,
        icons::FACTORY,
        color,
        project.map(|_| sync),
        "Factory",
        (&detail, detail_color),
        width,
        tooltip,
    )
}

pub(crate) fn header_personal(
    ui: &egui::Ui,
    app: &App,
    project: &Project,
    width: f32,
) -> HeaderItem {
    let name = crate::tr!("Lokale Kopie");
    let (sync, status) = crate::project_sync_view::personal_status(app, project.id);
    let scope = &project.name;
    let icon_color = if sync == SyncBar::Current {
        GREEN
    } else {
        MUTED
    };
    HeaderItem::new(
        ui,
        icons::HARD_DRIVE,
        icon_color,
        Some(sync),
        name,
        (scope, MUTED),
        width,
        ComponentTooltip {
            name: name.into(),
            status: match sync {
                SyncBar::Current => crate::tr!("Bereit"),
                SyncBar::Syncing => crate::tr!("Sync läuft"),
                SyncBar::Failed => crate::tr!("Fehler"),
                SyncBar::Action => crate::tr!("Handlungsbedarf"),
                _ if !app.online => crate::tr!("Offline"),
                _ => crate::tr!("Wartend"),
            }
            .into(),
            status_color: match sync {
                SyncBar::Current => GREEN,
                SyncBar::Syncing | SyncBar::AutoSubmit => BLUE,
                SyncBar::Failed => RED,
                SyncBar::Action => crate::app::PURPLE,
                SyncBar::Technical => AMBER,
                SyncBar::Unknown => MUTED,
            },
            version: String::new(),
            sync: status.into(),
            resources: Vec::new(),
            activity: String::new(),
            notes: scope.clone(),
        },
    )
}

#[cfg(test)]
#[path = "../tests/unit/connection_info/tests.rs"]
mod tests;

mod header_item;

pub(crate) fn internet_link_badge(
    ui: &egui::Ui,
    painter: &egui::Painter,
    center: egui::Pos2,
    id: egui::Id,
) {
    let badge = egui::Rect::from_center_size(center, egui::Vec2::splat(30.0));
    painter.circle_filled(center, 15.0, ui.visuals().window_fill());
    painter.text(
        center,
        egui::Align2::CENTER_CENTER,
        INTERNET_ICON,
        egui::FontId::proportional(22.0),
        BLUE,
    );
    let response = ui
        .interact(badge, id, egui::Sense::hover())
        .on_hover_text(internet_tooltip());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Label, true, internet_tooltip())
    });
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
                    app.snapshot.as_ref().map_or_else(
                        || crate::tr!("Unbekannt").into(),
                        |s| s.server_version.clone(),
                    ),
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
            ui.ctx().data_mut(|data| {
                data.insert_temp(egui::Id::new("test-connection-disconnect"), disconnect.rect)
            });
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
            if connected {
                GREEN
            } else if connecting {
                BLUE
            } else {
                MUTED
            },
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
