//! Project and Factory settings, with drafts retained across navigation.
use crate::{
    app::App,
    design,
    dialogs::{read_content, Dialog},
};
use factory_core::*;
use factory_protocol::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProjectSection {
    General,
    // Legacy mirror forms are retained only for saved-batch regression fixtures.
    #[cfg(test)]
    Mirrors,
    Models,
    DefaultModels,
    Skills,
    Mcps,
    Values,
    Limits,
    Supervisor,
    Devices,
    Language,
}
impl ProjectSection {
    pub const ALL: [Self; 7] = [
        Self::General,
        Self::Models,
        Self::Skills,
        Self::Mcps,
        Self::Values,
        Self::Limits,
        Self::Supervisor,
    ];
    pub const FACTORY: [Self; 7] = [
        Self::Models,
        Self::DefaultModels,
        Self::Skills,
        Self::Mcps,
        Self::Values,
        Self::Devices,
        Self::Language,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::General => crate::tr!("Allgemein"),
            #[cfg(test)]
            Self::Mirrors => crate::tr!("Lokale Spiegelkopie"),
            Self::Models => crate::tr!("Modell-Anbieter"),
            Self::DefaultModels => crate::tr!("Default-Modelle"),
            Self::Skills => "Skills",
            Self::Mcps => "MCPs",
            Self::Values => crate::tr!("Werte und Secrets"),
            Self::Limits => "Limits",
            Self::Supervisor => "Supervisor",
            Self::Devices => crate::tr!("Geräte und Zugänge"),
            Self::Language => {
                if crate::i18n::is_german() {
                    "Sprache"
                } else {
                    crate::tr!("Language")
                }
            }
        }
    }
}

