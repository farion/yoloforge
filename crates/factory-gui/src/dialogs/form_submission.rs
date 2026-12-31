use super::*;

impl FormDialog {
    pub(crate) fn persist(&self, app: &mut App) {
        app.settings.form_drafts.retain(|d| {
            d.server != app.server
                || d.path != self.path
                || d.method != self.method
                || !self.matches_body(&d.body)
        });
        if self
            .request
            .and_then(|id| app.responses.get(&id))
            .is_none_or(|r| r.is_err())
        {
            app.settings
                .form_drafts
                .push(crate::persistence::FormDraft {
                    server: app.server.clone(),
                    title: self.title.clone(),
                    help: self.help.clone(),
                    method: self.method.clone(),
                    path: self.path.clone(),
                    body: self.body.clone(),
                });
        }
        app.settings_dirty = true;
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, app: &mut App, height: f32) -> bool {
        if self.is_project_create() {
            return self.show_project_create(ui, app, height);
        }
        self.show_form(ui, app, height, None, false)
    }

    pub(crate) fn show_in_settings(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        bottom: f32,
        height: f32,
    ) -> bool {
        if self.settings_baseline.is_some() {
            self.show_form(ui, app, height, Some(bottom), true);
            return false;
        }
        let saves_settings = self.is_project_update()
            || self.path == "/v1/projects/setup"
            || self.path.starts_with("/v1/projects/")
                && [
                    "/profile",
                    "/scheduler",
                    "/session-limit",
                    "/supervisor",
                    "/token-budget",
                    "/mirror",
                ]
                .iter()
                .any(|suffix| self.path.ends_with(suffix));
        self.show_form(ui, app, height, saves_settings.then_some(bottom), false)
    }

    pub(super) fn restore_pending(&mut self, app: &App) {
        if self.request.is_none() {
            if let Some(pending) = app.settings.pending.iter().find(|r| {
                r.server == app.server
                    && r.path == self.path
                    && r.method == self.method
                    && self.matches_body(&r.body)
            }) {
                self.request = Some(pending.id);
                if self.is_project_editor() {
                    for key in [
                        "request_id",
                        "expected_revision",
                        "name",
                        "key",
                        "repository",
                        "logo",
                    ] {
                        if let Some(value) = pending
                            .body
                            .get(key)
                            .filter(|value| key == "logo" || !value.is_null())
                        {
                            self.body[key] = value.clone();
                        }
                    }
                    if self.is_project_create() {
                        self.body["_create_kind"] = json!(if pending.import_existing {
                            "import"
                        } else {
                            "new"
                        });
                        self.body["_create_step"] =
                            json!(if pending.import_existing { 0 } else { 1 });
                        self.body["_create_copy"] = json!(pending.local_copy_path.is_some());
                        self.body["_create_copy_path"] =
                            json!(pending.local_copy_path.as_deref().unwrap_or(""));
                    }
                } else {
                    self.body = pending.body.clone();
                }
            }
        }
    }

