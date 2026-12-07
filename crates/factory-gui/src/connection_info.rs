//! Connection overview using only already observed status, never credentials.
use crate::{
    app::{App, AMBER, BLUE, GREEN, MUTED, RED},
    design,
    dialogs::Dialog,
    infrastructure::{runner_sync, version_text, Activity},
};
use egui::{Color32, FontId, Galley};
use egui_phosphor::regular as icons;
use factory_core::{CommandState, ConnectionState, OpenCodeStatus, ProjectId, RunnerId, RunnerLocation};
use factory_protocol::{project_sync, RunnerView};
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
}

fn runners(app: &App) -> impl Iterator<Item = RunnerDetails<'_>> {
    app.snapshot.iter().flat_map(move |snapshot| {
        let observed = app.header_presence.as_ref();
        let runners = observed.map_or(&snapshot.runners, |presence| &presence.runners);
        let global = observed.is_some() || !snapshot.server_capabilities.iter()
            .any(|capability| capability == factory_protocol::desktop_reads::CAPABILITY);
        runners.iter().filter(move |runner| !app.runner_removed(runner.id)).map(move |runner| {
            RunnerDetails {
                runner,
                sync: if global { runner.project_sync } else { None },
                connection: if app.online { runner.connection } else { ConnectionState::Unreachable },
                activity: Activity::from_commands(snapshot, snapshot.commands.iter().filter(|c|
                    c.runner_id == runner.id && matches!(c.state, CommandState::Pending | CommandState::Accepted))),
            }
        })
    })
}

struct RunnerDetails<'a> {
    runner: &'a RunnerView,
    sync: Option<project_sync::RunnerStatus>,
    connection: ConnectionState,
    activity: Activity,
}

impl RunnerDetails<'_> {
    fn online(&self) -> bool {
        self.connection == ConnectionState::Online
    }

    fn icon(&self) -> &'static str {
        match self.runner.location {
            RunnerLocation::Local => icons::DESKTOP,
            RunnerLocation::Server => icons::CLOUD,
        }
    }

    fn tooltip(&self) -> String {
        let version = version_text(Some(&self.runner.version), None);
        let connection = match self.connection {
            ConnectionState::Online => "Online",
            ConnectionState::Suspect => crate::tr!("Wartet auf Runner-Rückmeldung"),
            ConnectionState::Unreachable => crate::tr!("Offline"),
        };
        let sync = runner_sync(self.sync, self.online()).0;
        let activity = self.activity.text();
        let activity = if self.online() { activity } else {
            crate::tr!("{activity} (letzter Stand)", activity = activity)
        };
        let details = crate::tr!("Sync: {sync}\nAktivität: {activity}", sync = sync, activity = activity);
        let mut tooltip = format!("{}\n{version} · {connection}\n{details}", self.runner.name);
        if self.online() {
            let issue = match self.runner.opencode {
                OpenCodeStatus::Ready { .. } => None,
                OpenCodeStatus::Unavailable => Some(crate::tr!("OpenCode: nicht erreichbar")),
                OpenCodeStatus::Unsupported { .. } => Some(crate::tr!("OpenCode: Version nicht unterstützt")),
                OpenCodeStatus::NotConfigured => Some(crate::tr!("OpenCode: nicht eingerichtet")),
            };
            if let Some(issue) = issue {
                tooltip.push('\n');
                tooltip.push_str(issue);
            }
        }
        tooltip
    }

    fn icon_color(&self) -> Color32 {
        match self.connection {
            ConnectionState::Unreachable => return MUTED,
            ConnectionState::Suspect => return AMBER,
            ConnectionState::Online => {}
        }
        let sync = self.sync.unwrap_or_default();
        if sync.blocked > 0 || matches!(self.runner.opencode,
            OpenCodeStatus::Unavailable | OpenCodeStatus::Unsupported { .. })
        {
            RED
        } else if self.activity.running > 0 || sync.syncing {
            BLUE
        } else if sync.behind > 0 || self.runner.opencode == OpenCodeStatus::NotConfigured {
            AMBER
        } else {
            GREEN
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SyncBar { Unknown, Current, Syncing, Technical, Failed, Action }

fn pulse_color(ctx: &egui::Context, color: Color32) -> Color32 {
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
            Self::Action => AMBER,
            Self::Technical => crate::app::PURPLE,
        }
    }
}

pub(crate) struct HeaderItem {
    icon: &'static str,
    icon_color: Color32,
    pulse_icon: bool,
    detail_color: Color32,
    sync: SyncBar,
    name: Arc<Galley>,
    detail: Arc<Galley>,
    tooltip: String,
}

