use super::*;

impl App {
    pub fn notice(&mut self, message: impl Into<String>) {
        self.project_notice(ToastKind::Info, None, message);
    }

    pub(crate) fn notice_error(&mut self, message: impl Into<String>) {
        self.project_notice(ToastKind::Error, None, message);
    }

    pub(crate) fn notice_success(&mut self, message: impl Into<String>) {
        self.project_notice(ToastKind::Success, None, message);
    }

    pub(super) fn write_failure_notice(
        &mut self,
        error: &Failure,
        project: Option<ProjectId>,
        message: impl Into<String>,
    ) {
        // A request awaiting automatic recovery is not a user-facing failure.
        // Keep its technical details in the log while the saved request retries.
        if error.uncertain {
            self.record_gui_log(Severity::Warn, error.message.clone());
        } else {
            self.project_notice(ToastKind::Error, project, message);
        }
    }

    pub(crate) fn project_notice(
        &mut self,
        kind: ToastKind,
        project: Option<ProjectId>,
        message: impl Into<String>,
    ) {
        self.push_toast(kind, self.toast_logo(project), message.into());
    }

    pub(super) fn push_toast(
        &mut self,
        kind: ToastKind,
        logo: Option<(Option<ProjectLogo>, String)>,
        message: String,
    ) -> RequestId {
        self.push_scoped_toast(kind, logo, message, None)
    }

    pub(super) fn push_scoped_toast(
        &mut self,
        kind: ToastKind,
        logo: Option<(Option<ProjectLogo>, String)>,
        message: String,
        project: Option<ProjectId>,
    ) -> RequestId {
        self.record_gui_log(kind.severity(), message.clone());
        let toast = Toast::new(message, kind, logo, project);
        let id = toast.4;
        self.notices.push(toast);
        id
    }

    pub(crate) fn clear_local_copy_error(&mut self, project: ProjectId) {
        if let Some(id) = self.local_copy_error_toasts.remove(&project) {
            self.notices.retain(|toast| toast.4 != id);
        }
    }

    pub(super) fn toast_logo(
        &self,
        project: Option<ProjectId>,
    ) -> Option<(Option<ProjectLogo>, String)> {
        let id = project?;
        let project = self.available_projects().iter().find(|p| p.id == id)?;
        Some((project.logo.clone(), project.name.clone()))
    }

    pub(super) fn request_project(&self, request: &PendingWrite) -> Option<ProjectId> {
        if let Some(task) = crate::model_settings::pending_task(&request.path, &request.body) {
            return task["project_id"].as_str()?.parse().ok();
        }
        let mut path = request.path.strip_prefix("/v1/")?.split('/');
        let (collection, id) = (path.next()?, path.next()?);
        if collection == "projects" {
            return id.parse().ok();
        }
        let snapshot = self.snapshot.as_ref()?;
        if collection == "tasks" {
            let id: TicketId = id.parse().ok()?;
            return snapshot
                .tickets
                .iter()
                .find(|ticket| ticket.id == id)
                .map(|ticket| ticket.project_id);
        }
        let command = match collection {
            "commands" => id.parse().ok()?,
            "questions" => {
                let id: QuestionId = id.parse().ok()?;
                snapshot.questions.iter().find(|q| q.id == id)?.command_id
            }
            _ => return None,
        };
        let stream = snapshot
            .commands
            .iter()
            .find(|c| c.id == command)?
            .stream_id;
        snapshot
            .streams
            .iter()
            .find(|s| s.id == stream)
            .map(|s| s.project_id)
    }