    pub(super) fn intent_confirmation(
        &self,
    ) -> Option<(&'static str, egui::Color32, &'static str)> {
        if crate::project_sync_view::local_target_removal(&self.method, &self.path).is_some() {
            return Some((
                crate::tr!("Entfernen"),
                RED,
                "test-local-target-remove-confirm",
            ));
        }
        if self.direct_archive_target().is_some() {
            return Some((
                crate::tr!("Archivieren"),
                BLUE,
                "test-direct-archive-confirm",
            ));
        }
        if self.method == "DELETE" && self.path.starts_with("/v1/directs/") {
            return Some((crate::tr!("Löschen"), RED, "test-direct-delete-confirm"));
        }
        if self.method == "POST"
            && self.path.starts_with("/v1/tickets/")
            && self.path.ends_with("/cancel")
        {
            return Some((
                crate::tr!("Intent abbrechen"),
                RED,
                "test-intent-cancel-confirm",
            ));
        }
        if self.method == "PATCH" && self.path.starts_with("/v1/tickets/") {
            if self.body["status"] == "done" {
                return Some((
                    crate::tr!("Als umgesetzt bestätigen"),
                    BLUE,
                    "test-intent-complete-confirm",
                ));
            }
        }
        if !self.path.starts_with("/v1/tasks/") {
            return None;
        }
        if self.method == "DELETE" {
            Some((crate::tr!("Löschen"), RED, "test-task-delete-confirm"))
        } else if self.method == "POST" && self.path.ends_with("/accept-solution") {
            Some((
                crate::tr!("Lösung annehmen"),
                BLUE,
                "test-inbox-solution-confirm",
            ))
        } else if self.method == "POST" && self.path.ends_with("/return-to-draft") {
            Some((
                crate::tr!("Session und Worktree verwerfen"),
                RED,
                "test-inbox-draft-confirm",
            ))
        } else if self.method == "POST" && self.path.ends_with("/action") {
            let action =
                serde_json::from_value::<IntentAction>(self.body["action"].clone()).ok()?;
            Some((
                crate::views::intent_action_label(action),
                if action == IntentAction::Merge {
                    AMBER
                } else {
                    BLUE
                },
                "test-session-intent-action-confirm",
            ))
        } else {
            None
        }
    }

    pub(super) fn direct_archive_target(&self) -> Option<CommandId> {
        if self.method != "POST" {
            return None;
        }
        self.path
            .strip_prefix("/v1/directs/")?
            .strip_suffix("/archive")?
            .parse()
            .ok()
    }

    pub(super) fn intent_confirmation_loading(&self, app: &App) -> bool {
        self.intent_confirmation().is_some()
            && self.request.is_some_and(|id| app.in_flight.contains(&id))
    }