pub(crate) fn header_runners(ui: &egui::Ui, app: &App) -> Vec<(RunnerId, HeaderItem)> {
    runners(app).map(|details| {
        let color = if details.online() { ui.visuals().text_color() } else { MUTED };
        let name = design::faded_single_line(ui, design::single_line_title(&details.runner.name),
            FontId::proportional(12.0), color, 120.0);
        let detail = HeaderItem::line(ui, version_text(Some(&details.runner.version), None), 11.0, MUTED, 120.0);
        let sync = match details.sync {
            Some(status) if details.online() && status.syncing => SyncBar::Syncing,
            Some(status) if details.online() && status.blocked > 0 => SyncBar::Technical,
            Some(status) if details.online() && status.projects > 0 && status.behind == 0 => SyncBar::Current,
            Some(status) if details.online() && status.projects > 0 => SyncBar::Technical,
            _ => SyncBar::Unknown,
        };
        (details.runner.id, HeaderItem { icon: details.icon(), icon_color: details.icon_color(), detail_color: MUTED,
            pulse_icon: details.online() && details.activity.running > 0,
            sync, name, detail, tooltip: details.tooltip() })
    }).collect()
}

fn factory_sync(app: &App) -> SyncBar {
    let Some(presence) = app.header_presence.as_ref().filter(|_| app.online) else {
        return SyncBar::Unknown;
    };
    let Some(projects) = &presence.projects else { return SyncBar::Unknown; };
    if projects.values().any(|state| state.integration.working) {
        SyncBar::Syncing
    } else if projects.values().any(|state| state.conflicted || state.integration.blocked || state.integration.waiting > 0) {
        SyncBar::Technical
    } else if presence.runners.iter().any(|runner| !app.runner_removed(runner.id)
        && runner.connection == ConnectionState::Online && runner.project_sync.is_some_and(|sync| sync.syncing)) {
        SyncBar::Syncing
    } else if !projects.is_empty() && projects.values().all(|state| state.head.is_some()) {
        SyncBar::Current
    } else {
        SyncBar::Unknown
    }
}

pub(crate) fn header_factory(ui: &egui::Ui, app: &App, status: &str, color: Color32, width: f32) -> HeaderItem {
    let detail = app.snapshot.as_ref().filter(|_| app.online).map_or_else(|| status.to_owned(),
        |snapshot| version_text(Some(&snapshot.server_version), None));
    let sync = factory_sync(app);
    let sync_text = match sync {
        SyncBar::Current => crate::tr!("Factory-Stand bestätigt"),
        SyncBar::Failed => crate::tr!("Sync fehlgeschlagen"),
        SyncBar::Syncing => crate::tr!("Sync läuft"),
        SyncBar::Action => crate::tr!("Zielbranch wird abgeglichen"),
        SyncBar::Technical => crate::tr!("Wartet auf Integration"),
        _ => crate::tr!("Sync-Status unbekannt"),
    };
    let title = crate::tr!("Verbindungsübersicht");
    let detail_color = if app.online { MUTED } else { color };
    let overview = if detail == status { status.to_owned() } else { format!("{detail}\n{status}") };
    HeaderItem::new(ui, icons::FACTORY, color, sync, "Factory", (&detail, detail_color), width,
        format!("Factory\n{overview}\n{sync_text}\n{title}"))
}

