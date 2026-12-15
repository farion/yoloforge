//! Progress follows real startup milestones, not elapsed-time estimates.
use crate::{app::{AMBER, BLUE, GREEN, MUTED, RED}, design};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Step {
    #[default]
    Environment,
    Server,
    Access,
    Runner,
    Connection,
}

impl Step {
    pub(crate) const ALL: [Self; 5] = [
        Self::Environment, Self::Server, Self::Access, Self::Runner, Self::Connection,
    ];

    fn label(self, done: bool) -> &'static str {
        match (self, done) {
            (Self::Environment, false) => crate::tr!("Lokale Umgebung vorbereiten"),
            (Self::Environment, true) => crate::tr!("Lokale Umgebung vorbereitet"),
            (Self::Server, false) => crate::tr!("Factory starten"),
            (Self::Server, true) => crate::tr!("Factory gestartet"),
            (Self::Access, false) => crate::tr!("Factory-Zugang prüfen"),
            (Self::Access, true) => crate::tr!("Factory erreichbar und Zugang bestätigt"),
            (Self::Runner, false) => crate::tr!("Lokalen Runner starten"),
            (Self::Runner, true) => crate::tr!("Lokaler Runner bereit"),
            (Self::Connection, false) => crate::tr!("Mit Factory verbinden"),
            (Self::Connection, true) => crate::tr!("Mit Factory verbunden"),
        }
    }

    fn detail(self) -> &'static str {
        match self {
            Self::Environment => crate::tr!("Arbeitsverzeichnis und lokalen Zugang vorbereiten."),
            Self::Server => crate::tr!("Lokalen Server starten und auf seine Antwort warten."),
            Self::Access => crate::tr!("Erreichbarkeit, Anmeldung und GUI-Kompatibilität prüfen."),
            Self::Runner => crate::tr!("Runner registrieren, starten und Bereitschaft prüfen."),
            Self::Connection => crate::tr!("Verbindung herstellen und den Factory-Stand laden."),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status { Pending, Active, Done, Warning, Failed }

#[derive(Default)]
pub(crate) struct Progress {
    pub(crate) current: Step,
    pub(crate) error: Option<String>,
    pub(crate) runner_warning: Option<String>,
    pub(crate) connected_at: Option<Instant>,
}

impl Progress {
    pub(crate) fn advance(&mut self, step: Step) {
        self.current = step;
    }

    pub(crate) fn fail(&mut self, error: String) {
        self.error = Some(error);
    }

    pub(crate) fn connected(&mut self) {
        self.current = Step::Connection;
        self.connected_at = Some(Instant::now());
    }

    fn status(&self, step: Step) -> Status {
        if step == Step::Runner && self.runner_warning.is_some() { Status::Warning }
        else if step == self.current && self.error.is_some() { Status::Failed }
        else if step < self.current || self.connected_at.is_some() { Status::Done }
        else if step == self.current { Status::Active }
        else { Status::Pending }
    }

    pub(crate) fn show_body(&self, ui: &mut egui::Ui, connection_error: Option<&str>) {
        let focus_step = if self.runner_warning.is_some() { Step::Runner } else { self.current };
        let visible_step = (focus_step as u8, self.error.is_some(), self.connected_at.is_some());
        let focus_id = ui.id().with("local-startup-visible-step");
        let focus_current = ui.ctx().data_mut(|data| {
            let changed = data.get_temp::<(u8, bool, bool)>(focus_id) != Some(visible_step);
            if !ui.is_sizing_pass() { data.insert_temp(focus_id, visible_step); }
            changed
        });
        let completed = Step::ALL.iter().filter(|&&step| self.status(step) == Status::Done).count();
        ui.label(egui::RichText::new(if self.connected_at.is_some() && self.runner_warning.is_some() {
            crate::tr!("Factory verbunden – der lokale Runner ist noch nicht bereit.")
        } else if self.connected_at.is_some() {
            crate::tr!("Deine Factory ist verbunden.")
        } else if self.error.is_some() {
            crate::tr!("Die lokale Factory konnte nicht vollständig gestartet werden.")
        } else {
            crate::tr!("Deine lokale Factory wird eingerichtet.")
        }).strong());
        ui.add_space(8.0);
        ui.add(egui::ProgressBar::new(completed as f32 / Step::ALL.len() as f32)
            .fill(GREEN).desired_width(ui.available_width()).desired_height(4.0));
        ui.small(crate::tr!("{done} von {total} Schritten abgeschlossen", done = completed, total = Step::ALL.len()));
        ui.add_space(12.0);
        for step in Step::ALL {
            let status = self.status(step);
            let color = match status {
                Status::Done => GREEN,
                Status::Active => BLUE,
                Status::Warning => AMBER,
                Status::Failed => RED,
                Status::Pending => MUTED,
            };
            let row = egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 6)).corner_radius(8)
                .fill(if status == Status::Active { BLUE.gamma_multiply(0.08) } else { egui::Color32::TRANSPARENT })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_top(|ui| {
                        if status == Status::Active {
                            ui.add(egui::Spinner::new().size(20.0).color(BLUE));
                        } else {
                            let glyph = match status {
                                Status::Done => egui_phosphor::regular::CHECK_CIRCLE,
                                Status::Warning => egui_phosphor::regular::WARNING_CIRCLE,
                                Status::Failed => egui_phosphor::regular::X_CIRCLE,
                                _ => egui_phosphor::regular::CIRCLE,
                            };
                            ui.label(egui::RichText::new(glyph).size(20.0).color(color));
                        }
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            let label = if status == Status::Warning {
                                crate::tr!("Lokaler Runner noch nicht bereit")
                            } else { step.label(status == Status::Done) };
                            ui.add(egui::Label::new(egui::RichText::new(label)
                                .color(if status == Status::Pending { MUTED } else { ui.visuals().text_color() })).wrap());
                            let detail = match status {
                                Status::Active => connection_error.filter(|_| step == Step::Connection).or(Some(step.detail())),
                                Status::Failed => self.error.as_deref(),
                                Status::Warning => self.runner_warning.as_deref(),
                                _ => None,
                            };
                            if let Some(detail) = detail {
                                ui.add(egui::Label::new(egui::RichText::new(detail).small().color(color)).wrap());
                            }
                        });
                    });
                });
            if focus_current && step == focus_step {
                row.response.scroll_to_me(Some(egui::Align::Center));
            }
            #[cfg(test)]
            ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new(("test-local-startup-step", step as u8)), row.response.rect));
            let _ = row;
        }
    }

    pub(crate) fn auto_close_at(&self) -> Option<Instant> {
        (self.error.is_none() && self.runner_warning.is_none())
            .then_some(self.connected_at).flatten()
            .map(|connected| connected + std::time::Duration::from_millis(600))
    }

    /// Returns (retry, close). Only successful starts close automatically.
    pub(crate) fn show_actions(&self, ui: &mut egui::Ui) -> (bool, bool) {
        if let Some(at) = self.auto_close_at() {
            let now = Instant::now();
            if now >= at { return (false, true); }
            ui.ctx().request_repaint_after(at - now);
            return (false, false);
        }
        let close = if self.connected_at.is_some() {
            let open = design::accent_button(ui, egui::Button::new(crate::tr!("Factory öffnen")), None, BLUE);
            #[cfg(test)]
            ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-local-startup-open"), open.rect));
            open.clicked()
        } else { false };
        let retry = if self.error.is_some() || (self.connected_at.is_some() && self.runner_warning.is_some()) {
            let retry = design::button(ui, egui::Button::new(crate::tr!("Erneut versuchen")), None);
            #[cfg(test)]
            ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-local-startup-retry"), retry.rect));
            retry.clicked()
        } else { false };
        (retry, close)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_only_checks_completed_milestones_and_keeps_failures_visible() {
        let mut progress = Progress::default();
        assert_eq!(progress.status(Step::Environment), Status::Active);
        assert_eq!(progress.status(Step::Server), Status::Pending);
        progress.advance(Step::Access);
        assert_eq!(progress.status(Step::Server), Status::Done);
        progress.fail("HTTP 401".into());
        assert_eq!(progress.status(Step::Access), Status::Failed);
        assert_eq!(progress.status(Step::Runner), Status::Pending);
        let mut progress = Progress::default();
        progress.advance(Step::Connection);
        progress.runner_warning = Some("Runner start failed".into());
        assert_eq!(progress.status(Step::Connection), Status::Active);
        assert_eq!(progress.status(Step::Runner), Status::Warning);
        progress.connected();
        assert_eq!(progress.status(Step::Connection), Status::Done);
        assert_eq!(progress.status(Step::Runner), Status::Warning);
    }

    #[test]
    fn automatic_close_requires_a_connected_factory_without_errors_or_runner_warnings() {
        let mut progress = Progress::default();
        assert!(progress.auto_close_at().is_none());
        progress.advance(Step::Connection);
        assert!(progress.auto_close_at().is_none());
        progress.connected();
        assert!(progress.auto_close_at().unwrap() > progress.connected_at.unwrap());
        progress.runner_warning = Some("Runner failed to start".into());
        assert!(progress.auto_close_at().is_none());
        progress.runner_warning = None;
        progress.fail("HTTP 401".into());
        assert!(progress.auto_close_at().is_none());
    }

    #[test]
    fn successful_start_never_renders_the_open_button_while_waiting_to_close() {
        let ctx = egui::Context::default();
        let mut progress = Progress::default();
        progress.connected();
        let mut result = None;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                result = Some(progress.show_actions(ui));
            });
        });
        assert_eq!(result, Some((false, false)));
        assert!(ctx.data_mut(|data| data.get_temp::<egui::Rect>(
            egui::Id::new("test-local-startup-open"))).is_none());
        progress.connected_at = Some(Instant::now() - std::time::Duration::from_secs(1));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                result = Some(progress.show_actions(ui));
            });
        });
        assert_eq!(result, Some((false, true)));
    }
}
