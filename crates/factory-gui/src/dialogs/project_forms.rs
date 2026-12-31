use super::*;

impl FormDialog {
    pub(super) fn is_project_create(&self) -> bool {
        self.method == "POST" && self.path == "/v1/projects"
    }

    pub(super) fn show_project_create(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        height: f32,
    ) -> bool {
        self.restore_pending(app);
        if let Some(Ok(value)) = self.request.and_then(|id| app.responses.get(&id)) {
            if let Ok(project) = serde_json::from_value::<Project>(value.clone()) {
                app.set_project(Some(project.id));
            }
            return true;
        }
        self.poll_project_import_folder(ui.ctx());
        if !matches!(self.body["_create_kind"].as_str(), Some("new" | "import")) {
            return self.show_project_create_choice(ui, app, height);
        }
        let importing = self.body["_create_kind"] == "import";
        let second = !importing && self.body["_create_step"].as_u64().unwrap_or(0) == 1;
        let pending = self.request.is_some();
        let failure = self
            .request
            .and_then(|id| app.responses.get(&id))
            .and_then(|result| result.as_ref().err())
            .filter(|failure| !failure.uncertain)
            .map(|failure| failure.message.clone());
        let mut invalid = None;
        egui::ScrollArea::vertical().id_salt((self.id, "project-create", second))
            .max_height((height - design::SETTINGS_FOOTER_HEIGHT - 12.0).max(0.0))
            .min_scrolled_height(0.0).auto_shrink([false, true]).show(ui, |ui| {
                design::action_scope(ui, design::pending(pending), |ui| {
                    if second {
                        ui.label(egui::RichText::new(crate::tr!("Möchtest du eine lokale Kopie anlegen?")).strong());
                        ui.add_space(8.0);
                        ui.add(egui::Label::new(crate::tr!("Runner arbeiten für die Factory in eigenen Arbeitsverzeichnissen. Diese sind nicht für den direkten Zugriff durch Nutzer gedacht.")).wrap());
                        ui.add_space(8.0);
                        ui.add(egui::Label::new(crate::tr!("Wenn du selbst direkt am Projekt arbeiten möchtest, brauchst du eine lokale Kopie. Sie wird automatisch synchronisiert; deine lokalen Commits werden automatisch in die Factory übernommen.")).wrap());
                        ui.add_space(12.0);
                        let mut copy = self.body["_create_copy"].as_bool().unwrap_or(false);
                        let checkbox = ui.checkbox(&mut copy, crate::tr!("Lokale Kopie anlegen"));
                        #[cfg(test)]
                        ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-project-create-copy"), checkbox.rect));
                        if checkbox.changed() { self.error = None; }
                        self.body["_create_copy"] = json!(copy);
                        if copy {
                            ui.add_space(8.0);
                            self.project_create_copy_path(ui);
                            if app.snapshot.as_deref().is_none_or(|snapshot| !server_supports(snapshot, project_sync::TARGETS_CAPABILITY)) {
                                invalid = Some(crate::tr!("Factory-Server für GUI-eigene lokale Kopien aktualisieren."));
                            } else if self.body["_create_copy_path"].as_str().is_none_or(|path| path.trim().is_empty()) {
                                invalid = Some(crate::tr!("Wähle einen lokalen Ordner für die Kopie."));
                            }
                            invalid = invalid.or(design::picking(self.folder_picker.is_some()));
                        }
                    } else {
                        if importing {
                            ui.label(egui::RichText::new(crate::tr!("Importordner")).strong());
                            ui.add(egui::Label::new(self.body["_create_copy_path"].as_str().unwrap_or("")).wrap());
                            ui.label(crate::tr!("Dieser Ordner wird automatisch deine lokale Kopie. Dateien und vorhandene Git-Historie werden übernommen; .gitignore wird beachtet."));
                            if ui.button(crate::tr!("Anderen Ordner auswählen")).clicked() {
                                self.body["_create_kind"] = json!("import_pick");
                                self.open_project_folder_picker(ui.ctx());
                            }
                            ui.add_space(12.0);
                        }
                        invalid = self.project_fields(ui, app);
                    }
                });
                if let Some(message) = self.error.as_deref().or(failure.as_deref()) {
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(egui::RichText::new(message).color(RED)).wrap());
                }
                if pending && failure.is_none() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(crate::tr!("Das Projekt wird angelegt. Die Zustellung wird automatisch abgeglichen."));
                    });
                }
            });
        ui.separator();
        let (forward, back, correct) = design::dialog_footer(ui, |ui| {
            if pending {
                let correct =
                    failure.is_some() && ui.button(crate::tr!("Eingaben korrigieren")).clicked();
                return (false, false, correct);
            }
            let blocked = design::offline(app.online).or(invalid).or(design::picking(
                self.logo_picker.busy() || self.folder_picker.is_some(),
            ));
            let forward = design::accent_button(
                ui,
                egui::Button::new(if importing {
                    crate::tr!("Projekt importieren")
                } else if second {
                    crate::tr!("Projekt anlegen")
                } else {
                    crate::tr!("Weiter")
                }),
                blocked,
                BLUE.gamma_multiply(0.7),
            );
            let back = Some(ui.button(crate::tr!("Zurück")));
            #[cfg(test)]
            ui.ctx().data_mut(|data| {
                data.insert_temp(
                    egui::Id::new("test-project-create-forward"),
                    (forward.rect, forward.enabled()),
                );
                data.insert_temp(
                    egui::Id::new("test-project-create-back"),
                    back.as_ref().map(|back| back.rect),
                );
            });
            (
                forward.clicked(),
                back.is_some_and(|back| back.clicked()),
                false,
            )
        });
        if correct {
            self.request = None;
            self.error = None;
            self.body["request_id"] = json!(RequestId::new());
        }
        if back {
            if second {
                self.body["_create_step"] = json!(0);
            } else {
                self.body["_create_kind"] = Value::Null;
            }
            self.error = None;
        }
        if forward {
            match self.project_request(app) {
                Err(error) => self.error = Some(error),
                Ok(body) if !second && !importing => {
                    let _ = body;
                    self.body["_create_step"] = json!(1);
                    self.error = None;
                }
                Ok(body) => {
                    let copy = importing || self.body["_create_copy"].as_bool().unwrap_or(false);
                    let path = self.body["_create_copy_path"].as_str().unwrap_or("").trim();
                    let local_path = if copy {
                        let validated = if importing {
                            validate_import_path(path)
                        } else {
                            validate_new_copy_path(path).map(|()| path.to_owned())
                        };
                        match validated {
                            Ok(path) => Some(path),
                            Err(error) => {
                                self.error = Some(error);
                                return false;
                            }
                        }
                    } else {
                        None
                    };
                    self.request = Some(app.create_project(
                        if importing {
                            crate::tr!("Projekt importieren")
                        } else {
                            &self.title
                        },
                        body,
                        local_path,
                        importing,
                    ));
                }
            }
        }
        false
    }

    pub(super) fn show_project_create_choice(
        &mut self,
        ui: &mut egui::Ui,
        app: &App,
        height: f32,
    ) -> bool {
        egui::ScrollArea::vertical()
            .id_salt((self.id, "project-kind"))
            .max_height(height)
            .min_scrolled_height(0.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let blocked =
                    design::offline(app.online).or(design::picking(self.folder_picker.is_some()));
                let unsupported = app.snapshot.as_deref().is_none_or(|snapshot| {
                    !server_supports(snapshot, project_sync::TARGETS_CAPABILITY)
                });
                let gap = 16.0;
                let side = ((ui.available_width() - gap) / 2.0).max(0.0);
                let (new, import) = ui
                    .horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        let new = design::choice_tile(
                            ui,
                            side,
                            egui_phosphor::regular::PLUS,
                            crate::tr!("Neues Projekt"),
                            blocked,
                        );
                        let import = design::choice_tile(
                            ui,
                            side,
                            egui_phosphor::regular::FOLDER_SIMPLE,
                            crate::tr!("Lokalen Ordner importieren"),
                            blocked.or(unsupported.then_some(crate::tr!(
                                "Factory-Server für GUI-eigene lokale Kopien aktualisieren."
                            ))),
                        );
                        (new, import)
                    })
                    .inner;
                #[cfg(test)]
                ui.ctx().data_mut(|data| {
                    data.insert_temp(egui::Id::new("test-project-kind-new"), new.rect);
                    data.insert_temp(
                        egui::Id::new("test-project-kind-import"),
                        (import.rect, import.enabled()),
                    );
                });
                if new.clicked() {
                    self.body["_create_kind"] = json!("new");
                    self.body["_create_copy"] = json!(false);
                    self.body["_create_copy_path"] = json!("");
                    self.body["_create_step"] = json!(0);
                    self.error = None;
                }
                if import.clicked() {
                    self.body["_create_copy_path"] = json!("");
                    self.body["_create_kind"] = json!("import_pick");
                    self.error = None;
                    self.open_project_folder_picker(ui.ctx());
                }
                if self.folder_picker.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(crate::tr!("Ordnerauswahl geöffnet …"));
                    });
                }
                if let Some(error) = &self.error {
                    ui.colored_label(RED, error);
                }
            });
        false
    }

    pub(super) fn open_project_folder_picker(&mut self, context: &egui::Context) {
        let (send, receive) = std::sync::mpsc::channel();
        self.folder_picker = Some(receive);
        #[cfg(not(test))]
        {
            let context = context.clone();
            crate::native_dialog::spawn(move || {
                let path = rfd::FileDialog::new()
                    .pick_folder()
                    .and_then(|path| path.into_os_string().into_string().ok());
                let _ = send.send(path);
                context.request_repaint();
            });
        }
        #[cfg(test)]
        let _ = (send, context);
    }

    pub(super) fn poll_project_import_folder(&mut self, context: &egui::Context) {
        if self.body["_create_kind"] != "import_pick" {
            return;
        }
        let selection = self.folder_picker.as_ref().map(|picker| picker.try_recv());
        match selection {
            Some(Ok(Some(path))) => {
                match validate_import_path(&path) {
                    Ok(path) => {
                        if self.body["name"]
                            .as_str()
                            .is_none_or(|name| name.trim().is_empty())
                        {
                            self.body["name"] = json!(std::path::Path::new(&path)
                                .file_name()
                                .map(|name| name.to_string_lossy().to_string())
                                .unwrap_or_default());
                        }
                        self.body["_create_copy_path"] = json!(path);
                        self.body["_create_kind"] = json!("import");
                        self.body["_create_step"] = json!(0);
                        self.body["_create_copy"] = json!(true);
                        self.error = None;
                    }
                    Err(error) => {
                        self.error = Some(error);
                        self.body["_create_kind"] = Value::Null;
                    }
                }
                self.folder_picker = None;
            }
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(Duration::from_millis(100));
            }
            _ => {
                self.folder_picker = None;
                self.body["_create_kind"] = if self.body["_create_copy_path"]
                    .as_str()
                    .is_some_and(|path| !path.is_empty())
                {
                    json!("import")
                } else {
                    Value::Null
                };
            }
        }
    }

    pub(super) fn project_create_copy_path(&mut self, ui: &mut egui::Ui) {
        if let Some(picker) = &self.folder_picker {
            match picker.try_recv() {
                Ok(path) => {
                    if let Some(path) = path {
                        self.body["_create_copy_path"] = json!(path);
                        self.error = None;
                    }
                    self.folder_picker = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(100))
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.folder_picker = None,
            }
        }
        let mut path = self.body["_create_copy_path"]
            .as_str()
            .unwrap_or("")
            .to_owned();
        design::settings_field(ui, crate::tr!("Lokaler Pfad"), |ui| {
            ui.horizontal(|ui| {
                let width = (ui.available_width()
                    - design::ICON_BUTTON_SIZE
                    - ui.spacing().item_spacing.x
                    - design::INPUT_MARGIN.sum().x)
                    .max(1.0);
                let input = ui.add(
                    design::singleline(&mut path)
                        .hint_text(design::input_hint(crate::tr!("/pfad/zur/lokalen-kopie")))
                        .desired_width(width),
                );
                if input.changed() {
                    self.error = None;
                }
                if design::icon_button(
                    ui,
                    egui_phosphor::regular::FOLDER_OPEN,
                    crate::tr!("Ordner für lokale Kopie auswählen"),
                    design::picking(self.folder_picker.is_some()),
                )
                .clicked()
                {
                    self.open_project_folder_picker(ui.ctx());
                }
            });
        });
        self.body["_create_copy_path"] = json!(path);
        ui.small(crate::tr!("Wähle einen leeren Ordner oder einen neuen absoluten Pfad. Vorhandene Dateien werden nicht überschrieben."));
    }

    pub(crate) fn stage_in_project_settings(&mut self) {
        if self.saves_project_settings() && self.settings_baseline.is_none() {
            self.settings_baseline = Some(self.body.clone());
        }
    }

    pub(crate) fn settings_dirty(&self) -> bool {
        self.settings_baseline.as_ref().is_some_and(|baseline| {
            self.body.as_object().is_some_and(|body| {
                body.iter().any(|(key, value)| {
                    !matches!(key.as_str(), "request_id" | "expected_revision")
                        && baseline.get(key) != Some(value)
                })
            })
        })
    }

    pub(crate) fn settings_payload(&self, app: &App) -> Result<Value, String> {
        if self.path.ends_with("/mirror") && self.folder_picker.is_some() {
            return Err(crate::tr!("Die Ordnerauswahl ist noch geöffnet.").into());
        }
        if self.path.ends_with("/mirror") {
            return self.personal_path_payload(app);
        }
        if self.is_project_editor() {
            if self.logo_picker.busy() {
                return Err(crate::tr!("Die Bildauswahl ist noch geöffnet.").into());
            }
            if self.folder_picker.is_some() {
                return Err(crate::tr!("Die Ordnerauswahl ist noch geöffnet.").into());
            }
            if self.body["name"]
                .as_str()
                .is_none_or(|name| name.trim().is_empty())
            {
                return Err(crate::tr!("Bitte einen Projektnamen eingeben.").into());
            }
            self.project_request(app)
        } else {
            Ok(self.body.clone())
        }
    }

    pub(super) fn personal_path_payload(&self, app: &App) -> Result<Value, String> {
        let mut body = self.body.clone();
        let path = body["path"].as_str().unwrap_or_default().trim();
        if path.is_empty() {
            return Ok(body);
        }
        let state = self
            .path
            .strip_prefix("/v1/projects/")
            .and_then(|tail| tail.strip_suffix("/mirror"))
            .and_then(|id| id.parse::<ProjectId>().ok())
            .and_then(|id| crate::project_sync_view::state(app, id));
        let verified = state
            .filter(|s| s.conflict.is_empty())
            .and_then(|s| s.head.as_deref())
            .and_then(|head| crate::personal_checkout::checked_copy(path, head).ok())
            .and_then(|path| path.into_os_string().into_string().ok())
            .ok_or_else(|| {
                crate::tr!("Arbeitskopie nicht verfügbar. Pfad und bestätigten Git-Stand prüfen.")
                    .to_owned()
            })?;
        body["path"] = json!(verified);
        Ok(body)
    }

    pub(crate) fn saves_project_settings(&self) -> bool {
        self.is_project_update()
            || self.path.starts_with("/v1/projects/")
                && ["/session-limit", "/supervisor", "/token-budget", "/mirror"]
                    .iter()
                    .any(|suffix| self.path.ends_with(suffix))
    }

    pub(crate) fn is_project_update(&self) -> bool {
        is_project_update(&self.method, &self.path)
    }

    pub(crate) fn matches_body(&self, other: &Value) -> bool {
        same_form_body(&self.method, &self.path, &self.body, other)
    }

    pub(super) fn is_project_editor(&self) -> bool {
        (self.method == "POST" && self.path == "/v1/projects") || self.is_project_update()
    }

    pub(super) fn is_project_delete(&self) -> bool {
        self.method == "DELETE" && self.body.get("confirm_name").is_some()
    }

    pub(crate) fn deleting_project(&self) -> Option<ProjectId> {
        self.is_project_delete()
            .then(|| self.path.strip_prefix("/v1/projects/")?.parse().ok())
            .flatten()
    }

    pub(super) fn project_fields(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
    ) -> Option<&'static str> {
        let editing = self.method == "PATCH";
        let mut name = self.body["name"].as_str().unwrap_or("").to_owned();
        let mut key = self.body["key"].as_str().unwrap_or("").to_owned();
        let mut changed = false;
        let name_field = design::settings_field(ui, "Name", |ui| {
            ui.add(design::singleline(&mut name).desired_width(f32::INFINITY))
        });
        changed |= name_field.changed();
        let key_field = design::settings_field(ui, crate::tr!("Projektkürzel"), |ui| {
            ui.add(
                design::singleline(&mut key)
                    .hint_text(design::input_hint(if editing {
                        crate::tr!("z. B. WOAI")
                    } else {
                        crate::tr!("Leer lassen für ein automatisches Kürzel")
                    }))
                    .desired_width(f32::INFINITY),
            )
        });
        changed |= key_field.changed();
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                egui::Id::new("test-project-basic-field-rects"),
                [name_field.rect, key_field.rect],
            )
        });
        if editing {
            ui.colored_label(
                MUTED,
                crate::tr!("Das Repository wird von der Factory verwaltet."),
            );
            let mut enabled = self.body["cross_project_logs"].as_bool().unwrap_or(false);
            if ui
                .checkbox(
                    &mut enabled,
                    crate::tr!("Logs anderer Projekte und der Factory lesen"),
                )
                .changed()
            {
                self.body["cross_project_logs"] = json!(enabled);
                changed = true;
            }
        }
        if let Some(error) = self.logo_picker.show(
            ui,
            &mut self.body,
            editing,
            design::pending(self.request.is_some()),
        ) {
            app.notice_error(error);
        }
        if changed {
            self.error = None;
            self.body["name"] = json!(name);
            self.body["key"] = json!(key);
        }
        design::picking(self.logo_picker.busy()).or(name
            .trim()
            .is_empty()
            .then_some(crate::tr!("Gib einen Namen ein.")))
    }

    pub(super) fn project_mirror_fields(&mut self, ui: &mut egui::Ui, app: &App) -> bool {
        use std::sync::mpsc::TryRecvError;
        if let Some(picker) = &self.folder_picker {
            match picker.try_recv() {
                Ok(path) => {
                    if let Some(path) = path {
                        self.body["path"] = json!(path);
                        self.error = None;
                    }
                    self.folder_picker = None;
                }
                Err(TryRecvError::Empty) => {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(150));
                }
                Err(TryRecvError::Disconnected) => self.folder_picker = None,
            }
        }
        let project = self
            .path
            .strip_prefix("/v1/projects/")
            .and_then(|tail| tail.strip_suffix("/mirror"))
            .and_then(|id| id.parse::<ProjectId>().ok())
            .and_then(|id| {
                app.snapshot
                    .as_ref()?
                    .projects
                    .iter()
                    .find(|project| project.id == id)
            });
        if project.is_none_or(|project| project.repository != "factory:managed") {
            ui.label(crate::tr!(
                "Lokale Spiegelkopien sind nur für Factory-verwaltete Projekte verfügbar."
            ));
            return false;
        }
        let runners: Vec<_> = app
            .local_runners
            .iter()
            .filter(|runner| runner.visible(&app.server))
            .collect();
        if runners.is_empty() {
            ui.label(crate::tr!(
                "Auf diesem Desktop ist kein lokaler Runner eingerichtet."
            ));
            return false;
        }
        let mut runner = serde_json::from_value::<RunnerId>(self.body["runner_id"].clone())
            .ok()
            .filter(|id| runners.iter().any(|candidate| candidate.id == *id))
            .unwrap_or(runners[0].id);
        let previous = runner;
        design::settings_field(ui, crate::tr!("Lokaler Runner"), |ui| {
            let selected = runners
                .iter()
                .find(|candidate| candidate.id == runner)
                .map_or_else(
                    || crate::tr!("Runner nicht verfügbar").into(),
                    |candidate| candidate.name.clone(),
                );
            let selector = egui::ComboBox::from_id_salt("project-mirror-runner")
                .selected_text(selected)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for candidate in &runners {
                        if design::navigation_row(ui, &candidate.name, candidate.id == runner, None)
                            .clicked()
                        {
                            runner = candidate.id;
                            ui.close();
                        }
                    }
                });
            design::action_tooltip(ui, selector.response, None);
        });
        if runner != previous {
            self.body["runner_id"] = json!(runner);
            self.body["path"] = json!(project
                .and_then(|project| project.mirrors.get(&runner))
                .map_or("", |mirror| mirror.path.as_str()));
        }
        let mut path = self.body["path"].as_str().unwrap_or("").to_owned();
        design::settings_field(ui, crate::tr!("Lokaler Testordner"), |ui| {
            ui.add_enabled_ui(self.folder_picker.is_none(), |ui| {
                ui.horizontal(|ui| {
                    let width = (ui.available_width()
                        - design::ICON_BUTTON_SIZE
                        - ui.spacing().item_spacing.x
                        - design::INPUT_MARGIN.sum().x)
                        .max(1.0);
                    let field = ui.add(
                        design::singleline(&mut path)
                            .hint_text(design::input_hint(crate::tr!("/pfad/zur/testkopie")))
                            .desired_width(width),
                    );
                    let folder = design::icon_button(
                        ui,
                        egui_phosphor::regular::FOLDER_OPEN,
                        crate::tr!("Testordner auswählen"),
                        design::pending(self.request.is_some())
                            .or(design::picking(self.folder_picker.is_some())),
                    );
                    if folder.clicked() {
                        let (send, receive) = std::sync::mpsc::channel();
                        let ctx = ui.ctx().clone();
                        let current = std::path::PathBuf::from(path.trim());
                        crate::native_dialog::spawn(move || {
                            let mut picker = rfd::FileDialog::new()
                                .set_title(crate::tr!("Testordner auswählen"));
                            if current.parent().is_some_and(|parent| parent.is_dir()) {
                                picker = picker.set_directory(current.parent().unwrap());
                            }
                            let _ = send.send(
                                picker
                                    .pick_folder()
                                    .and_then(|path| path.into_os_string().into_string().ok()),
                            );
                            ctx.request_repaint();
                        });
                        self.folder_picker = Some(receive);
                    }
                    if field.changed() {
                        self.error = None;
                    }
                });
            });
        });
        self.body["runner_id"] = json!(runner);
        self.body["path"] = json!(path.trim());
        ui.colored_label(
            MUTED,
            crate::tr!(
                "Die Arbeitskopie selbst verschieben; hier nur den neuen Pfad registrieren."
            ),
        );
        self.folder_picker.is_none()
    }

    pub(super) fn project_request(&self, app: &App) -> Result<Value, String> {
        let mut body = self.body.clone();
        body.as_object_mut().unwrap().remove("runner_mapping");
        let name = body["name"].as_str().unwrap_or("").trim().to_owned();
        if name.is_empty() {
            return Err(crate::tr!("Bitte einen Projektnamen eingeben.").into());
        }
        let key = body["key"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        body.as_object_mut().unwrap().remove("_repository_kind");
        for key in [
            "_create_kind",
            "_create_step",
            "_create_copy",
            "_create_copy_path",
        ] {
            body.as_object_mut().unwrap().remove(key);
        }
        let existing = self
            .path
            .strip_prefix("/v1/projects/")
            .and_then(|id| id.parse::<ProjectId>().ok())
            .and_then(|id| {
                app.snapshot
                    .as_ref()?
                    .projects
                    .iter()
                    .find(|project| project.id == id)
            });
        if self.is_project_update() {
            body.as_object_mut().unwrap().remove("runner_mapping");
        }
        body["name"] = json!(name);
        if !key.is_empty()
            && (key.len() > 10
                || !key.starts_with(|c: char| c.is_ascii_uppercase())
                || !key
                    .bytes()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()))
        {
            return Err(crate::tr!("Das Projektkürzel muss mit einem Buchstaben beginnen und darf höchstens 10 Buchstaben oder Ziffern enthalten.").into());
        }
        if key.is_empty() && existing.is_some_and(|p| !p.key.is_empty()) {
            return Err(crate::tr!("Das Projektkürzel darf nicht leer sein.").into());
        }
        body["key"] = json!((!key.is_empty()).then_some(key));
        if self.method == "PATCH" {
            body["repository"] = Value::Null;
            body["base_branch"] = Value::Null;
        } else {
            body["base_branch"] = json!("main");
            body["repository"] = json!("factory:managed");
        }
        Ok(body)
    }
}