pub struct ProjectSettings {
    pub project: Option<ProjectId>,
    pub selected: ProjectSection,
    pub panes: BTreeMap<ProjectSection, Vec<Dialog>>,
    batch: Option<SaveBatch>,
    confirm_close: bool,
    language_draft: Option<crate::i18n::Language>,
    values: crate::values_settings::View,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Write {
    form: Option<RequestId>,
    label: String,
    method: String,
    path: String,
    body: Value,
    retry: Option<u64>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct SaveBatch {
    remaining: VecDeque<Write>,
    current: (Write, u64),
    retry_needed: bool,
    saved: usize,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct StoredSave {
    pub server: String,
    project: ProjectId,
    batch: SaveBatch,
}
impl StoredSave {
    pub fn request(&self) -> u64 {
        self.batch.current.1
    }
}

pub(crate) fn saved_pane_draft<T: serde::de::DeserializeOwned>(app: &App, path: &str) -> Option<T> {
    let draft = app
        .settings
        .form_drafts
        .iter()
        .find(|d| d.server == app.server && d.method == "PUT" && d.path == path)?;
    serde_json::from_value(draft.body.clone()).ok()
}

pub(crate) fn advance_background(app: &mut App) {
    let batches = app.settings.project_saves.clone();
    for save in batches
        .into_iter()
        .filter(|save| save.server == app.server)
        .collect::<Vec<_>>()
    {
        let id = save.request();
        if matches!(&app.dialog, Some(Dialog::ProjectSettings(settings)) if settings.owns_request(id))
        {
            continue;
        }
        let mut settings = ProjectSettings::new(save.project);
        settings.batch = Some(save.batch);
        if app.responses.contains_key(&id) {
            settings.advance(app, save.project);
        } else if app.online && !app.settings.pending.iter().any(|r| r.id == id) {
            // A receipt may have been removed from the transport journal just before
            // shutdown. Reconstruct the exact immutable operation, not a fresh save.
            let write = &settings.batch.as_ref().unwrap().current.0;
            let request = crate::persistence::PendingWrite {
                import_existing: false,
                local_copy_path: None,
                id,
                server: save.server,
                label: write.label.clone(),
                method: write.method.clone(),
                path: write.path.clone(),
                body: write.body.clone(),
            };
            app.settings.pending.push(request);
            app.settings_dirty = true;
            app.retry(id);
        }
    }
}
impl ProjectSettings {
    pub fn new(project: ProjectId) -> Self {
        Self {
            project: Some(project),
            selected: ProjectSection::General,
            panes: BTreeMap::new(),
            batch: None,
            confirm_close: false,
            language_draft: None,
            values: Default::default(),
        }
    }
    pub fn factory() -> Self {
        Self {
            project: None,
            selected: ProjectSection::Models,
            panes: BTreeMap::new(),
            batch: None,
            confirm_close: false,
            language_draft: None,
            values: Default::default(),
        }
    }
    pub fn persist(&self, app: &mut App) {
        for pane in self.panes.values().flatten() {
            if matches!(pane, Dialog::Form(form) if form.settings_baseline.is_some() && !form.settings_dirty())
            {
                continue;
            }
            pane.persist_drafts(app);
        }
    }
    pub fn title(&self, app: &App) -> String {
        let Some(id) = self.project else {
            return crate::tr!("Factory-Einstellungen").into();
        };
        app.snapshot
            .as_ref()
            .and_then(|s| s.projects.iter().find(|p| p.id == id))
            .map_or_else(
                || crate::tr!("Projekteinstellungen").into(),
                |p| crate::tr!("Projekteinstellungen - {}", p.name),
            )
    }
    pub fn show(&mut self, ui: &mut egui::Ui, app: &mut App, height: f32) -> bool {
        let project = self.project;
        let saving = if let Some(project) = project {
            if self.advance(app, project) {
                return true;
            }
            self.batch.is_some()
                || app
                    .settings
                    .project_saves
                    .iter()
                    .any(|save| save.server == app.server && save.project == project)
        } else {
            app.language_save.is_some() || crate::model_settings::factory_defaults_saving(app)
        };
        let bottom = ui.cursor().top() + height;
        let view_height = (height - design::SETTINGS_FOOTER_HEIGHT - 24.0).max(24.0);
        let view_close = design::action_scope(
            ui,
            design::saving(saving).or(self
                .confirmation_open()
                .then_some(crate::tr!("Schließe zuerst die Bestätigung ab."))),
            |ui| {
                ui.set_max_height(view_height);
                self.show_mode(ui, app, view_height, false)
            },
        )
        .inner;
        // Paint the divider without consuming another layout row.
        ui.add_space(4.0);
        ui.painter().hline(
            ui.available_rect_before_wrap().x_range(),
            ui.cursor().top(),
            egui::Stroke::new(1.0_f32, design::SEPARATOR_COLOR),
        );
        if self.selected == ProjectSection::Values {
            return self.values_footer(ui, bottom, saving)
                && (project.is_none() || self.request_close(app));
        }
        let language = self
            .language_draft
            .filter(|language| *language != app.settings.language);
        let blocked = if let Some(project) = project {
            let dirty = self.has_changes(app, project);
            let pending = self.has_pending(app, project);
            design::offline(app.online)
                .or(design::saving(saving))
                .or((!dirty && !pending).then_some(crate::tr!("Keine Änderungen zum Speichern.")))
        } else {
            let can_save =
                language.is_some() || crate::model_settings::factory_defaults_can_save(app);
            design::saving(saving).or_else(|| {
                if can_save {
                    None
                } else {
                    design::offline(app.online).or(Some(crate::tr!(
                        "Keine speicherbaren Änderungen vorhanden."
                    )))
                }
            })
        };
        let (save, cancel) = design::settings_footer(ui, bottom, |ui| {
            let save = design::settings_save_button(ui, blocked);
            let cancel = design::button(
                ui,
                egui::Button::new(crate::tr!("Abbrechen")),
                design::saving(saving),
            );
            #[cfg(test)]
            ui.ctx().data_mut(|data| {
                let (cancel_id, bottom_id) = if project.is_some() {
                    ("test-project-settings-cancel", "test-project-footer-bottom")
                } else {
                    (
                        "test-factory-settings-cancel",
                        "test-factory-settings-footer-bottom",
                    )
                };
                data.insert_temp(egui::Id::new(cancel_id), cancel.rect);
                data.insert_temp(egui::Id::new(bottom_id), bottom);
            });
            (save.clicked(), cancel.clicked())
        });
        if save {
            if let Some(project) = project {
                self.start_save(app, project);
            } else {
                crate::model_settings::save_factory_defaults(app);
                if let Some(language) = language {
                    let mut settings = app.settings.clone();
                    settings.language = language;
                    app.language_save = Some((language, app.backend.persist_confirmed(settings)));
                }
            }
        }
        (cancel || view_close) && (project.is_none() || self.request_close(app))
    }

    fn values_footer(&self, ui: &mut egui::Ui, bottom: f32, saving: bool) -> bool {
        design::settings_footer(ui, bottom, |ui| {
            let blocked = design::saving(saving).or(self
                .confirmation_open()
                .then_some(crate::tr!("Schließe zuerst die Bestätigung ab.")));
            design::button(ui, egui::Button::new(crate::tr!("Schließen")), blocked).clicked()
        })
    }

    pub(crate) fn owns_request(&self, id: u64) -> bool {
        self.batch
            .as_ref()
            .is_some_and(|batch| batch.current.1 == id)
    }

    pub(crate) fn confirmation_open(&self) -> bool {
        self.confirm_close || self.values.dialog_open()
    }

    fn show_mode(&mut self, ui: &mut egui::Ui, app: &mut App, height: f32, embedded: bool) -> bool {
        let mut close = false;
        ui.horizontal_top(|ui| {
            let nav_width=(ui.available_width()*0.27).clamp(215.0,245.0);
            let _nav=settings_column(ui,egui::vec2(nav_width,height),|ui| {
                egui::ScrollArea::vertical().id_salt((self.project,"project-settings-nav")).max_height(height).show(ui,|ui| {
                    // Rows use the scroll viewport's available width. Reapplying
                    // nav_width here would add the scrollbar width to the column
                    // and feed fractional-pixel overflow into modal centering.
                    for &section in if self.project.is_some() {ProjectSection::ALL.as_slice()} else {ProjectSection::FACTORY.as_slice()} {
                        let row=design::navigation_row(ui,section.title(),self.selected==section,None);
                        #[cfg(test)]
                        ui.ctx().data_mut(|data|data.insert_temp(egui::Id::new(("test-project-section",section.title())),row.rect));
                        if row.clicked() {
                            if let Some(panes)=self.panes.get(&self.selected) {for pane in panes {
                                if !matches!(pane, Dialog::Form(form) if form.settings_baseline.is_some()) {
                                    pane.persist_drafts(app);
                                }
                            }}
                            self.selected=section;
                        }
                    }
                });
            });
            ui.separator();
             let _pane=settings_column(ui,egui::vec2(ui.available_width(),height),|ui| {
                 let pane_width=ui.available_width();
                 let pane_bottom=ui.cursor().top()+height;
                let mut content=|ui:&mut egui::Ui| {
                ui.set_width(pane_width);
                  if self.project.is_some_and(|id| !app.snapshot.as_ref().is_some_and(|s| s.projects.iter().any(|p| p.id == id))) {
                      ui.label(crate::tr!("Dieses Projekt ist im aktuellen Serverstand nicht mehr verfügbar. Entwürfe bleiben erhalten."));
                      return;
                 }
                  match (self.selected, self.project) {
                     (ProjectSection::Values, project) => {
                         self.values.show(ui, app, project, pane_bottom);
                         return;
                     }
                      (ProjectSection::Language, None) => {
                          self.show_language(ui, app, pane_bottom);
                          return;
                      }
                     (ProjectSection::Skills, Some(id)) => {
                          crate::skill_settings::show(ui, app, id, pane_bottom);
                         return;
                     }
                     (ProjectSection::Skills, None) => {
                         crate::factory_skills::show(ui, app, pane_bottom);
                         return;
                     }
                     (ProjectSection::Mcps, Some(id)) => {
                          crate::mcp_settings::show_project(ui, app, id, pane_bottom);
                         return;
                     }
                     (ProjectSection::Mcps, None) => {
                         crate::mcp_settings::show_catalog(ui, app, pane_bottom);
                         return;
                     }
                     _ => {}
                 }
                 if matches!(self.selected, ProjectSection::Models | ProjectSection::DefaultModels) {
                    if let Some(id) = self.project {
                        crate::model_settings::show_project(ui, app, id, pane_bottom);
                    } else if self.selected == ProjectSection::DefaultModels {
                        crate::model_settings::show_factory(ui, app, Some(pane_bottom));
                    } else {
                        let max_height = (pane_bottom-ui.cursor().top()).max(0.0);
                        egui::ScrollArea::vertical().id_salt("model-providers").max_height(max_height)
                            .show(ui, |ui| crate::model_settings::show_factory(ui, app, None));
                    }
                    return;
                }
                  if self.project.is_some() && matches!(self.selected,
                      ProjectSection::General
                          | ProjectSection::Limits | ProjectSection::Supervisor
                  ) {
                     design::section_heading(ui, self.selected.title());
                  }
                   if self.selected == ProjectSection::Devices {
                        design::section_heading(ui, self.selected.title());
                  }
                 let panes=self.panes.entry(self.selected).or_default();
                if panes.is_empty() {
                    if let Some(dialog)=content(app,self.project,self.selected) {panes.push(dialog);}
                    else {ui.label(crate::tr!("Dieses Projekt ist im aktuellen Serverstand nicht mehr verfügbar."));return;}
                 }
                 if self.selected == ProjectSection::Supervisor {
                     if let Some(Dialog::Read { request, .. }) = panes.last() {
                         if let Some(result) = app.responses.get(request) {
                             match result {
                                 Ok(value) if value.is_null() => {
                                     ui.label(crate::tr!("Der Supervisor ist für dieses Projekt noch nicht eingerichtet."));
                                     return;
                                 }
                                 Ok(value) => {
                                     if let Ok(policy) = serde_json::from_value::<SupervisorPolicy>(value.clone()) {
                                         let mut editor = Some(Dialog::form(
                                             "Supervisor", "", "PUT", format!("/v1/projects/{}/supervisor", policy.project_id),
                                             json!(SetSupervisor {
                                                 request_id: RequestId::new(),
                                                 expected_revision: policy.revision,
                                                 stream_id: policy.stream_id,
                                                 enabled: policy.enabled,
                                                 evaluation_budget: policy.remaining_evaluations,
                                                 interval_seconds: policy.interval_seconds,
                                             }),
                                         ));
                                         restore_form(app, &mut editor);
                                         *panes.last_mut().unwrap() = editor.unwrap();
                                     } else {
                                         ui.label(crate::tr!("Keine Supervisor-Einstellungen verfügbar."));
                                         return;
                                     }
                                 }
                                 Err(_) => {
                                     if design::button(ui, egui::Button::new(crate::tr!("Erneut laden")), design::offline(app.online)).clicked() {
                                         if let Some(pane) = content(app, self.project, self.selected) {
                                             *panes.last_mut().unwrap() = pane;
                                         }
                                     }
                                     return;
                                 }
                             }
                         }
                     }
                 }
                 let staging = matches!(panes.last(), Some(Dialog::Form(form)) if form.settings_dirty());
                 let back=panes.len()>1 && !staging && design::button(ui, egui::Button::new(crate::tr!("Zurück zur Übersicht")), None).clicked();
                 if back {if let Some(pane)=panes.pop() {
                     if !matches!(&pane, Dialog::Form(form) if form.settings_baseline.is_some()) {
                         pane.persist_drafts(app);
                     }
                 }}
                let remaining=(height-100.0).max(80.0);
                let pane=panes.last_mut().expect("project pane initialized");
                let pane_close=match pane {
                    Dialog::Form(form)=>form.show_in_settings(ui,app,pane_bottom,(remaining-145.0).max(40.0)),
                     Dialog::Read {request,path,..}=>{
                         let devices = self.selected == ProjectSection::Devices;
                         let scroll = if devices { egui::ScrollArea::vertical().max_height((pane_bottom-ui.cursor().top()).max(0.0)) }
                             else { egui::ScrollArea::both().max_height((remaining-50.0).max(40.0)) };
                         scroll.id_salt((self.project,self.selected,"read")).show(ui,|ui| {
                            match app.responses.get(request).cloned() {
                                Some(Ok(value))=>read_content(ui,app,&value,path),
                                Some(Err(error))=>{
                                    if self.selected == ProjectSection::Devices {
                                        let shown = egui::Id::new(("devices-load-error", *request));
                                        if !ui.ctx().data_mut(|d| d.get_temp::<bool>(shown).unwrap_or(false)) {
                                            ui.ctx().data_mut(|d| d.insert_temp(shown, true));
                                            app.notice_error(crate::tr!("Gerätezugänge konnten nicht geladen werden."));
                                            app.action_errors.push((crate::overview::now_ms(), error.message));
                                         }
                                     } else { ui.colored_label(crate::app::RED,error.message); }
                                 }
                                 None=>{crate::skeleton::show(ui, crate::skeleton::Kind::Form);}
                             }
                        });
                        if self.selected != ProjectSection::Devices {
                            if let Some(Ok(value))=app.responses.get(request) {if design::button(ui, egui::Button::new(crate::tr!("Exportieren …")), None).clicked() {app.backend.save_json("yoloforge-projekteinstellungen.json",value.clone());}}
                        }
                        false
                    }
                    _=>{ui.label(crate::tr!("Diese Ansicht bitte über die Hauptnavigation öffnen."));false}
                };
                 if pane_close {
                      if panes.len()>1 {if let Some(pane)=panes.pop() {pane.persist_drafts(app);}}
                      else if embedded {
                        if let Some(pane)=panes.pop() {pane.persist_drafts(app);}
                        self.selected=ProjectSection::Models;
                    } else {close=true;}
                }
                  if let Some(mut next)=app.dialog.take() {
                      if self.project.is_some() {
                          if let Dialog::Form(form) = &mut next { form.stage_in_project_settings(); }
                      }
                      self.panes.entry(self.selected).or_default().push(next);
                  }
                };
                if embedded {
                    egui::ScrollArea::both().id_salt("factory-settings-page-content").max_height(height).auto_shrink([false,false]).show(ui,content);
                } else {content(ui);}
            });
            #[cfg(test)]
            ui.ctx().data_mut(|data|data.insert_temp(egui::Id::new("test-settings-geometry"),(height,_nav.response.rect,_pane.response.rect)));
        });
        close
    }

    fn show_language(&mut self, ui: &mut egui::Ui, app: &mut App, bottom: f32) {
        use crate::i18n::Language;
        let draft = self.language_draft.get_or_insert(app.settings.language);
        let saving = app.language_save.is_some();
        let content_height = (bottom - ui.cursor().top()).max(0.0);
        egui::ScrollArea::vertical()
            .id_salt("language-settings-content")
            .max_height(content_height)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                design::section_heading(ui, crate::tr!("Language"));
                ui.add_enabled_ui(!saving, |ui| {
                    let _combo = egui::ComboBox::from_id_salt("ui-language")
                        .selected_text(draft.label())
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            for language in Language::ALL {
                                let _option =
                                    ui.selectable_value(draft, language, language.label());
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(
                                        egui::Id::new(("test-language-option", language.label())),
                                        _option.rect,
                                    )
                                });
                            }
                        });
                    let _combo =
                        design::action_tooltip(ui, _combo.response, design::saving(saving));
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("test-language-combo"), _combo.rect)
                    });
                });
                ui.add_space(design::SETTINGS_FIELD_GAP);
                ui.label(crate::tr!("This setting applies only to this device."));
            });
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/project_settings/support/impl_ProjectSettings.rs"
));