    pub(super) fn show_form(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        height: f32,
        settings_bottom: Option<f32>,
        staged: bool,
    ) -> bool {
        if !staged {
            self.restore_pending(app);
        }
        if self.method == "POST"
            && self.path.starts_with("/v1/devices/")
            && self.path.ends_with("/revoke")
        {
            return self.show_device_revoke(ui, app);
        }
        if self.method == "DELETE" && self.body.get("confirm_name").is_some() {
            return self.show_project_delete(ui, app);
        }
        if self.path == "/v1/projects/setup" && self.request.is_none() {
            self.body["setup"]["repository_source"] = self.body["repository"].clone();
        }
        let project_editor = self.is_project_editor();
        if !project_editor && !self.help.is_empty() {
            ui.label(crate::i18n::label(&self.help));
        }
        let mut invalid = None;
        if self.path.starts_with("/v1/projects/") && self.path.ends_with("/mirror") {
            invalid = design::picking(!self.project_mirror_fields(ui, app));
        } else if self.path.starts_with("/v1/projects/") && self.path.ends_with("/supervisor") {
            let seconds = self.body["interval_seconds"].as_u64().unwrap_or(300);
            let mut minutes = seconds as f64 / 60.0;
            design::settings_field(ui, crate::tr!("Prüfintervall in Minuten"), |ui| {
                let input = ui
                    .add(
                        egui::DragValue::new(&mut minutes)
                            .range(0.5..=1440.0)
                            .speed(0.1)
                            .max_decimals(2),
                    )
                    .on_hover_text(crate::tr!(
                        "Mindestabstand zwischen zwei Supervisor-Prüfungen."
                    ));
                if input.changed() {
                    self.body["interval_seconds"] = json!((minutes * 60.0).round() as u64);
                }
            });
        } else if self.path.starts_with("/v1/projects/") && self.path.ends_with("/session-limit") {
            let mut limit = self.body["max_sessions"]
                .as_u64()
                .unwrap_or_else(|| u64::from(default_session_limit()));
            design::settings_field(
                ui,
                crate::tr!("Gleichzeitig arbeitende Factory-Sessions"),
                |ui| {
                    let viewport = ui.ctx().content_rect();
                    let anchor = ui.cursor().top();
                    let room = (anchor - viewport.top())
                        .max(viewport.bottom() - anchor - ui.spacing().interact_size.y);
                    let rows = 16.0 * (design::LIST_ROW_HEIGHT + ui.spacing().item_spacing.y);
                    let limit_picker =
                        egui::ComboBox::from_id_salt(("project-session-limit", self.id))
                            .selected_text(limit.to_string())
                            .width(ui.available_width())
                            .height(rows.min((room - 24.0).max(design::LIST_ROW_HEIGHT)))
                            .show_ui(ui, |ui| {
                                for value in 1..=16 {
                                    let option = design::navigation_row(
                                        ui,
                                        &value.to_string(),
                                        limit == value,
                                        None,
                                    );
                                    #[cfg(test)]
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(
                                            egui::Id::new(("test-project-limit-option", value)),
                                            option.rect,
                                        )
                                    });
                                    if option.clicked() {
                                        limit = value;
                                        ui.close();
                                    }
                                }
                            })
                            .response
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let limit_picker = design::action_tooltip(ui, limit_picker, None);
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(
                            egui::Id::new("test-project-limit-picker"),
                            limit_picker.rect,
                        )
                    });
                    #[cfg(not(test))]
                    let _ = limit_picker;
                },
            );
            self.body["max_sessions"] = json!(limit);
        } else if project_editor {
            let form_id = self.id;
            let fields = |ui: &mut egui::Ui| {
                design::action_scope(ui, design::pending(self.request.is_some()), |ui| {
                    invalid = self.project_fields(ui, app);
                });
                if let Some(error) = &self.error {
                    ui.colored_label(RED, error);
                }
            };
            if let Some(bottom) = settings_bottom {
                egui::ScrollArea::vertical()
                    .id_salt(("project-fields", form_id))
                    .max_height(if staged {
                        (bottom - ui.cursor().top()).max(0.0)
                    } else {
                        design::settings_body_height(ui, bottom)
                    })
                    .show(ui, fields);
            } else {
                let footer_height = ui.spacing().interact_size.y.max(
                    ui.text_style_height(&egui::TextStyle::Button)
                        + 2.0 * ui.spacing().button_padding.y,
                ) + 12.0;
                egui::ScrollArea::vertical()
                    .id_salt(("project-fields", form_id))
                    .max_height((height - footer_height).max(24.0))
                    .show(ui, fields);
                ui.add_space(12.0);
            }
        } else {
            let height = if staged {
                settings_bottom.map_or(height, |bottom| (bottom - ui.cursor().top()).max(0.0))
            } else {
                height
            };
            egui::ScrollArea::vertical()
                .id_salt("management-dialog-scroll")
                .max_height(height)
                .show(ui, |ui| {
                    design::action_scope(ui, design::pending(self.request.is_some()), |ui| {
                        invalid = (!management_editor(ui, &mut self.body, "body", app, staged))
                            .then_some(crate::tr!("Mindestens ein Feld enthält ungültiges JSON."));
                    });
                    if !staged {
                        ui.collapsing(
                            crate::tr!("Vollständige Anfragedaten (einschließlich Request-ID)"),
                            |ui| json_read(ui, &self.body),
                        );
                    }
                });
        }
        if staged {
            return false;
        }
        if let Some(e) = self.error.as_ref().filter(|_| !project_editor) {
            ui.colored_label(RED, e);
        }
        if let Some(id) = self.request {
            if !self.is_project_update() || app.settings.pending.iter().any(|r| r.id == id) {}
            if let Some(Ok(result)) = app.responses.get(&id) {
                if project_editor {
                    if self.method == "POST" {
                        if let Ok(project) = serde_json::from_value::<Project>(result.clone()) {
                            app.set_project(Some(project.id));
                        }
                    }
                    return true;
                }
                if result.get("success") == Some(&Value::Bool(false)) {
                    ui.colored_label(RED, crate::tr!("Runner-Helfer ist fehlgeschlagen. Ausgabe und Exitcode im Ergebnis prüfen."));
                }
                ui.collapsing(crate::tr!("Bestätigtes Ergebnis"), |ui| {
                    json_read(ui, result)
                });
            }
            if app
                .responses
                .get(&id)
                .is_some_and(|v| v.as_ref().is_err_and(|e| !e.uncertain))
                && ui.button(crate::tr!("Eingaben korrigieren")).clicked()
            {
                self.request = None;
                if self.body.get("request_id").is_some() {
                    self.body["request_id"] = json!(RequestId::new());
                }
            }
            if app
                .responses
                .get(&id)
                .is_some_and(|r| r.as_ref().is_err_and(|e| !e.uncertain))
            {
                if let Some((revision, current)) = current_revision(app, &self.path, &self.body) {
                    ui.collapsing(
                        crate::tr!("Aktuellen Serverstand mit meinem Entwurf vergleichen"),
                        |ui| {
                            if project_editor {
                                for (label, key) in [
                                    ("Name", "name"),
                                    (crate::tr!("Projektkürzel"), "key"),
                                    (crate::tr!("Lokaler Pfad"), "repository"),
                                ] {
                                    let value = current[key].as_str().unwrap_or("");
                                    if key != "repository" || value.starts_with('/') {
                                        ui.label(format!("{label}: {value}"));
                                    }
                                }
                            } else {
                                json_read(ui, &current);
                            }
                        },
                    );
                    ui.small(crate::tr!("Revision erst nach Vergleich übernehmen. Eigene Eingaben bleiben erhalten und werden nicht stillschweigend mit fremden Änderungen zusammengeführt."));
                    if ui
                        .button(crate::tr!(
                            "Serverrevision {revision} übernehmen und Entwurf erneut prüfen",
                            revision = revision
                        ))
                        .clicked()
                    {
                        let key = if self.body.get("expected_stream_revision").is_some() {
                            "expected_stream_revision"
                        } else {
                            "expected_revision"
                        };
                        self.body[key] = json!(revision);
                        self.body["request_id"] = json!(RequestId::new());
                        self.request = None;
                    }
                }
            }
        }
        let blocked = design::offline(app.online)
            .or(design::pending(self.request.is_some()))
            .or(invalid);
        let submit = if let Some(bottom) = settings_bottom {
            design::settings_footer(ui, bottom, |ui| {
                design::settings_save_button(ui, blocked).clicked()
            })
        } else if self.request.is_none() {
            design::accent_button(
                ui,
                egui::Button::new(if project_editor && self.method == "POST" {
                    crate::tr!("Projekt anlegen")
                } else if project_editor {
                    crate::tr!("Speichern")
                } else {
                    crate::tr!("Bestätigen und ausführen")
                }),
                blocked,
                BLUE.gamma_multiply(0.7),
            )
            .clicked()
        } else {
            false
        };
        if submit {
            let mut body = if project_editor {
                match self.project_request(app) {
                    Ok(body) => body,
                    Err(error) => {
                        self.error = Some(error);
                        return false;
                    }
                }
            } else if self.path.ends_with("/mirror") {
                match self.personal_path_payload(app) {
                    Ok(body) => body,
                    Err(error) => {
                        app.notice_error(error);
                        return false;
                    }
                }
            } else {
                self.body.clone()
            };
            let mut path = self.path.clone();
            if let Some(device) = body.get("device_id").and_then(Value::as_str) {
                if device.parse::<DeviceId>().is_err() {
                    self.error = Some(crate::tr!("Bitte eine gültige Geräte-ID auswählen.").into());
                    return false;
                }
                path = path.replace("{device_id}", device);
                body.as_object_mut().unwrap().remove("device_id");
            }
            self.request = Some(app.write(&self.title, &self.method, path, body));
        }
        settings_bottom.is_none() && !project_editor && ui.button(crate::tr!("Schließen")).clicked()
    }

    pub(super) fn show_project_delete(&mut self, ui: &mut egui::Ui, app: &mut App) -> bool {
        if self
            .request
            .is_some_and(|id| app.responses.get(&id).is_some_and(Result::is_ok))
        {
            return true;
        }
        if self.request.is_some_and(|id| {
            app.responses
                .get(&id)
                .is_some_and(|result| result.as_ref().is_err_and(|error| !error.uncertain))
        }) {
            self.request = None;
            self.body["request_id"] = json!(RequestId::new());
        }
        ui.label(crate::i18n::label(&self.help));
        let blockers = self.project_delete_blockers(app);
        if !blockers.is_empty() {
            ui.label(crate::tr!(
                "Das Projekt hat laufende oder eingereihte Aufträge."
            ));
            for (name, target) in blockers {
                if ui.link(name).clicked() {
                    app.navigate(target);
                    return true;
                }
            }
        }
        let project = app.snapshot.as_ref().and_then(|snapshot| {
            snapshot
                .projects
                .iter()
                .find(|project| self.path == format!("/v1/projects/{}", project.id))
        });
        // Revisions are concurrency guards, not user input. A rejected request
        // keeps the confirmation draft and requires another explicit click.
        if self.request.is_none() {
            if let Some(project) = project {
                self.body["expected_revision"] = json!(project.revision);
            }
        }
        let mut name = self.body["confirm_name"].as_str().unwrap_or("").to_owned();
        design::settings_field(ui, crate::tr!("Projektname zur Bestätigung"), |ui| {
            let input = ui.add_enabled(
                self.request.is_none(),
                design::singleline(&mut name).desired_width(f32::INFINITY),
            );
            #[cfg(test)]
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("test-project-delete-name"), input.rect));
            #[cfg(not(test))]
            let _ = input;
        });
        self.body["confirm_name"] = json!(name);
        false
    }

    pub(super) fn show_intent_confirmation(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        action: &str,
        color: egui::Color32,
        _test_id: &str,
    ) -> bool {
        // Do not silently retarget the confirmation if the Intent changed.
        let direct_delete = self.method == "DELETE" && self.path.starts_with("/v1/directs/");
        let rejected = self.request.is_some_and(|id| {
            app.responses
                .get(&id)
                .is_some_and(|r| r.as_ref().is_err_and(|error| !error.uncertain))
        });
        let local_target =
            crate::project_sync_view::local_target_removal(&self.method, &self.path).is_some();
        if rejected && (direct_delete || local_target || self.direct_archive_target().is_some()) {
            // A definite rejection is not an in-flight write. Keep the dialog
            // usable; a deliberate retry needs a fresh idempotency key.
            self.request = None;
            self.body["request_id"] = json!(RequestId::new());
        }
        let capability = if local_target {
            Some(project_sync::REMOVE_TARGET_CAPABILITY)
        } else if self.path.ends_with("/action") {
            Some(INTENT_ACTION_CAPABILITY)
        } else if self.method != "DELETE" {
            None
        } else if direct_delete {
            Some(factory_protocol::directs::DELETE_CAPABILITY)
        } else if self.path.ends_with("/intent") {
            Some(DELETE_TASK_CAPABILITY)
        } else if self.path.ends_with("/inactive") {
            Some(DELETE_INACTIVE_TASK_CAPABILITY)
        } else {
            Some(DELETE_FAILED_TASK_CAPABILITY)
        };
        let incompatible = capability.is_some_and(|cap| {
            app.snapshot
                .as_deref()
                .is_some_and(|s| !server_supports(s, cap))
        });
        let state_blocked = self
            .path
            .ends_with("/action")
            .then(|| {
                let target = (|| {
                    let request =
                        serde_json::from_value::<RunIntentAction>(self.body.clone()).ok()?;
                    let id = self.path.split('/').nth(3)?.parse::<TicketId>().ok()?;
                    let snapshot = app.snapshot.as_deref()?;
                    let ticket = snapshot.tickets.iter().find(|t| t.id == id)?;
                    Some((snapshot, ticket, request.action))
                })();
                match target {
                    Some((snapshot, ticket, action)) => {
                        crate::views::intent_action_blocker(snapshot, ticket, action)
                    }
                    None => Some(crate::tr!(
                        "Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt."
                    )),
                }
            })
            .flatten()
            .or_else(|| {
                let archive = self.direct_archive_target();
                let id = if direct_delete {
                    self.path.strip_prefix("/v1/directs/")?.parse().ok()?
                } else {
                    archive?
                };
                let snapshot = app.snapshot.as_deref()?;
                match snapshot.directs.iter().find(|direct| direct.id == id) {
                    Some(direct) if archive.is_some() => {
                        crate::directs::archive_blocker(app, snapshot, direct)
                    }
                    Some(direct) => crate::directs::delete_blocker(app, snapshot, direct),
                    None => Some(crate::tr!("Dieser Chat ist nicht mehr verfügbar.")),
                }
            });
        design::dialog_footer(ui, |ui| {
            let draft_changed = self.draft_delete.is_some_and(|id| {
                app.snapshot.as_deref().is_none_or(|s| {
                    !s.tickets
                        .iter()
                        .any(|t| t.id == id && t.status == TicketState::Draft)
                })
            });
            let blocked = design::offline(app.online)
                .or(design::incompatible(incompatible))
                .or(design::pending(self.request.is_some()))
                .or(state_blocked)
                .or(draft_changed.then(|| {
                    crate::tr!("Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt.")
                }));
            let confirm = design::accent_button(
                ui,
                egui::Button::new(action),
                blocked,
                color.gamma_multiply(0.7),
            );
            #[cfg(test)]
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new(_test_id), confirm.rect));
            if confirm.clicked() {
                self.request = Some(app.write(
                    &self.title,
                    &self.method,
                    self.path.clone(),
                    self.body.clone(),
                ));
            }
            let cancel = ui.button(crate::tr!("Abbrechen"));
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new("test-confirmation-cancel"), cancel.rect)
            });
            if let Some(id) = self.request.filter(|_| !rejected) {
                if !app.in_flight.contains(&id) {
                    ui.label(crate::tr!("Die App gleicht die Zustellung automatisch ab."));
                }
            }
            cancel.clicked()
        })
    }

    pub(super) fn show_device_revoke(&mut self, ui: &mut egui::Ui, app: &mut App) -> bool {
        if self
            .request
            .is_some_and(|id| app.responses.get(&id).is_some_and(Result::is_ok))
        {
            return true;
        }
        if self.request.is_some_and(|id| {
            app.responses
                .get(&id)
                .is_some_and(|r| r.as_ref().is_err_and(|error| !error.uncertain))
        }) {
            self.request = None;
        }
        ui.label(crate::i18n::label(&self.help));
        ui.add_space(12.0);
        let mut close = false;
        ui.horizontal(|ui| {
            let confirm = design::accent_button(
                ui,
                egui::Button::new(crate::tr!("Zugang widerrufen")),
                design::offline(app.online).or(design::pending(self.request.is_some())),
                RED.gamma_multiply(0.7),
            );
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new("test-device-revoke-confirm"), confirm.rect)
            });
            if confirm.clicked() {
                self.request = Some(app.write(
                    crate::tr!("Gerätezugang widerrufen"),
                    "POST",
                    self.path.clone(),
                    Value::Null,
                ));
            }
            if ui
                .button(if self.request.is_some() {
                    crate::tr!("Zurück")
                } else {
                    crate::tr!("Abbrechen")
                })
                .clicked()
            {
                close = true;
            }
            if self.request.is_some() {
                ui.label(crate::tr!("Widerruf ausstehend"));
            }
        });
        close
    }
}