pub(crate) fn header_personal(ui: &egui::Ui, app: &App, width: f32) -> HeaderItem {
    let name = crate::tr!("Lokale Kopie");
    let (sync, status) = crate::project_sync_view::personal_status(app);
    let scope = crate::tr!("Projektübergreifend");
    HeaderItem::new(ui, icons::HARD_DRIVE, MUTED, sync, name, (scope, MUTED), width,
        format!("{name}\n{scope}\n{status}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{backend::Event, persistence::LocalCopy};
    use factory_core::AgentPhase;
    use factory_protocol::DesktopPresence;

    #[test]
    fn runner_header_icon_pulses_only_during_online_work() {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let icon_at = |app: &App, time| {
            let mut bounds = egui::Rect::NOTHING;
            let frame = ctx.run(egui::RawInput { time: Some(time), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    bounds = header_runners(ui, app)[0].1.show(ui).rect;
                });
            });
            let color = frame.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == icons::DESKTOP =>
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
    fn header_sync_survives_view_snapshots_and_tracks_global_updates() {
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
        runners[0].project_sync = Some(project_sync::RunnerStatus { projects: 2, behind: 1, syncing: true, blocked: 0 });
        let mut presence = DesktopPresence {
            server_resources: None, instances: vec![], clients: vec![], runners,
            project_sync: Some([
                (project, project_sync::HeaderProject { head: Some(head.clone()), ..Default::default() }),
                (other, project_sync::HeaderProject { head: Some(head.clone()), conflicted: true, ..Default::default() }),
            ].into()),
        };
        for id in [project, other] {
            app.settings.local_copies.push(LocalCopy { server: app.server.clone(), project: id, path: id.to_string() });
            app.local_copy_status.insert(id, project_sync::TargetReport {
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
            assert_eq!(factory_sync(&app), SyncBar::Technical);
            assert_eq!(crate::project_sync_view::personal_status(&app).0, SyncBar::Action);
            assert_eq!(super::runners(&app).next().unwrap().sync, presence.runners[0].project_sync);
        }

        presence.project_sync.as_mut().unwrap().get_mut(&other).unwrap().conflicted = false;
        app.backend.emit_for_test(Event::Presence(presence.clone()));
        app.receive();
        assert_eq!(factory_sync(&app), SyncBar::Syncing);
        assert_eq!(crate::project_sync_view::personal_status(&app).0, SyncBar::Current);

        presence.runners[0].project_sync.as_mut().unwrap().syncing = false;
        app.backend.emit_for_test(Event::Presence(presence));
        app.receive();
        assert_eq!(factory_sync(&app), SyncBar::Current);
        assert_eq!(crate::project_sync_view::personal_status(&app).0, SyncBar::Current);
        app.online = false;
        assert_eq!(factory_sync(&app), SyncBar::Unknown);
        assert_eq!(crate::project_sync_view::personal_status(&app).0, SyncBar::Unknown);
    }
}

impl HeaderItem {
    const TEXT_INSET: f32 = 29.0;
    pub(crate) const MIN_WIDTH: f32 = Self::TEXT_INSET + 6.0;

    fn line(ui: &egui::Ui, text: String, size: f32, color: Color32, max_width: f32) -> Arc<Galley> {
        ui.painter().layout_job(design::elided_text_job(text, FontId::proportional(size), color, max_width, 1))
    }

    fn new(ui: &egui::Ui, icon: &'static str, icon_color: Color32, sync: SyncBar,
        name: &str, (detail, detail_color): (&str, Color32), width: f32, tooltip: String) -> Self {
        let text_width = (width - Self::MIN_WIDTH).max(0.0);
        Self { icon, icon_color, pulse_icon: false, detail_color, sync, tooltip,
            name: Self::line(ui, name.into(), 12.0, ui.visuals().text_color(), text_width),
            detail: Self::line(ui, detail.into(), 11.0, detail_color, text_width),
        }
    }

    pub(crate) fn width(&self) -> f32 {
        Self::MIN_WIDTH + self.name.size().x.max(self.detail.size().x).ceil()
    }

    pub(crate) fn tooltip(&self) -> &str { &self.tooltip }

    pub(crate) fn show(&self, ui: &mut egui::Ui) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(self.width(), design::ICON_BUTTON_SIZE), egui::Sense::click(),
        );
        if response.hovered() || response.has_focus() || response.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 4, design::HOVER_FILL);
        }
        let y = rect.center().y - (self.name.size().y + self.detail.size().y) / 2.0;
        let icon_x = rect.left() + 14.0;
        let line_center = y + self.name.size().y / 2.0;
        let icon_color = if self.pulse_icon && ui.is_rect_visible(rect) {
            pulse_color(ui.ctx(), self.icon_color)
        } else {
            self.icon_color
        };
        ui.painter().text(
            egui::pos2(icon_x, line_center), egui::Align2::CENTER_CENTER,
            self.icon, FontId::proportional(18.0), icon_color,
        );
        let bar = egui::Rect::from_center_size(egui::pos2(icon_x, rect.bottom() - 9.0), egui::vec2(16.0, 4.0));
        ui.painter().rect_filled(bar, 2, self.sync.color(ui.ctx()));
        let x = rect.left() + Self::TEXT_INSET;
        let text_painter = ui.painter().with_clip_rect(rect);
        text_painter.galley(egui::pos2(x, y), self.name.clone(), ui.visuals().text_color());
        text_painter.galley(egui::pos2(x, y + self.name.size().y), self.detail.clone(), self.detail_color);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &self.tooltip));
        response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&self.tooltip)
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
                        "Offline".into()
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
        } else {
            let connect = ui.button(crate::tr!("Verbinden…"));
            #[cfg(test)]
            ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-connection-open"), connect.rect));
            if connect.clicked() {
                app.dialog = Some(Dialog::connection(app.server.clone()));
            }
            if ui.button(crate::tr!("Lokale Factory")).clicked() {
                app.backend.start_local();
                app.dialog = Some(Dialog::LocalFactory { starting: true });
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
            if connected { GREEN } else if connecting { BLUE } else { AMBER },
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