fn settings_write(project: ProjectId, method: &str, path: &str) -> bool {
    let base = format!("/v1/projects/{project}");
    match (method, path.strip_prefix(&base)) {
        ("PATCH", Some("")) => true,
        ("POST", Some("/session-limit")) => true,
        ("PUT", Some("/supervisor" | "/token-budget" | "/models" | "/skills" | "/mcp/local")) => {
            true
        }
        _ => false,
    }
}

fn valid_limit(value: &Value) -> bool {
    value.as_u64().is_some_and(|n| (1..=16).contains(&n))
}

fn send_write(app: &mut App, write: &Write) -> u64 {
    if let Some(id) = write.retry {
        if !app.in_flight.contains(&id)
            && app.responses.get(&id).is_none_or(|result| result.is_err())
        {
            app.responses.remove(&id);
            app.retry(id);
        }
        id
    } else {
        app.write(
            &write.label,
            &write.method,
            write.path.clone(),
            write.body.clone(),
        )
    }
}

fn content(app: &mut App, id: Option<ProjectId>, section: ProjectSection) -> Option<Dialog> {
    if id.is_none() {
        let mut result = match section {
            ProjectSection::Devices => {
                app.read(crate::tr!("Geräte und Zugänge"), "/v1/devices".into());
                app.dialog.take()
            }
            _ => None,
        };
        restore_form(app, &mut result);
        return result;
    }
    let id = id?;
    let p = app
        .snapshot
        .as_ref()?
        .projects
        .iter()
        .find(|p| p.id == id)?
        .clone();
    if section == ProjectSection::General {
        retire_runner_drafts(app, &p);
    }
    let saved = app.dialog.take();
    match section {
        ProjectSection::General => app.project_editor(Some(&p)),
        #[cfg(test)]
        ProjectSection::Mirrors => {
            let local = app
                .local_runners
                .iter()
                .find(|runner| runner.visible(&app.server));
            let runner = local.map(|runner| runner.id).unwrap_or_else(RunnerId::new);
            let mirror = p
                .mirrors
                .get(&runner)
                .map_or("", |mirror| mirror.path.as_str());
            app.dialog = Some(Dialog::form(
                crate::tr!("Lokale Spiegelkopie"),
                &crate::tr!("Jeder Desktop kann einen eigenen Checkout des bestätigten Factory-Projektstands erhalten."),
                "PUT",
                format!("/v1/projects/{}/mirror", p.id),
                json!(SetProjectMirror {
                    request_id: RequestId::new(),
                    expected_revision: p.revision,
                    runner_id: runner,
                    path: mirror.to_owned(),
                }),
            ))
        }
        ProjectSection::Limits => {
            app.dialog = Some(Dialog::form(
                "Limits",
                "",
                "POST",
                format!("/v1/projects/{}/session-limit", p.id),
                json!(SetSessionLimit {
                    request_id: RequestId::new(),
                    expected_revision: p.revision,
                    max_sessions: p.max_sessions,
                }),
            ));
        }
        ProjectSection::Supervisor => app.read(
            crate::tr!("Supervisor-Konfiguration"),
            format!("/v1/projects/{}/supervisor", p.id),
        ),
        _ => {}
    }
    let mut result = app.dialog.take();
    restore_form(app, &mut result);
    app.dialog = saved;
    result
}