    pub(crate) fn draw_toasts(&mut self, ctx: &egui::Context) {
        self.notices
            .retain(|toast| toast.5.is_none() || toast.5 == self.settings.project);
        if self.notices.is_empty() {
            return;
        }
        const CLOSE_SIZE: f32 = 24.0;
        const GAP: f32 = 10.0;
        let mut dismissed = Vec::new();
        let toast_area = egui::Area::new("notifications-toast".into())
            .anchor(egui::Align2::RIGHT_BOTTOM, [-20.0, -20.0])
            .order(egui::Order::Foreground)
            .sense(egui::Sense::hover())
            .show(ctx, |ui| {
                for Toast(message, _, kind, logo, id, _) in self.notices.iter().rev().take(3) {
                    let color = kind.color();
                    ui.push_id(id, |ui| {
                        egui::Frame::popup(ui.style())
                            .fill(ui.visuals().window_fill().lerp_to_gamma(color, 0.18))
                            .stroke(egui::Stroke::new(1.0_f32, color))
                            .inner_margin(egui::Margin::symmetric(14, 8))
                            .show(ui, |ui| {
                                ui.set_width(
                                    (ctx.content_rect().width() - 68.0).clamp(80.0, 400.0),
                                );
                                ui.spacing_mut().interact_size.y = CLOSE_SIZE;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = GAP;
                                    if let Some((logo, name)) = logo {
                                        crate::project_logo::show_logo(
                                            ui,
                                            logo.as_ref(),
                                            name,
                                            24.0,
                                        );
                                    }
                                    ui.scope(|ui| {
                                        ui.set_width(
                                            (ui.available_width() - CLOSE_SIZE - GAP).max(1.0),
                                        );
                                        ui.add(egui::Label::new(message).wrap());
                                    });
                                    ui.spacing_mut().button_padding = egui::vec2(3.0, 3.0);
                                    let close = design::button(
                                        ui,
                                        egui::Button::new(
                                            RichText::new(egui_phosphor::regular::X).size(16.0),
                                        )
                                        .min_size(egui::Vec2::splat(CLOSE_SIZE))
                                        .frame_when_inactive(false),
                                        None,
                                    );
                                    let label = crate::tr!("Meldung schließen");
                                    close.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::WidgetType::Button,
                                            close.enabled(),
                                            label,
                                        )
                                    });
                                    #[cfg(test)]
                                    ctx.data_mut(|d| {
                                        d.insert_temp(
                                            egui::Id::new(("test-toast-close", id)),
                                            close.rect,
                                        )
                                    });
                                    if close.on_hover_text(label).clicked() {
                                        dismissed.push(*id);
                                    }
                                });
                            });
                    });
                }
            });
        // Keep the close buttons reachable when a toast overlaps an open modal.
        ctx.move_to_top(toast_area.response.layer_id);
        if !dismissed.is_empty() {
            self.notices.retain(|toast| !dismissed.contains(&toast.4));
            ctx.request_repaint();
        }
    }

    pub(super) fn begin_connection_attempt(&mut self) {
        if !self.online && !self.connecting {
            self.connecting = true;
            self.record_gui_log(Severity::Info, "Connecting to the Factory…".into());
        }
    }

    pub(super) fn connection_lost(&mut self, error: String) {
        if self.online {
            self.record_gui_log(Severity::Warn, format!("Factory connection lost: {error}"));
        } else if self.error.as_deref() != Some(&error) {
            self.record_gui_log(
                Severity::Error,
                format!("Factory connection attempt failed: {error}"),
            );
        }
        if !self.backend.is_connected() && matches!(self.dialog, Some(Dialog::Connection { .. })) {
            self.project_notice(ToastKind::Action, None, crate::tr!("Die Factory hat den Zugang abgelehnt. Bitte im Verbindungsdialog einen gültigen Zugangstoken eingeben."));
        } else if self.online {
            egui::Popup::close_all(self.backend.context());
        } else if !self.backend.is_connected() && (self.error.is_none() || self.connecting) {
            self.notice_error(crate::tr!("Verbindung zur Factory fehlgeschlagen. Bitte die Factory-Adresse und den Zugangstoken im Verbindungsdialog prüfen."));
        }
        self.online = false;
        self.error = Some(error);
        // The backend keeps retrying between snapshot requests. Only an ended
        // connection (for example rejected credentials) should show Offline.
        if self.backend.is_connected() {
            self.begin_connection_attempt();
        } else {
            self.connecting = false;
        }
        self.enter_offline_mode();
    }

    pub(super) fn record_gui_log(&mut self, severity: Severity, message: String) {
        if self.gui_log.len() >= 200 {
            self.gui_log.pop_front();
        }
        self.gui_log
            .push_back((crate::overview::now_ms(), severity, message));
    }
}
