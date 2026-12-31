use super::*;

impl ProjectSettings {
    pub(super) fn forms(&self) -> impl Iterator<Item = &crate::dialogs::FormDialog> {
        self.panes.values().flatten().filter_map(|pane| match pane {
            Dialog::Form(form) if form.settings_baseline.is_some() => Some(form),
            _ => None,
        })
    }

    pub(super) fn has_changes(&self, app: &App, project: ProjectId) -> bool {
        self.forms().any(|form| form.settings_dirty())
            || crate::model_settings::project_draft(app, project).is_some()
            || crate::skill_settings::project_draft(app, project).is_some()
            || crate::mcp_settings::project_draft(app, project).is_some()
    }

    pub(super) fn has_pending(&self, app: &App, project: ProjectId) -> bool {
        app.settings
            .pending
            .iter()
            .any(|r| r.server == app.server && settings_write(project, &r.method, &r.path))
    }

    pub(crate) fn request_close(&mut self, app: &App) -> bool {
        if self.values.dialog_open() {
            return false;
        }
        let Some(project) = self.project else {
            return true;
        };
        if self.batch.is_some()
            || app
                .settings
                .project_saves
                .iter()
                .any(|save| save.server == app.server && save.project == project)
        {
            return true;
        }
        if self.has_changes(app, project) || self.has_pending(app, project) || self.batch.is_some()
        {
            self.confirm_close = true;
            false
        } else {
            true
        }
    }