fn retire_runner_drafts(app: &mut App, project: &Project) {
    let path = format!("/v1/projects/{}", project.id);
    let drafts = &mut app.settings.form_drafts;
    let for_project = |draft: &crate::persistence::FormDraft| {
        draft.server == app.server && draft.path == path && draft.method == "PATCH"
    };
    let before = drafts.len();
    drafts.retain(|d| {
        !(for_project(d) && d.body.get("name").is_none() && d.body.get("runner_mapping").is_some())
    });
    let mut changed = drafts.len() != before;
    for draft in drafts.iter_mut().filter(|d| for_project(d)) {
        if let Some(body) = draft.body.as_object_mut() {
            changed |= body.remove("runner_mapping").is_some();
        }
    }
    app.settings_dirty |= changed;
}

pub(crate) fn restore_form(app: &App, result: &mut Option<Dialog>) {
    if let Some(Dialog::Form(form)) = result {
        form.stage_in_project_settings();
        if let Some(draft) = app.settings.form_drafts.iter().find(|d| {
            d.server == app.server
                && d.path == form.path
                && d.method == form.method
                && form.matches_body(&d.body)
        }) {
            if form.path.ends_with("/supervisor") && form.settings_baseline.is_some() {
                if let Some(seconds) = draft.body["interval_seconds"]
                    .as_u64()
                    .filter(|seconds| (30..=86400).contains(seconds))
                {
                    form.body["interval_seconds"] = json!(seconds);
                }
            } else {
                form.body = draft.body.clone();
            }
        }
        if form.is_project_update() {
            // Older edit dialogs stored both sets of fields in a single draft.
            form.body.as_object_mut().unwrap().remove("runner_mapping");
        }
    }
}

/// ScrollArea rounds its content rectangle to physical pixels. Give both
/// columns pixel-aligned bounds inside their allocation so that this rounding
/// cannot enlarge the auto-sized modal and change its center on the next frame.
fn settings_column<R>(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    use egui::emath::GuiRounding as _;
    ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::LEFT), |ui| {
        let scale = ui.pixels_per_point();
        let bounds = ui.max_rect();
        let left = ((bounds.left() * scale).ceil() / scale).round_ui();
        let right = ((bounds.right() * scale).floor() / scale).round_ui();
        let bounds = egui::Rect::from_x_y_ranges(left..=right.max(left), bounds.y_range());
        ui.scope_builder(egui::UiBuilder::new().max_rect(bounds), content)
            .inner
    })
}

#[cfg(test)]
#[path = "../tests/unit/project_settings/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/unit/project_settings/render_stability.rs"]
mod render_stability;

#[path = "project_settings/save_batch.rs"]
mod save_batch;
