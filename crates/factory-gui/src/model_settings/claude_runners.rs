use super::*;

impl FactoryPane {
    pub(super) fn claude_source(&self) -> Option<RunnerId> {
        let options = self.claude_options.value.as_ref()?;
        // Keep the existing catalogue source stable; consent is independent of it.
        options.selected.or_else(|| {
            options
                .runners
                .iter()
                .find(|runner| runner.online && runner.catalog_ready && !runner.models.is_empty())
                .map(|runner| runner.id)
        })
    }

    pub(super) fn begin_claude_save(&mut self, app: &mut App) -> anyhow::Result<()> {
        let login = crate::claude_consent::login_dir();
        let rows =
            crate::claude_consent::rows(app, self.claude_options.value.as_ref(), login.as_deref());
        let selected = self.claude_consent.selected(&rows);
        let factory_changed = selected.contains(&crate::claude_consent::Target::Factory);
        if factory_changed {
            let mut settings = app.settings.clone();
            settings.local_factory_claude_login = login.clone();
            // Persist before announcing success.
            crate::persistence::save_settings(&settings)?;
            app.settings.local_factory_claude_login = login.clone();
            app.notice(crate::tr!("Factory-Freigabe gespeichert. Sie wirkt nach einem Neustart von YoloForge; laufende Aufträge werden nicht unterbrochen."));
        }
        let runners: std::collections::VecDeque<_> = selected
            .into_iter()
            .filter_map(|target| match target {
                crate::claude_consent::Target::Runner(id) => Some(id),
                crate::claude_consent::Target::Factory => None,
            })
            .collect();
        self.claude_save = Some(ClaudeSave {
            server: app.server.clone(),
            name: self.name.trim().into(),
            login,
            runners,
            awaiting_runner: false,
        });
        self.advance_claude_save(app);
        Ok(())
    }

    pub(super) fn advance_claude_save(&mut self, app: &mut App) {
        let Some(mut saving) = self.claude_save.take() else {
            return;
        };
        if saving.server != app.server {
            app.notice_error(crate::tr!(
                "Claude-Freigabe gestoppt: Die verbundene Factory wurde gewechselt."
            ));
            return;
        }
        if saving.awaiting_runner {
            self.claude_save = Some(saving);
            return;
        }
        if !app.online || app.local_runners_busy || !app.backend.is_connected() {
            self.claude_save = Some(saving);
            return;
        }
        if let Some(id) = saving.runners.front().copied() {
            let Some(login) = saving.login.clone() else {
                app.notice_error(crate::tr!("Zuerst lokal claude auth login ausführen"));
                return;
            };
            app.manage_local_runners(crate::local_runners::Action::GrantClaude { id, login });
            saving.awaiting_runner = true;
            self.claude_save = Some(saving);
            return;
        }
        self.refresh_claude_runners(app);
        if let Some(runner) = self.claude_source() {
            self.claude_runner = Some(runner);
            self.key_request = Some(ephemeral(
                app,
                "POST",
                "/v1/model-settings/claude-agent".into(),
                json!({"name":saving.name,"runner_id":runner}),
            ));
        } else {
            // Persist the provider independently of its first real catalogue.
            self.key_request = Some(ephemeral(
                app,
                "POST",
                "/v1/model-settings/claude-agent".into(),
                json!({"name":saving.name,"runner_id":null}),
            ));
        }
    }

    pub(super) fn refresh_claude_runners(&mut self, app: &mut App) {
        self.claude_options.settle(app);
        let now = Instant::now();
        if app.online
            && self.claude_options.request.is_none()
            && self.claude_refresh.is_none_or(|next| now >= next)
        {
            self.claude_options
                .fetch(app, "/v1/model-settings/claude-agent");
            self.claude_refresh = Some(now + Duration::from_secs(5));
        }
        if let Some(at) = self
            .claude_refresh
            .filter(|_| app.online && self.claude_options.request.is_none())
        {
            app.backend
                .context()
                .request_repaint_after(at.saturating_duration_since(now));
        }
    }

    pub(super) fn show_remove_dialog(&mut self, ctx: &egui::Context, app: &mut App) {
        let Some((id, name)) = self.remove_access.as_ref() else {
            return;
        };
        let response = egui::Modal::new(egui::Id::new("remove-model-access"))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
            .show(ctx, |ui| {
                ui.set_width(
                    design::dialog_content_size(ctx.content_rect().size())
                        .x
                        .min(440.0),
                );
                let close = design::dialog_header(ui, crate::tr!("Modellzugang löschen")).clicked();
                ui.separator();
                ui.label(crate::tr!(
                    "„{}“ und seine Zugangsdaten aus der Factory löschen?",
                    name
                ));
                ui.separator();
                let bottom = ui.cursor().top();
                design::settings_footer(ui, bottom, |ui| {
                    let remove = design::accent_button(
                        ui,
                        egui::Button::new(crate::tr!("Löschen")),
                        design::offline(app.online)
                            .or(design::pending(self.remove_request.is_some())),
                        RED.gamma_multiply(0.7),
                    );
                    #[cfg(test)]
                    ctx.data_mut(|data| {
                        data.insert_temp(egui::Id::new("test-model-remove-confirm"), remove.rect)
                    });
                    (
                        remove.clicked(),
                        close || ui.button(crate::tr!("Abbrechen")).clicked(),
                    )
                })
            });
        let (confirm, cancel) = response.inner;
        if confirm {
            let request = ephemeral(
                app,
                "DELETE",
                format!("/v1/model-settings/accesses/{id}"),
                Value::Null,
            );
            self.remove_request = Some((id.clone(), request));
        }
        if confirm || cancel || response.should_close() {
            self.remove_access = None;
        }
    }
}
