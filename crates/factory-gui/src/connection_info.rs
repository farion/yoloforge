//! Connection overview using only already observed status, never credentials.
use crate::{
    app::{App, AMBER, BLUE, GREEN, MUTED},
    design,
    dialogs::Dialog,
    infrastructure::{runner_sync, version_text, Activity},
};
use egui::{Color32, FontId, Galley};
use egui_phosphor::regular as icons;
use factory_core::{CommandState, ConnectionState, RunnerLocation};
use factory_protocol::RunnerView;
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

fn runners(app: &App) -> impl Iterator<Item = RunnerDetails<'_>> {
    app.snapshot.iter().flat_map(|snapshot| {
        snapshot.runners.iter().filter(|runner| !app.runner_removed(runner.id)).map(|runner| {
            RunnerDetails {
                runner,
                online: app.online && runner.connection == ConnectionState::Online,
                activity: Activity::from_commands(snapshot, snapshot.commands.iter().filter(|c|
                    c.runner_id == runner.id && matches!(c.state, CommandState::Pending | CommandState::Accepted))),
            }
        })
    })
}

struct RunnerDetails<'a> {
    runner: &'a RunnerView,
    online: bool,
    activity: Activity,
}

impl RunnerDetails<'_> {
    fn icon(&self) -> &'static str {
        match self.runner.location {
            RunnerLocation::Local => icons::DESKTOP,
            RunnerLocation::Server => icons::CLOUD,
        }
    }

    fn tooltip(&self) -> String {
        let version = version_text(Some(&self.runner.version), None);
        let connection = if self.online { "Online" } else { crate::tr!("Offline") };
        let sync = runner_sync(self.runner.project_sync, self.online).0;
        let activity = self.activity.text();
        let activity = if self.online { activity } else {
            crate::tr!("{activity} (letzter Stand)", activity = activity)
        };
        let details = crate::tr!("Sync: {sync}\nAktivität: {activity}", sync = sync, activity = activity);
        format!("{}\n{version} · {connection}\n{details}", self.runner.name)
    }

    fn sync_marker(&self) -> Option<(&'static str, Color32)> {
        let sync = self.runner.project_sync?;
        if sync.projects == 0 { return None; }
        let (icon, color) = if sync.syncing {
            (icons::ARROWS_CLOCKWISE, BLUE)
        } else if sync.behind > 0 {
            (icons::WARNING, AMBER)
        } else {
            return None;
        };
        Some((icon, if self.online { color } else { MUTED }))
    }
}

pub(crate) struct HeaderRunner<'a> {
    details: RunnerDetails<'a>,
    name: Arc<Galley>,
    version: Arc<Galley>,
}

pub(crate) fn header_runners<'a>(ui: &egui::Ui, app: &'a App) -> Vec<HeaderRunner<'a>> {
    runners(app).map(|details| {
        let color = if details.online { ui.visuals().text_color() } else { MUTED };
        let name = design::faded_single_line(ui, design::single_line_title(&details.runner.name),
            FontId::proportional(12.0), color, HeaderRunner::TEXT_MAX_WIDTH);
        let version = ui.painter().layout_job(design::elided_text_job(
            version_text(Some(&details.runner.version), None), FontId::proportional(11.0), MUTED,
            HeaderRunner::TEXT_MAX_WIDTH, 1,
        ));
        HeaderRunner { details, name, version }
    }).collect()
}

impl HeaderRunner<'_> {
    const TEXT_MAX_WIDTH: f32 = 120.0;
    const TEXT_INSET: f32 = 32.0;

    pub(crate) fn width(&self) -> f32 {
        Self::TEXT_INSET + self.name.size().x.max(self.version.size().x).min(Self::TEXT_MAX_WIDTH).ceil()
    }

    pub(crate) fn show(&self, ui: &mut egui::Ui) {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(self.width(), design::ICON_BUTTON_SIZE), egui::Sense::hover(),
        );
        let color = if self.details.online { ui.visuals().text_color() } else { MUTED };
        let glyph = |pos, text, size, color| {
            ui.painter().text(pos, egui::Align2::CENTER_CENTER, text, FontId::proportional(size), color);
        };
        let center = rect.center().y;
        glyph(egui::pos2(rect.left() + 10.0, center), self.details.icon(), 20.0, color);
        if let Some((icon, color)) = self.details.sync_marker() {
            glyph(egui::pos2(rect.left() + 23.0, center - 7.0), icon, 11.0, color);
        }
        let activity = &self.details.activity;
        let activity_center = egui::pos2(rect.left() + 23.0, center + 7.0);
        if activity.running > 0 {
            design::paint_gear(ui, activity_center, 11.0, if self.details.online { BLUE } else { MUTED },
                design::gear_angle(ui, self.details.online && ui.is_rect_visible(rect)));
        } else if activity.waiting > 0 || activity.queued > 0 {
            glyph(activity_center, icons::CLOCK, 11.0, MUTED);
        }
        let x = rect.left() + Self::TEXT_INSET;
        let y = center - (self.name.size().y + self.version.size().y) / 2.0;
        let text_painter = ui.painter().with_clip_rect(rect);
        text_painter.galley(egui::pos2(x, y), self.name.clone(), color);
        text_painter.galley(egui::pos2(x, y + self.name.size().y), self.version.clone(), MUTED);
        let tooltip = self.details.tooltip();
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &tooltip));
        response.on_hover_text(tooltip);
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-header-runner", self.details.runner.id)), rect));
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
    let mut runners = runners(app).peekable();
    if runners.peek().is_some() {
        ui.separator();
        ui.label(egui::RichText::new("Runner").strong());
        for runner in runners {
            ui.add(egui::Label::new(runner.tooltip()).wrap());
        }
    }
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