    pub(crate) fn overlay(&mut self, ctx: &egui::Context, app: &mut App) -> bool {
        if self.confirm_close {
            let Some(project) = self.project else {
                return false;
            };
            let response = egui::Modal::new(egui::Id::new(("discard-project-settings", project)))
                .show(ctx, |ui| {
                    ui.set_width(
                        420.0_f32.min(design::dialog_content_size(ctx.content_rect().size()).x),
                    );
                    let stay =
                        design::dialog_header(ui, crate::tr!("Änderungen verwerfen?")).clicked();
                    ui.separator();
                    ui.label(crate::tr!(
                        "Ungespeicherte Änderungen an den Projekteinstellungen gehen verloren."
                    ));
                    if self.has_pending(app, project) {
                        ui.label(crate::tr!(
                            "Bereits gesendete Anfragen werden dadurch nicht zurückgenommen."
                        ));
                    }
                    ui.add_space(8.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let discard = ui.button(crate::tr!("Verwerfen"));
                        let stay_button = ui.button(crate::tr!("Weiter bearbeiten"));
                        #[cfg(test)]
                        ctx.data_mut(|d| {
                            d.insert_temp(
                                egui::Id::new("test-discard-project-settings"),
                                discard.rect,
                            )
                        });
                        (discard.clicked(), stay || stay_button.clicked())
                    })
                    .inner
                });
            if response.inner.0 {
                self.discard(app, project);
                return true;
            }
            if response.inner.1 || response.should_close() {
                self.confirm_close = false;
            }
            response
                .backdrop_response
                .on_hover_text(crate::tr!("Schließe zuerst die Bestätigung ab."));
        } else {
            self.values.overlay(ctx, app, self.project);
        }
        false
    }

    pub(super) fn discard(&mut self, app: &mut App, project: ProjectId) {
        crate::model_settings::discard_project_draft(app, project);
        crate::skill_settings::discard_project_draft(app, project);
        crate::mcp_settings::discard_project_draft(app, project);
        let keys: Vec<_> = self
            .forms()
            .map(|f| (f.method.clone(), f.path.clone(), f.body.clone()))
            .collect();
        for panes in self.panes.values_mut() {
            panes.retain(
                |pane| !matches!(pane, Dialog::Form(form) if form.settings_baseline.is_some()),
            );
        }
        app.settings.form_drafts.retain(|draft| {
            let dedicated = ["models", "skills", "mcp/local"]
                .iter()
                .any(|suffix| draft.path == format!("/v1/projects/{project}/{suffix}"));
            draft.server != app.server
                || !(dedicated
                    || keys.iter().any(|(method, path, body)| {
                        draft.method == *method
                            && draft.path == *path
                            && crate::dialogs::same_form_body(method, path, body, &draft.body)
                    }))
        });
        app.settings_dirty = true;
        self.batch = None;
    }

    pub(super) fn collect_writes(
        &self,
        app: &App,
        project: ProjectId,
    ) -> Result<VecDeque<Write>, String> {
        let base = format!("/v1/projects/{project}");
        let mut writes = VecDeque::new();
        for form in self.forms().filter(|form| form.settings_dirty()) {
            let body = form
                .settings_payload(app)
                .map_err(|error| format!("{}: {error}", form.title))?;
            writes.push_back(Write {
                form: Some(form.id),
                label: form.title.clone(),
                method: form.method.clone(),
                path: form.path.clone(),
                body,
                retry: None,
            });
        }
        let session_path = format!("{base}/session-limit");
        for write in &writes {
            if write.path == session_path && !valid_limit(&write.body["max_sessions"]) {
                return Err(crate::tr!("Das Sessionlimit muss zwischen 1 und 16 liegen.").into());
            }
        }
        for (suffix, label, body) in [
            (
                "models",
                crate::tr!("Modell-Anbieter"),
                crate::model_settings::project_draft(app, project),
            ),
            (
                "skills",
                "Skills",
                crate::skill_settings::project_draft(app, project),
            ),
            (
                "mcp/local",
                "MCPs",
                crate::mcp_settings::project_draft(app, project),
            ),
        ] {
            if let Some(body) = body {
                writes.push_back(Write {
                    form: None,
                    label: label.into(),
                    method: "PUT".into(),
                    path: format!("{base}/{suffix}"),
                    body,
                    retry: None,
                });
            }
        }
        // Persist shared-revision project changes first and use their confirmed revision for the next one.
        writes.make_contiguous().sort_by_key(|w| {
            if w.path == base {
                0
            } else if w.path == session_path {
                1
            } else {
                2
            }
        });
        let mut outstanding = VecDeque::new();
        for request in app
            .settings
            .pending
            .iter()
            .filter(|r| r.server == app.server && settings_write(project, &r.method, &r.path))
        {
            let mut write = if let Some(index) = writes.iter().position(|w| {
                w.path == request.path
                    && w.method == request.method
                    && crate::dialogs::same_form_body(&w.method, &w.path, &w.body, &request.body)
            }) {
                let write = writes.remove(index).unwrap();
                let mut previous = request.body.clone();
                previous["request_id"] = write.body["request_id"].clone();
                if previous != write.body {
                    return Err(crate::tr!("Die App gleicht die frühere Anfrage für „{}“ automatisch ab. Deine Änderungen bleiben erhalten.", write.label));
                }
                write
            } else {
                Write {
                    form: self
                        .forms()
                        .find(|f| {
                            f.path == request.path
                                && f.method == request.method
                                && f.matches_body(&request.body)
                        })
                        .map(|f| f.id),
                    label: request.label.clone(),
                    method: request.method.clone(),
                    path: request.path.clone(),
                    body: request.body.clone(),
                    retry: None,
                }
            };
            write.retry = Some(request.id);
            outstanding.push_back(write);
        }
        outstanding.append(&mut writes);
        Ok(outstanding)
    }

    pub(super) fn start_save(&mut self, app: &mut App, project: ProjectId) {
        if self.batch.is_none()
            && app
                .settings
                .project_saves
                .iter()
                .any(|s| s.server == app.server && s.project == project)
        {
            return;
        }
        if let Some(batch) = &mut self.batch {
            if batch.retry_needed {
                app.responses.remove(&batch.current.1);
                app.retry(batch.current.1);
                batch.retry_needed = false;
            }
            return;
        }
        match self.collect_writes(app, project) {
            Ok(mut remaining) => {
                for write in remaining
                    .iter()
                    .filter(|w| w.form.is_none() && w.retry.is_none())
                {
                    app.settings.form_drafts.retain(|draft| {
                        draft.server != app.server
                            || draft.path != write.path
                            || draft.method != write.method
                    });
                    app.settings
                        .form_drafts
                        .push(crate::persistence::FormDraft {
                            server: app.server.clone(),
                            title: write.label.clone(),
                            help: String::new(),
                            method: write.method.clone(),
                            path: write.path.clone(),
                            body: write.body.clone(),
                        });
                }
                if let Some(write) = remaining.pop_front() {
                    self.persist(app);
                    self.send_step(app, project, write, remaining, 0);
                }
            }
            Err(error) => app.project_notice(crate::app::ToastKind::Error, self.project, error),
        }
    }

    pub(super) fn store_batch(&self, app: &mut App, project: ProjectId) {
        app.settings
            .project_saves
            .retain(|s| s.server != app.server || s.project != project);
        if let Some(batch) = &self.batch {
            app.settings.project_saves.push(StoredSave {
                server: app.server.clone(),
                project,
                batch: batch.clone(),
            });
        }
        app.settings_dirty = true;
    }

    pub(super) fn send_step(
        &mut self,
        app: &mut App,
        project: ProjectId,
        mut write: Write,
        remaining: VecDeque<Write>,
        saved: usize,
    ) {
        let id = write.retry.unwrap_or(app.next_request);
        if let Some(previous) = app
            .settings
            .pending
            .iter()
            .find(|r| r.id == id && r.server == app.server)
        {
            write.body = previous.body.clone();
        }
        self.batch = Some(SaveBatch {
            remaining,
            current: (write.clone(), id),
            retry_needed: false,
            saved,
        });
        self.store_batch(app, project);
        let sent = send_write(app, &write);
        debug_assert_eq!(sent, id);
    }

    pub(super) fn advance(&mut self, app: &mut App, project: ProjectId) -> bool {
        let Some(mut batch) = self.batch.take() else {
            return false;
        };
        let Some(result) = app.responses.remove(&batch.current.1) else {
            self.batch = Some(batch);
            return false;
        };
        let (write, _) = &batch.current;
        if let Err(error) = &result {
            app.action_errors.push((
                crate::overview::now_ms(),
                crate::tr!(
                    "Projekteinstellungen ({} · {}): {}",
                    app.server,
                    write.path,
                    error.message
                ),
            ));
            if app.action_errors.len() > 50 {
                app.action_errors.remove(0);
            }
        }
        match result {
            Ok(value) if self.confirm_write(app, project, write, &value, &mut batch.remaining) => {
                batch.saved += 1;
                if let Some(next) = batch.remaining.pop_front() {
                    self.send_step(app, project, next, batch.remaining, batch.saved);
                    false
                } else {
                    self.store_batch(app, project);
                    app.project_notice(
                        crate::app::ToastKind::Success,
                        self.project,
                        crate::tr!("Projekteinstellungen gespeichert."),
                    );
                    true
                }
            }
            Err(error) if error.uncertain => {
                batch.retry_needed = true;
                self.batch = Some(batch);
                self.store_batch(app, project);
                false
            }
            _ => {
                self.store_batch(app, project);
                app.project_notice(crate::app::ToastKind::Error, self.project, if batch.saved == 0 {
                    crate::tr!("„{}“ konnte nicht gespeichert werden. Änderungen bleiben erhalten.", write.label)
                } else {
                    crate::tr!("Nicht alle Änderungen gespeichert: „{}“. Die übrigen Änderungen bleiben erhalten.", write.label)
                });
                false
            }
        }
    }

    pub(super) fn confirm_write(
        &mut self,
        app: &mut App,
        project: ProjectId,
        write: &Write,
        value: &Value,
        remaining: &mut VecDeque<Write>,
    ) -> bool {
        let base = format!("/v1/projects/{project}");
        if write.path == format!("{base}/models") {
            return crate::model_settings::confirm_project_save(app, project, value.clone());
        }
        if write.path == format!("{base}/skills") {
            return crate::skill_settings::confirm_project_save(app, project, value.clone());
        }
        if write.path == format!("{base}/mcp/local") {
            return crate::mcp_settings::confirm_project_save(app, project, value.clone());
        }
        let project_update = write.path == base
            || write.path == format!("{base}/session-limit")
            || write.path == format!("{base}/mirror");
        let revision = value.get("revision").and_then(Value::as_u64);
        let Some(revision) = revision else {
            return false;
        };
        if project_update {
            let Ok(updated) = serde_json::from_value::<Project>(value.clone()) else {
                return false;
            };
            if updated.id != project {
                return false;
            }
            if let Some(snapshot) = &mut app.snapshot {
                if let Some(current) = std::sync::Arc::make_mut(snapshot)
                    .projects
                    .iter_mut()
                    .find(|p| p.id == project && p.revision.0 < revision)
                {
                    *current = updated;
                }
            }
        }
        for next in remaining.iter_mut().filter(|w| w.retry.is_none()) {
            if project_update
                && (next.path == base
                    || next.path == format!("{base}/session-limit")
                    || next.path == format!("{base}/mirror"))
                && next.body["expected_revision"] == write.body["expected_revision"]
            {
                for draft in &mut app.settings.form_drafts {
                    if draft.server == app.server
                        && draft.path == next.path
                        && draft.method == next.method
                        && draft.body["expected_revision"] == next.body["expected_revision"]
                        && crate::dialogs::same_form_body(
                            &next.method,
                            &next.path,
                            &draft.body,
                            &next.body,
                        )
                    {
                        draft.body["expected_revision"] = json!(revision);
                    }
                }
                next.body["expected_revision"] = json!(revision);
            }
        }
        for pane in self.panes.values_mut().flatten() {
            if let Dialog::Form(form) = pane {
                if write.form == Some(form.id) {
                    form.body["expected_revision"] = json!(revision);
                    form.settings_baseline = Some(form.body.clone());
                    form.request = None;
                    app.settings.form_drafts.retain(|draft| {
                        draft.server != app.server
                            || draft.path != form.path
                            || draft.method != form.method
                            || !form.matches_body(&draft.body)
                    });
                } else if let Some(next) = remaining.iter().find(|w| w.form == Some(form.id)) {
                    if next.path == form.path {
                        form.body["expected_revision"] = next.body["expected_revision"].clone();
                    }
                }
            }
        }
        app.settings_dirty = true;
        true
    }
}
