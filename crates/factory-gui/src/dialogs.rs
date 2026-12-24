use crate::design;
use crate::{
    app::{self, App, ToastKind, AMBER, BLUE, MUTED, RED},
    model::*,
    persistence::{CustomQuestionAnswer, TaskDraft},
};
use factory_core::*;
use factory_protocol::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

pub(crate) const ABOUT_GITHUB: &str = "https://github.com/farion/yoloforge";

fn factory_artwork(local: bool) -> egui::Image<'static> {
    let (uri, bytes, label) = if local {
        ("bytes://onboarding-local.png",
            include_bytes!("../../../assets/onboarding/local-factory.png").as_slice(),
            crate::tr!("Lokale Factory"))
    } else {
        ("bytes://onboarding-connect.png",
            include_bytes!("../../../assets/onboarding/connect-factory.png").as_slice(),
            crate::tr!("Mit laufender Factory verbinden"))
    };
    egui::Image::from_bytes(uri, bytes).show_loading_spinner(false).alt_text(label)
}

fn factory_dialog_header(ui: &mut egui::Ui, title: &str, local: bool) -> bool {
    ui.horizontal_top(|ui| {
        let artwork_width = (ui.available_width() * 0.22).clamp(72.0, 128.0);
        let image = ui.add(factory_artwork(local)
            .fit_to_exact_size(egui::vec2(artwork_width, artwork_width * 0.56)));
        #[cfg(test)]
        ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-factory-dialog-artwork"), (local, image.rect)));
        let _ = image;
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            if local {
                design::content_header(ui, title, [], None, None, false, false);
                false
            } else {
                design::dialog_header(ui, title).clicked()
            }
        }).inner
    }).inner
}

fn onboarding_tile(ui: &mut egui::Ui, local: bool, max_height: f32) -> egui::Response {
    let (title, description) = if local {
        (
            crate::tr!("Lokale Factory starten"),
            crate::tr!("Auf diesem Rechner starten und automatisch verbinden."),
        )
    } else {
        (
            crate::tr!("Mit laufender Factory verbinden"),
            crate::tr!("Adresse und Zugangstoken einer bestehenden Factory eingeben."),
        )
    };
    let width = ui.available_width();
    let text_width = (width - 32.0).max(1.0);
    let heading = ui.painter().layout(title.into(), egui::FontId::proportional(18.0),
        ui.visuals().text_color(), text_width);
    let detail = ui.painter().layout(description.into(), egui::FontId::proportional(14.0),
        MUTED, text_width);
    let image_height = (width * 0.56).min((max_height - 135.0).max(0.0));
    // Both choices have the same size, including on narrow windows with wrapped titles.
    let height = image_height + 24.0 + 2.0 * 22.0 + 3.0 * 17.0 + 16.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
    ui.painter().rect_filled(rect, 12.0, if response.hovered() || response.has_focus() {
        design::HOVER_FILL
    } else { ui.visuals().extreme_bg_color });
    factory_artwork(local)
        .paint_at(ui, egui::Rect::from_min_size(rect.min + egui::vec2(12.0, 12.0),
            egui::vec2(width - 24.0, image_height)));
    let text_origin = rect.min + egui::vec2(16.0, image_height + 24.0);
    ui.painter().galley(text_origin, heading, ui.visuals().text_color());
    ui.painter().galley(text_origin + egui::vec2(0.0, 52.0), detail, MUTED);
    #[cfg(test)]
    ui.ctx().data_mut(|data| data.insert_temp(
        egui::Id::new(if local { "test-onboarding-local" } else { "test-onboarding-connect" }), rect));
    response
}

pub struct RunnerEditor {
    id: RunnerId,
    original: String,
    name: String,
    metadata: String,
    workspace: Option<String>,
    issues: Vec<RunnerIssue>,
    draft: egui::Id,
    lookup: Option<u64>,
    saving: Option<u64>,
    registered: bool,
    confirm_remove: bool,
    work_lookup: Option<tokio::sync::oneshot::Receiver<Result<Vec<RunnerWork>, String>>>,
    work_result: Option<Result<Vec<RunnerWork>, String>>,
    work_refresh: Instant,
}

impl RunnerEditor {
    pub(crate) fn open(app: &mut App, id: RunnerId, name: String, metadata: String) {
        app.dialog = Some(Dialog::RunnerDetails(Box::new(Self::new(app, id, name, metadata))));
    }

    fn new(app: &mut App, id: RunnerId, name: String, metadata: String) -> Self {
        let draft = egui::Id::new(("runner-name-draft", &app.server, id));
        let edited = app.backend.context().data(|data| data.get_temp::<String>(draft));
        let registered = app.snapshot.as_ref().is_some_and(|s| s.runners.iter().any(|r| r.id == id))
            || crate::project_sync_view::has_runner(app, id);
        let lookup = (app.online && registered && !crate::infrastructure::runner_management_incompatible(app))
            .then(|| Self::request(app, id, "GET", Value::Null));
        Self { id, name: edited.unwrap_or_else(|| name.clone()), original: name, metadata,
            workspace: None, issues: Vec::new(), draft, lookup, saving: None, registered, confirm_remove: false,
            work_lookup: None, work_result: None, work_refresh: Instant::now() }
    }

    fn request(app: &mut App, id: RunnerId, method: &str, body: Value) -> u64 {
        let request = app.next_request;
        app.next_request += 1;
        app.backend.request(request, method.into(), format!("/v1/desktop/runners/{id}"), body);
        request
    }

    fn refresh_work(&mut self, app: &App, ctx: &egui::Context) {
        let now = Instant::now();
        if !crate::connection_info::needs_runner_work_fallback(app, self.id) {
            self.work_lookup = None;
            self.work_result = None;
            self.work_refresh = now;
            return;
        }
        if let Some(lookup) = &mut self.work_lookup {
            use tokio::sync::oneshot::error::TryRecvError;
            self.work_result = Some(match lookup.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Closed) => Err(crate::tr!("Verbindung zur Factory unterbrochen.").into()),
            });
            self.work_lookup = None;
            self.work_refresh = now + Duration::from_secs(5);
        }
        if now >= self.work_refresh {
            self.work_lookup = app.backend.legacy_runner_work(self.id);
            if self.work_lookup.is_none() {
                self.work_refresh = now + Duration::from_secs(5);
            }
        }
        if self.work_lookup.is_none() {
            ctx.request_repaint_after(self.work_refresh.saturating_duration_since(now));
        }
    }

    fn show(&mut self, ui: &mut egui::Ui, app: &mut App, height: f32, modal: egui::Id) -> bool {
        self.refresh_work(app, ui.ctx());
        if let Some(result) = self.lookup.and_then(|id| app.responses.remove(&id)) {
            self.lookup = None;
            match result.map(|value| serde_json::from_value::<RunnerDetails>(value)) {
                Ok(Ok(details)) => {
                    if self.name == self.original { self.name.clone_from(&details.name); }
                    self.original = details.name;
                    self.workspace = details.workspace_path;
                    self.issues = details.issues;
                }
                failure => {
                    app.action_errors.push((crate::overview::now_ms(), format!("Runner details: {failure:?}")));
                    app.notice_error(crate::tr!("Runner-Pfad konnte nicht geladen werden. Details stehen im Log."));
                }
            }
        }
        if let Some(result) = self.saving.and_then(|id| app.responses.remove(&id)) {
            self.saving = None;
            match result {
                Ok(_) => {
                    self.original = self.name.trim().to_owned();
                    self.name.clone_from(&self.original);
                    ui.ctx().data_mut(|data| data.remove::<String>(self.draft));
                    app.notice_success(crate::tr!("Runner umbenannt."));
                }
                Err(failure) => {
                    app.action_errors.push((crate::overview::now_ms(), failure.message.clone()));
                    app.notice_error(if failure.message.contains("Runner name already in use") {
                        crate::tr!("Dieser Runner-Name ist bereits vergeben.")
                    } else { crate::tr!("Runner-Name konnte nicht gespeichert werden. Details stehen im Log.") });
                }
            }
        }
        let admin = app.access.as_ref().is_some_and(|access| access.role == DeviceRole::Admin);
        let owned = app.local_runners.iter().find(|r| r.id == self.id && r.visible(&app.server));
        let local_path = owned.and_then(|r| r.root().ok());
        let locally_managed = owned.is_some();
        let unavailable = design::offline(app.online)
            .or(design::incompatible(crate::infrastructure::runner_management_incompatible(app)))
            .or((!admin).then_some(crate::tr!("Ein Admin-Zugang ist erforderlich.")))
            .or(design::pending(app.local_runners_busy || self.saving.is_some()));
        let body = egui::ScrollArea::vertical().id_salt((modal, self.confirm_remove))
            .max_height((height - design::SETTINGS_FOOTER_HEIGHT - 12.0).max(0.0))
            .min_scrolled_height(0.0).auto_shrink([false, true]).show(ui, |ui| {
                if self.confirm_remove {
                    ui.label(crate::tr!("„{name}“ aus der Factory entfernen?", name = self.original));
                    ui.label(crate::tr!("Der Zugang wird widerrufen. Der Prozess auf dem anderen Rechner und seine Arbeitsdaten werden nicht verändert."));
                    return;
                }
                design::settings_field(ui, crate::tr!("Name"), |ui| {
                    let blocked = unavailable.or((!self.registered).then_some(crate::tr!("Der Runner ist noch nicht verbunden.")));
                    design::action_scope(ui, blocked, |ui| {
                        if ui.add(design::singleline(&mut self.name).desired_width(f32::INFINITY)).changed() {
                            ui.ctx().data_mut(|data| data.insert_temp(self.draft, self.name.clone()));
                        }
                    });
                });
                if let Some(path) = local_path {
                    design::settings_field(ui, crate::tr!("Lokales Runner-Verzeichnis"), |ui| { ui.label(path.display().to_string()); });
                }
                design::settings_field(ui, crate::tr!("Arbeitsverzeichnis"), |ui| {
                    if self.lookup.is_some() { ui.spinner(); }
                    else { ui.label(self.workspace.as_deref().unwrap_or(crate::tr!("Nicht gemeldet"))); }
                });
                let runner = app.header_presence.as_ref().and_then(|presence| presence.runners.iter().find(|r| r.id == self.id))
                    .or_else(|| app.snapshot.as_ref().and_then(|snapshot| snapshot.runners.iter().find(|r| r.id == self.id)));
                if let Some(metadata) = crate::connection_info::runner_dialog_metadata(app, self.id) {
                    ui.label(metadata);
                } else {
                    ui.label(&self.metadata);
                }
                if let Some(error) = runner.and_then(|runner| runner.resources.as_ref())
                    .and_then(|resources| resources.workspace_error.as_deref()) {
                    ui.colored_label(RED, crate::tr!("Arbeitsbereich nicht verfügbar"));
                    ui.add(egui::Label::new(egui::RichText::new(error).color(RED)).wrap());
                }
                let issues = runner.map_or(self.issues.as_slice(), |runner| runner.issues.as_slice());
                let (deliveries, issues): (Vec<_>, Vec<_>) = issues.iter()
                    .partition(|issue| crate::infrastructure::is_result_delivery_issue(issue));
                if !deliveries.is_empty() {
                    ui.colored_label(AMBER, crate::tr!("Ergebnisübertragung ausstehend"));
                    ui.label(crate::infrastructure::result_delivery_notice());
                    egui::CollapsingHeader::new(crate::tr!("Technische Details")).id_salt("result-delivery").show(ui, |ui| {
                        for issue in deliveries {
                            ui.label(format!("{}: {}", issue.operation, issue.message));
                        }
                    });
                }
                let (read_failures, other): (Vec<&RunnerIssue>, Vec<&RunnerIssue>) = issues.into_iter()
                    .partition(|issue| crate::infrastructure::is_opencode_read_transport_issue(issue));
                if !read_failures.is_empty() {
                    ui.colored_label(AMBER, crate::infrastructure::opencode_read_notice());
                    ui.collapsing(crate::tr!("Technische Details"), |ui| {
                        for issue in read_failures {
                            ui.label(format!("{}: {}", issue.operation, issue.message));
                        }
                    });
                }
                let (retries, other): (Vec<_>, Vec<_>) = other.into_iter()
                    .partition(|issue| issue.automatically_retried());
                if !retries.is_empty() {
                    for issue in retries {
                        ui.label(egui::RichText::new(&issue.operation).strong());
                        ui.add(egui::Label::new(egui::RichText::new(&issue.message).color(AMBER)).wrap());
                    }
                }
                if !other.is_empty() {
                    ui.colored_label(RED, crate::tr!("Fehlerhaft"));
                    for issue in other {
                        ui.label(egui::RichText::new(&issue.operation).strong());
                        ui.add(egui::Label::new(egui::RichText::new(&issue.message).color(RED)).wrap());
                    }
                }
                ui.separator();
                ui.label(egui::RichText::new(crate::tr!("Laufende Tätigkeiten")).strong());
                for line in crate::connection_info::runner_work_lines(app, self.id, self.work_result.as_ref()) {
                    ui.add(egui::Label::new(&line).truncate()).on_hover_text(line);
                }
            });
        #[cfg(test)]
        ui.ctx().data_mut(|data| data.insert_temp(modal.with("test-runner-body"), body.inner_rect));
        let _ = body;
        ui.separator();
        let mut close = false;
        design::settings_footer(ui, ui.cursor().top() + design::SETTINGS_FOOTER_HEIGHT, |ui| {
            if self.confirm_remove {
                let busy = app.snapshot.as_ref().is_some_and(|s| crate::local_runners::busy(s, self.id));
                if design::button(ui, egui::Button::new(crate::tr!("Runner entfernen")), unavailable
                    .or(busy.then_some(crate::tr!("Laufende Aufträge müssen zuerst abgeschlossen werden.")))).clicked() {
                    app.manage_local_runners(crate::local_runners::Action::RemoveRemote(self.id));
                    close = true;
                }
                if ui.button(crate::tr!("Abbrechen")).clicked() { self.confirm_remove = false; }
                return;
            }
            let name = self.name.trim();
            let blocked = unavailable.or(design::pending(self.lookup.is_some()))
                .or((!self.registered).then_some(crate::tr!("Der Runner ist noch nicht verbunden.")))
                .or((name.is_empty() || name.len() > 80 || name.chars().any(char::is_control))
                    .then_some(crate::tr!("Bitte einen gültigen Runner-Namen eingeben (max. 80 Byte).")))
                .or((name == self.original).then_some(crate::tr!("Der Name wurde nicht geändert.")));
            let save = design::button(ui, egui::Button::new(crate::tr!("Speichern")), blocked);
            #[cfg(test)]
            ui.ctx().data_mut(|data| data.insert_temp(modal.with("test-runner-save"), save.rect));
            if save.clicked() {
                self.saving = Some(Self::request(app, self.id, "PUT", json!(RunnerName { name: name.into() })));
            }
            if design::button(ui, egui::Button::new(crate::tr!("Runner entfernen")), unavailable).clicked() {
                if locally_managed {
                    app.dialog = Some(Dialog::RemoveLocalRunner { id: self.id, name: self.original.clone() });
                    close = true;
                } else {
                    self.confirm_remove = true;
                }
            }
        });
        close
    }
}

fn show_about(ctx: &egui::Context) -> bool {
    let available = ctx.content_rect().size() - egui::Vec2::splat(2.0 * design::DIALOG_OUTER_GAP);
    let width = available.x.min(available.y * 4.0 / 3.0).clamp(1.0, 840.0);
    let size = egui::vec2(width, width * 3.0 / 4.0);
    let response = egui::Modal::new(egui::Id::new("yoloforge-about"))
        .frame(egui::Frame::window(&ctx.style()).inner_margin(0))
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            egui::Image::from_bytes(
                "bytes://yoloforge-about.jpg",
                include_bytes!("../../../yoloforge.jpg").as_slice(),
            )
            .show_loading_spinner(false)
            .paint_at(ui, rect);

            let padding = design::DIALOG_PADDING as f32;
            let content = rect.shrink(padding);
            let header_band = egui::Rect::from_min_max(
                rect.min, egui::pos2(rect.right(), content.top() + 36.0),
            );
            let shade = egui::Color32::from_black_alpha(185);
            ui.painter().rect_filled(header_band, 0, shade);
            let mut header = ui.new_child(egui::UiBuilder::new().id_salt("header").max_rect(content));
            header.visuals_mut().override_text_color = Some(egui::Color32::WHITE);
            let close = design::dialog_header(&mut header, crate::tr!("About")).clicked();

            let mut footer = ui.new_child(
                egui::UiBuilder::new().id_salt("info").max_rect(content)
                    .layout(egui::Layout::bottom_up(egui::Align::Max)),
            );
            footer.visuals_mut().override_text_color = Some(egui::Color32::WHITE);
            footer.visuals_mut().hyperlink_color = egui::Color32::WHITE;
            let backing = footer.painter().add(egui::Shape::Noop);
            let link = footer.hyperlink_to("GitHub", ABOUT_GITHUB);
            let license = footer.label(crate::tr!("License GPL v3.0"));
            let version = footer.label(concat!("v", env!("CARGO_PKG_VERSION")));
            let name = footer.heading("YoloForge");
            let info = link.rect.union(license.rect).union(version.rect).union(name.rect);
            footer.painter().set(backing, egui::Shape::rect_filled(info.expand(12.0), 6, shade));
            #[cfg(test)]
            ui.ctx().data_mut(|data| data.insert_temp(
                egui::Id::new("test-about-layout"), (rect, info, link.rect),
            ));
            close
        });
    response.inner || response.should_close()
}

pub enum Dialog {
    About,
    Onboarding,
    ConnectionInfo,
    Connection {
        server: String,
        token: String,
    },
    LocalFactory,
    RemoveLocalRunner { id: RunnerId, name: String },
    RestartLocalRunner { id: RunnerId, name: String },
    RestartOfflineIntent { ticket: TicketId, revision: Revision, summary: String },
    RunnerDetails(Box<RunnerEditor>),
    RemoveOfflineTask(RequestId),
    Task(Box<TaskDialog>),
    TaskQueue(Box<TaskDialog>),
    IntentHistory { task: Box<TaskDialog> },
    TaskEditing {
        id: TicketId,
        request: u64,
        enqueue: bool,
    },
    Form(FormDialog),
    SessionOptions(crate::directs::OptionsDialog),
    ProjectSettings(Box<crate::project_settings::ProjectSettings>),
    LocalCopy { project: ProjectId, confirm_remove: bool },
    FactorySettings,
    ModelSetupRequired,
    ModelDefaultsConfigured { model: String },
    Read {
        title: String,
        request: u64,
        path: String,
    },
}

pub(crate) struct ImagePreview {
    image: PromptImage,
    key: RequestId,
}

impl ImagePreview {
    pub(crate) fn new(image: PromptImage) -> Self {
        Self { image, key: RequestId::new() }
    }

    pub(crate) fn show(&self, ctx: &egui::Context, app: &mut App) -> bool {
        let frame = egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING);
        let size = design::dialog_content_size(ctx.content_rect().size());
        let modal = egui::Modal::new(egui::Id::new("factory-image-preview")).frame(frame);
        let response = modal.show(ctx, |ui| {
            ui.set_width(size.x);
            let top = ui.cursor().top();
            let close = design::dialog_header(ui, &self.image.name);
            ui.separator();
            let height = (size.y - (ui.cursor().top() - top) - 160.0).max(80.0);
            app.preview_image_surface(ui, format!("full/{}", self.key), &self.image,
                egui::vec2(size.x, height), true);
            ui.small(crate::tr!("Vorschau an die maximale Texturgröße des Geräts angepasst. Originalbytes bleiben unverändert."));
            if ui.button(crate::tr!("Originalbild speichern …")).clicked() {
                app.backend.save_input_file(self.image.name.clone(), self.image.data.clone());
            }
            let close_button = ui.button(crate::tr!("Schließen"));
            #[cfg(test)]
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-image-preview-close"), close.rect));
            close.clicked() || close_button.clicked()
        });
        #[cfg(test)]
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-image-preview-bounds"), response.response.rect));
        response.inner || response.should_close()
    }
}
pub struct TaskDialog {
    pub(crate) direct_action: Option<(String, CommandId, String)>,
    pub(crate) direct_conversion: Option<(CommandId,Option<CommandId>,bool)>,
    pub(crate) advanced: bool,
    pub(crate) local_task: Option<RequestId>,
    local_done: bool,
    session_prompt: bool,
    pub read_only: bool,
    pub payloads_complete: bool,
    pub id: RequestId,
    image_keys: Vec<String>,
    focused: bool,
    pub draft: TaskDraft,
    pub dirty: bool,
    pub error: Option<String>,
    pub request: Option<u64>,
    delete_confirmation: Option<Box<Dialog>>,
    submit_action: TaskSubmitAction,
    mcp_check: Option<(u64, TaskSubmitAction)>,
    mcp_prompt_check: Option<(u64, String, Value)>,
    pub(crate) keep_queued: bool,
    history: TaskHistory,
    model: crate::model_settings::Load<Option<factory_protocol::models::TaskModels>>,
}
#[derive(Default)]
struct TaskHistory {
    entries: Vec<TaskHistoryEntry>,
    next_before: Option<u64>,
    cursor: Option<u64>,
    loading: bool,
    error: Option<String>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum TaskSubmitAction {
    SaveDraft,
    SaveDraftAndNew,
    Queue,
    QueueAndNew,
}
struct QuestionAnswer {
    question: Question,
    values: BTreeMap<String, Value>,
    custom_answers: BTreeMap<String, CustomQuestionAnswer>,
    decision: String,
    images: Vec<PromptImage>,
}
pub struct FormDialog {
    pub(crate) settings_baseline: Option<Value>,
    pub(crate) draft_delete: Option<TicketId>,
    pub id: RequestId,
    pub title: String,
    pub help: String,
    pub method: String,
    pub path: String,
    pub body: Value,
    pub request: Option<u64>,
    pub error: Option<String>,
    folder_picker: Option<std::sync::mpsc::Receiver<Option<String>>>,
    pub(crate) logo_picker: crate::project_logo::Picker,
}
impl Dialog {
    pub fn project_settings(project: ProjectId) -> Self {
        Self::ProjectSettings(Box::new(crate::project_settings::ProjectSettings::new(
            project,
        )))
    }
    pub(crate) fn persist_drafts(&self, app: &mut App) {
        match self {
            Self::Task(task) => task.persist(app),
            Self::Form(form) => form.persist(app),
            Self::ProjectSettings(settings) => settings.persist(app),
            _ => {}
        }
    }
    pub fn connection(server: String) -> Self {
        Self::Connection {
            server,
            token: String::new(),
        }
    }
    pub fn task(server: String, project: ProjectId, ticket: Option<&Ticket>) -> Self {
        Self::Task(Box::new(TaskDialog {
            direct_action: None,
            direct_conversion: None,
            advanced: false,
            local_task: None,
            local_done: false,
            session_prompt: false,
            read_only: false,
            payloads_complete: true,
            id: RequestId::new(),
            image_keys: vec![],
            focused: false,
            draft: TaskDraft {
                base: None,
                queue_resolution: None,
                edit_token: None,
                server,
                project,
                ticket: ticket.map(|t| t.id),
                revision: ticket.map_or(Revision(0), |t| t.revision),
                prompt: ticket.map_or_else(String::new, |t| {
                    t.prompt.clone().unwrap_or_else(|| t.description.clone())
                }),
                images: ticket.map_or_else(Vec::new, |t| t.images.clone()),
                files: ticket.map_or_else(Vec::new, |t| t.files.clone()),
                requested_session: ticket.and_then(|t| t.requested_session),
                requested_runner: ticket.and_then(|t| t.requested_runner),
                include_project_knowledge: ticket.is_none(),
                grill_me: None,
                local_mcps: None,
                implementer: None,
                model_loaded: false,
            },
            dirty: false,
            error: None,
            request: None,
            delete_confirmation: None,
            submit_action: TaskSubmitAction::Queue,
            mcp_check: None,
            mcp_prompt_check: None,
            keep_queued: false,
            history: TaskHistory::default(),
            model: Default::default(),
        }))
    }
    pub fn task_read_only(
        server: String,
        project: ProjectId,
        ticket: &Ticket,
        complete: bool,
    ) -> Self {
        let mut dialog = Self::task(server, project, Some(ticket));
        if let Self::Task(task) = &mut dialog {
            task.read_only = true;
            task.payloads_complete = complete;
        }
        dialog
    }
    pub fn form(title: &str, help: &str, method: &str, path: String, body: Value) -> Self {
        Self::Form(FormDialog {
            settings_baseline: None,
            draft_delete: None,
            id: RequestId::new(),
            title: title.into(),
            help: help.into(),
            method: method.into(),
            path,
            body,
            request: None,
            error: None,
            folder_picker: None,
            logo_picker: Default::default(),
        })
    }
    pub fn read(title: String, request: u64, path: String) -> Self {
        Self::Read {
            title,
            request,
            path,
        }
    }
    pub(crate) fn local_copy(project: ProjectId) -> Self {
        Self::LocalCopy { project, confirm_remove: false }
    }

    pub fn show(&mut self, ctx: &egui::Context, app: &mut App) -> bool {
        if matches!(self, Self::ConnectionInfo) && !app.connection_active() {
            *self = Self::Onboarding;
        }
        if matches!(self, Self::About) {
            return show_about(ctx);
        }
        if let Self::TaskQueue(task) = self {
            if task.queue_from_list(app) {
                return true;
            }
            design::window_loading_overlay(ctx, egui::Id::new(("factory-task-queue-loading", task.id)),
                crate::tr!("Der Intent wird eingereiht."));
            return false;
        }
        if let Self::TaskEditing { id, request, enqueue } = self {
            if !app.in_flight.contains(request) {
                return true;
            }
            design::window_loading_overlay(ctx, egui::Id::new(("factory-task-edit-loading", *id)),
                if *enqueue { crate::tr!("Der Intent wird eingereiht.") }
                else { crate::tr!("Der Intent wird zur Bearbeitung geladen.") });
            return false;
        }
        if let Self::Task(task) = self {
            if task.poll_mcp_submission(app) {
                design::window_loading_overlay(ctx, egui::Id::new(("task-mcp-check", task.id)),
                    crate::tr!("MCPs werden geladen …"));
                return false;
            }
            if let Some(confirmation) = &mut task.delete_confirmation {
                if confirmation.show(ctx, app) {
                    let Self::Form(form) = confirmation.as_ref() else { unreachable!() };
                    let submitted = form.request.is_some_and(|id| {
                        app.settings.pending.iter().any(|r| r.id == id)
                            || app.responses.get(&id).is_some_and(Result::is_ok)
                    });
                    task.delete_confirmation = None;
                    return submitted;
                }
                return false;
            }
            task.restore_submission(app);
            if !task.read_only
                && (task.local_done || task.request.is_some_and(|id| app.responses.get(&id).is_some_and(Result::is_ok)))
            {
                if matches!(task.submit_action, TaskSubmitAction::QueueAndNew | TaskSubmitAction::SaveDraftAndNew) {
                    // A new ID isolates late attachments and gives the fresh prompt focus.
                    *self = Self::task(task.draft.server.clone(), task.draft.project, None);
                } else {
                    return true;
                }
            }
        }
        let mut close = false;
        let viewport = ctx.content_rect();
        let frame = egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING);
        let mut content_size = design::dialog_content_size(viewport.size());
        if matches!(self, Self::ProjectSettings(_) | Self::FactorySettings) {
            content_size.x = (viewport.width()
                - 2.0 * (design::DIALOG_OUTER_GAP + design::DIALOG_PADDING as f32))
                .clamp(80.0, 1100.0);
        }
        if matches!(self, Self::Form(form) if form.is_project_editor()) {
            content_size.x = content_size.x.min(520.0);
        }
        if let Self::Form(form) = self {
            if form.intent_confirmation().is_some() {
                content_size.x = content_size.x.min(if form.method == "DELETE" || form.path.ends_with("/action") { 440.0 } else { 520.0 });
            }
        }
        if matches!(self, Self::SessionOptions(_)) { content_size.x = content_size.x.min(440.0); }
        if matches!(self, Self::Read { path, .. } if is_project_usage(path)) {
            content_size.x = content_size.x.min(460.0);
        }
        if matches!(self, Self::ModelSetupRequired | Self::ModelDefaultsConfigured { .. }) {
            content_size.x = content_size.x.min(480.0);
        }
        if matches!(self, Self::RestartLocalRunner { .. } | Self::RunnerDetails(_)) {
            content_size.x = content_size.x.min(480.0);
        }
        if matches!(self, Self::LocalCopy { .. }) {
            content_size.x = content_size.x.min(440.0);
            // Reserve room for the frame stroke and the spacing around the footer divider.
            content_size.y = (content_size.y - 16.0).max(0.0);
        }
        if matches!(self, Self::LocalFactory) {
            content_size.x = content_size.x.min(560.0);
            content_size.y = (content_size.y - 12.0).max(0.0);
        }
        if matches!(self, Self::RestartOfflineIntent { .. }) {
            content_size.x = content_size.x.min(440.0);
        }
        let width = content_size.x;
        let body_height = (content_size.y - 62.0).max(40.0);
        let height = (body_height - 160.0).max(80.0);
        let title = match &*self {
            Self::About => unreachable!("About uses its own full-bleed layout"),
            Self::Onboarding => crate::tr!("Willkommen bei YoloForge").into(),
            Self::Connection { .. } => crate::tr!("Mit Factory verbinden").into(),
            Self::LocalFactory => crate::tr!("Lokale Factory").into(),
            Self::RemoveLocalRunner { .. } => crate::tr!("Lokalen Runner entfernen").into(),
            Self::RestartLocalRunner { .. } => crate::tr!("Lokalen Runner neu starten").into(),
            Self::RestartOfflineIntent { .. } => crate::tr!("Intent neu starten").into(),
            Self::RunnerDetails(editor) if editor.confirm_remove => crate::tr!("Runner entfernen").into(),
            Self::RunnerDetails(_) => crate::tr!("Runner-Details").into(),
            Self::RemoveOfflineTask(_) => crate::tr!("Lokale Aufgabe entfernen").into(),
            Self::Task(task) => if task.read_only {
                crate::tr!("Aufgabe anzeigen · schreibgeschützt")
            } else if task.draft.ticket.is_some() {
                crate::tr!("Aufgabe bearbeiten")
            } else {
                crate::tr!("Neue Aufgabe")
            }
            .into(),
            Self::TaskEditing { .. } | Self::TaskQueue(_) => unreachable!("Task admission uses a window overlay"),
            Self::IntentHistory { .. } => crate::tr!("Verlauf").into(),
            Self::Form(form) if form.is_project_create() => match form.body["_create_kind"].as_str() {
                Some("new") => crate::tr!("Neues Projekt"),
                Some("import") => crate::tr!("Projekt importieren"),
                _ => crate::tr!("Projekt hinzufügen"),
            }.into(),
            Self::Form(form) => crate::i18n::label(&form.title).into(),
            Self::SessionOptions(options) => options.kind.title().into(),
             Self::ProjectSettings(settings) => settings.title(app),
             Self::LocalCopy { confirm_remove: true, .. } => crate::tr!("Zuordnung entfernen").into(),
             Self::LocalCopy { .. } => crate::tr!("Lokale Kopie").into(),
            Self::ConnectionInfo => crate::tr!("Verbindungsübersicht").into(),
            Self::FactorySettings => crate::tr!("Factory-Einstellungen").into(),
            Self::ModelSetupRequired => crate::tr!("Modellprovider einrichten").into(),
            Self::ModelDefaultsConfigured { .. } => crate::tr!("Default-Modelle eingerichtet").into(),
            Self::Read { title, .. } => crate::i18n::label(title).into(),
        };
        let title=if let Self::Task(task) | Self::IntentHistory { task, .. } = &*self {
            task.draft.ticket.and_then(|id|app.snapshot.as_ref()?.tickets.iter().find(|t|t.id==id))
                .map(|ticket| task_summary(app.snapshot.as_deref().unwrap(), ticket)).unwrap_or(title)
        } else {title};
        let mut header_close = false;
        let modal_id = match self {
            Self::Form(f) => egui::Id::new(("factory-form", f.id)),
            Self::Task(t) => egui::Id::new(("factory-task", t.id)),
            Self::IntentHistory { task, .. } => egui::Id::new(("intent-history", task.id)),
            Self::Read { request, .. } => egui::Id::new(("factory-read", *request)),
            Self::ProjectSettings(settings) => {
                egui::Id::new(("factory-project-settings", settings.project))
            }
            Self::FactorySettings => egui::Id::new("factory-settings-dialog"),
            Self::ModelSetupRequired => egui::Id::new("factory-model-setup-required"),
            Self::ModelDefaultsConfigured { .. } => egui::Id::new("factory-model-defaults-configured"),
            Self::RestartLocalRunner { id, .. } => egui::Id::new(("factory-runner-restart", *id)),
            Self::RestartOfflineIntent { ticket, .. } => egui::Id::new(("factory-offline-intent-restart", *ticket)),
            Self::RunnerDetails(editor) => egui::Id::new(("factory-runner-details", editor.id)),
            Self::LocalCopy { project, .. } => egui::Id::new(("factory-local-copy", *project)),
            _ => egui::Id::new("factory-dialog"),
        };
        let modal = egui::Modal::new(modal_id).frame(frame);
        let modal = if matches!(self, Self::Task(task) if !task.read_only) {
            modal.area(egui::Modal::default_area(modal_id)
                // Area constraints also clip the modal backdrop. Keep them at
                // window size and apply the dialog's bottom gap via its anchor.
                .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -design::DIALOG_OUTER_GAP))
                .constrain_to(viewport))
        } else if matches!(self, Self::LocalCopy { .. }) {
            modal.area(egui::Modal::default_area(modal_id).constrain_to(viewport.shrink(design::DIALOG_OUTER_GAP)))
        } else {
            modal
        };
        let blocked = matches!(self, Self::Task(task) if task.is_transferring(app))
            .then_some(crate::tr!("Der Intent wird gerade übertragen."))
            .or_else(|| matches!(self, Self::Form(form) if form.intent_confirmation_loading(app))
                .then(|| design::pending(true)).flatten());
        let response = modal.show(ctx, |ui| {
            if app.image_preview.is_some() {
                ui.disable();
            }
            let mut draw = |ui: &mut egui::Ui| {
                ui.set_width(width);
                // Give the auto-sized Area the full available limit, not a fixed
                // height or its previous small content height.
                 ui.set_max_height(content_size.y);
                 let header_top = ui.cursor().top();
                   let logo = match self {
                       Self::Task(task) if !task.read_only && task.draft.ticket.is_none() => app.available_projects()
                            .iter().find(|project| project.id == task.draft.project),
                       _ => None,
                   };
                    if matches!(self, Self::LocalFactory | Self::Connection { .. }) {
                        header_close = factory_dialog_header(ui, &title, matches!(self, Self::LocalFactory));
                    } else if matches!(self, Self::Onboarding) {
                        design::content_header(ui, &title, [], None, None, false, false);
                    } else {
                        header_close = design::dialog_header_with_logo(ui, &title, logo).clicked();
                    }
                  ui.separator();
                  let body_height = (content_size.y - (ui.cursor().top() - header_top)).max(40.0);
                  if let Self::SessionOptions(options) = self {
                      close = options.show(ui, app, body_height);
                      return;
                  }
                  if let Self::IntentHistory { task, .. } = self {
                      close = egui::ScrollArea::vertical().max_height(body_height).show(ui, |ui| {
                          task.show_history_body(ui, app, true)
                      }).inner;
                      return;
                  }
                if let Self::Task(task) = self {
                    close = task.show_layout(ui,app,body_height,modal_id);
                    return;
                }
                 if let Self::ProjectSettings(settings)=self {
                    close=settings.show(ui,app,body_height);
                    return;
                 }
                 if let Self::LocalCopy { project, confirm_remove } = self {
                     show_local_copy(ui, app, *project, confirm_remove, body_height);
                     return;
                 }
                 if let Self::FactorySettings = self {
                     let mut settings = app.factory_settings.take()
                         .unwrap_or_else(crate::project_settings::ProjectSettings::factory);
                     close = settings.show(ui, app, body_height);
                     app.factory_settings = Some(settings);
                      return;
                 }
                 if let Self::ModelSetupRequired = self {
                     crate::model_settings::show_setup_wizard(ui, app, body_height);
                     return;
                 }
                 if let Self::ModelDefaultsConfigured { model } = self {
                     ui.label(crate::tr!("Die Factory hat deine Default-Modelle automatisch eingerichtet."));
                     ui.label(crate::tr!("Standardmodell: {model}", model = model));
                     ui.label(crate::tr!("Alle Rollen verwenden dieses Modell, solange kein eigenes Rollenmodell gewählt ist."));
                     ui.add_space(8.0);
                     ui.horizontal(|ui| ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                         if design::accent_button(ui, egui::Button::new(crate::tr!("Zu den Default-Modellen")), None, BLUE.gamma_multiply(0.7)).clicked() {
                             close = true;
                         }
                     }));
                     return;
                 }
                  if matches!(self, Self::ConnectionInfo) {
                      egui::ScrollArea::vertical().id_salt((modal_id, "body"))
                         .max_height((body_height - 60.0).max(40.0))
                         .auto_shrink([false, true])
                         .show(ui, |ui| crate::connection_info::show(ui, app));
                     ui.add_space(12.0);
                     crate::connection_info::actions(ui, app);
                      return;
                  }
                  if matches!(self, Self::LocalFactory) {
                      let progress = app.local_startup.get_or_insert_with(Default::default);
                       let has_actions = progress.error.is_some()
                           || (progress.connected_at.is_some() && progress.runner_warning.is_some());
                      let _body = egui::ScrollArea::vertical().id_salt((modal_id, "local-startup"))
                          .animated(false)
                          .max_height((body_height - if has_actions { 72.0 } else { 0.0 }).max(0.0))
                          .min_scrolled_height(0.0).auto_shrink([false, true])
                          .show(ui, |ui| progress.show_body(ui, app.error.as_deref()));
                      #[cfg(test)]
                      ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-local-startup-body"),
                          egui::Rect::from_min_size(_body.inner_rect.min,
                              egui::vec2(_body.inner_rect.width(), _body.inner_rect.height().min(_body.content_size.y)))));
                      let (retry, finished) = if has_actions {
                          ui.separator();
                          design::dialog_footer(ui, |ui| progress.show_actions(ui))
                       } else { progress.show_actions(ui) };
                      if retry { app.start_local_factory(); close = true; }
                      else if finished { close = true; }
                      return;
                  }
                if let Self::RunnerDetails(editor) = self {
                    close = editor.show(ui, app, body_height, modal_id);
                    return;
                }
                if let Self::RestartOfflineIntent { ticket, revision, summary } = self {
                    let text_limit = (body_height - design::SETTINGS_FOOTER_HEIGHT - 12.0).max(0.0);
                    let text = egui::WidgetText::from(summary.as_str()).into_galley(
                        ui, Some(egui::TextWrapMode::Wrap), ui.available_width(), egui::TextStyle::Body,
                    );
                    let _body = if text.size().y <= text_limit {
                        ui.label(text).rect
                    } else {
                        egui::ScrollArea::vertical().id_salt((modal_id, "offline-restart"))
                            .max_height(text_limit).min_scrolled_height(0.0).auto_shrink([false, true])
                            .show(ui, |ui| { ui.label(text); }).inner_rect
                    };
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| d.insert_temp(modal_id.with("test-restart-body"), _body));
                    ui.add(egui::Separator::default().spacing(6.0));
                    design::dialog_footer(ui, |ui| {
                        let confirm = design::button(ui, egui::Button::new(crate::tr!("Intent neu starten")),
                            design::offline(app.online));
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| d.insert_temp(modal_id.with("test-restart-confirm"), confirm.rect));
                        if confirm.clicked() {
                            app.write(crate::tr!("Auf anderem Runner neu starten"), "POST",
                                format!("/v1/tasks/{ticket}/restart-offline"),
                                json!(factory_protocol::desktop_reads::RestartOffline { request_id: RequestId::new(), expected_revision: *revision }));
                            close = true;
                        }
                    });
                    return;
                }
                if let Self::RestartLocalRunner { id, name } = self {
                   let _body = egui::ScrollArea::vertical().id_salt((modal_id, "body"))
                      .max_height((body_height - 72.0).max(24.0)).auto_shrink([false, true])
                      .show(ui, |ui| {
                          ui.label(crate::tr!("„{name}“ mit der installierten Runner-Version neben dieser GUI neu starten?", name = name));
                           ui.label(crate::tr!("Identität, Zugang und Journal bleiben erhalten. Laufende Arbeit wird unterbrochen und danach fortgesetzt."));
                       });
                   #[cfg(test)]
                   ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-runner-restart-body"), (_body.inner_rect, _body.content_size)));
                  ui.add_space(12.0);
                  ui.separator();
                   let footer_bottom = ui.cursor().top() + design::SETTINGS_FOOTER_HEIGHT;
                   design::settings_footer(ui, footer_bottom, |ui| {
                       let confirm = design::button(ui,
                             egui::Button::new(crate::tr!("Runner neu starten")),
                             design::pending(app.local_runners_busy));
                      #[cfg(test)]
                      ui.ctx().data_mut(|d| {
                          d.insert_temp(egui::Id::new("test-runner-restart-confirm"), confirm.rect);
                          d.insert_temp(egui::Id::new("test-runner-restart-confirm-enabled"), confirm.enabled());
                      });
                       if confirm.clicked() {
                           app.manage_local_runners(crate::local_runners::Action::Restart { id: *id });
                          close = true;
                      }
                      if ui.button(crate::tr!("Abbrechen")).clicked() { close = true; }
                   });
                   return;
              }
              match self {
                  Self::Form(form) if form.is_project_create() => {
                      close = form.show_project_create(ui, app, body_height);
                      return;
                  }
                  Self::Form(form) if form.is_project_delete() => {
                     let body = egui::ScrollArea::vertical().id_salt((modal_id, "body"))
                         .max_height((body_height - design::SETTINGS_FOOTER_HEIGHT - 12.0).max(0.0))
                         .auto_shrink([false, true])
                         .show(ui, |ui| form.show(ui, app, height));
                     close = body.inner;
                     if !close {
                         ui.separator();
                         form.show_delete_footer(ui, app);
                     }
                     #[cfg(test)]
                     ui.ctx().data_mut(|data| data.insert_temp(modal_id.with("test-body-scroll"), (body.inner_rect, body.content_size)));
                     return;
                 }
                 Self::Form(form) if form.intent_confirmation().is_some() => {
                     let (action, color, test_id) = form.intent_confirmation().unwrap();
                     form.restore_pending(app);
                     if form.request.is_some_and(|id| app.responses.get(&id).is_some_and(Result::is_ok)) {
                         close = true;
                         return;
                     }
                      const DIVIDER_HEIGHT: f32 = 6.0;
                      let text_limit = (body_height - design::SETTINGS_FOOTER_HEIGHT
                          - DIVIDER_HEIGHT - 2.0 * ui.spacing().item_spacing.y).max(0.0);
                      let text = egui::WidgetText::from(form.help.as_str()).into_galley(
                          ui, Some(egui::TextWrapMode::Wrap), ui.available_width(), egui::TextStyle::Body,
                      );
                      // A short confirmation is just text and actions. Only give
                      // the message a scroll viewport when it would crowd out the footer.
                      if text.size().y <= text_limit {
                          let _label = ui.label(text);
                          #[cfg(test)]
                          ui.ctx().data_mut(|d| d.insert_temp(modal_id.with("test-confirmation-body"), (_label.rect, false)));
                      } else {
                          let _body = egui::ScrollArea::vertical().id_salt((modal_id, "body"))
                              .max_height(text_limit).min_scrolled_height(0.0).auto_shrink([false, true])
                              .show(ui, |ui| { ui.label(&form.help); });
                          #[cfg(test)]
                          ui.ctx().data_mut(|d| d.insert_temp(modal_id.with("test-confirmation-body"), (_body.inner_rect, true)));
                      }
                      ui.add(egui::Separator::default().spacing(DIVIDER_HEIGHT));
                     close = form.show_intent_confirmation(ui, app, action, color, test_id);
                     return;
                 }
                 _ => {}
             }
             let _body = egui::ScrollArea::vertical().id_salt((modal_id, "body")).max_height(body_height).auto_shrink([false, true]).show(ui, |ui| {
             match self {
                 Self::Onboarding => {
                     ui.label(crate::tr!("Wie möchtest du deine Factory nutzen?"));
                     ui.add_space(16.0);
                     ui.columns(2, |columns| {
                         if onboarding_tile(&mut columns[0], true, body_height - 52.0).clicked() {
                             app.start_local_factory();
                             close = true;
                         }
                         if onboarding_tile(&mut columns[1], false, body_height - 52.0).clicked() {
                             app.dialog = Some(Self::connection(app.server.clone()));
                             close = true;
                         }
                     });
                 }
                  Self::About => unreachable!("About uses its own full-bleed layout"),
                  Self::RestartLocalRunner { .. } => unreachable!("Restart uses a fixed footer"),
                  Self::RestartOfflineIntent { .. } => unreachable!("Restart uses a fixed footer"),
                   Self::RunnerDetails(_) => unreachable!("Runner details use a fixed footer"),
                   Self::LocalCopy { .. } => unreachable!("Local copy uses a fixed footer"),
                Self::ConnectionInfo=>crate::connection_info::show(ui,app),
                Self::Connection { server, token } => {
                    ui.label(crate::tr!("Serveradresse (HTTPS oder Loopback)")); ui.add(design::singleline(server).desired_width(f32::INFINITY));
                    ui.label(crate::tr!("Zugangstoken")); ui.add(design::singleline(token).password(true).desired_width(f32::INFINITY));
                    ui.small(crate::tr!("Die Verbindung wird für den nächsten Start im Benutzerverzeichnis gespeichert."));
                    ui.horizontal(|ui| {
                        if design::accent_button(ui,egui::Button::new(crate::tr!("Verbinden")),
                            app.connection_active().then_some(crate::tr!("Die Verbindung wird gerade hergestellt.")),BLUE.gamma_multiply(0.7)).clicked() {
                            match app.connect(server.clone(), token.clone()) {
                                Ok(()) => close = true,
                                Err(e) => app.notice_error(e),
                            }
                        }
                    });
                }
                Self::LocalFactory => unreachable!("Local startup has a fixed footer"),
                Self::RemoveLocalRunner { id, name } => {
                    ui.label(crate::tr!("„{name}“ stoppen und aus den gespeicherten lokalen Runnern entfernen?", name = name));
                    ui.label(crate::tr!("Der Runner wird beim nächsten GUI-Start nicht mehr gestartet. Journale und Arbeitsdaten bleiben erhalten."));
                    let busy = app.snapshot.as_ref().is_none_or(|s| crate::local_runners::busy(s, *id));
                    if busy {
                        ui.label(crate::tr!("Dieser Runner hat noch nicht abgeschlossene Aufträge. Diese zuerst abschließen."));
                    }
                    ui.horizontal(|ui| {
                         if design::button(ui, egui::Button::new(crate::tr!("Runner entfernen")),
                             design::offline(app.online).or(design::pending(app.local_runners_busy))
                                 .or(design::incompatible(crate::infrastructure::runner_management_incompatible(app)))
                                 .or((!app.access.as_ref().is_some_and(|access| access.role == DeviceRole::Admin))
                                     .then_some(crate::tr!("Ein Admin-Zugang ist erforderlich.")))
                                  .or(busy.then_some(crate::tr!("Dieser Runner hat noch nicht abgeschlossene Aufträge. Diese zuerst abschließen.")))).clicked() {
                            app.manage_local_runners(crate::local_runners::Action::Remove(*id));
                            close = true;
                        }
                        if ui.button(crate::tr!("Abbrechen")).clicked() { close = true; }
                    });
                }
                Self::RemoveOfflineTask(id) => {
                    ui.label(crate::tr!("Diese lokal vorbereitete Aufgabe samt Anhängen entfernen?"));
                    ui.horizontal(|ui| {
                        let blocked = match app.settings.offline_tasks.iter().find(|t| t.id == *id) {
                            None => Some(crate::tr!("Der lokale Intent ist nicht mehr vorhanden.")),
                            Some(task) => task.sync_request.is_some().then_some(crate::tr!("Der Intent wird gerade synchronisiert.")),
                        };
                        if design::button(ui, egui::Button::new(crate::tr!("Entfernen")), blocked).clicked() {
                            app.settings.offline_tasks.retain(|t| t.id != *id);
                            app.settings_dirty = true;
                            close = true;
                        }
                        if ui.button(crate::tr!("Abbrechen")).clicked() { close = true; }
                    });
                }
                 Self::Task(_) => {},
                 Self::IntentHistory { .. } => unreachable!(),
                Self::ProjectSettings(_)=>{},
                 Self::FactorySettings=>{},
                 Self::ModelSetupRequired=>{},
                 Self::ModelDefaultsConfigured { .. }=>{},
                  Self::TaskEditing { .. } | Self::TaskQueue(_) => unreachable!(),
                Self::Form(form) => close = form.show(ui, app, if form.is_project_editor() { body_height } else { height }),
                Self::SessionOptions(_) => unreachable!("Session settings use a fixed footer"),
                Self::Read { request, path, .. } if path.starts_with("/v1/directs/") && path.ends_with("/result-intent") => {
                    match app.responses.get(request) {
                        None => { crate::skeleton::show(ui, crate::skeleton::Kind::Rows); }
                        Some(Ok(value)) => {
                            if let Some(ticket)=value["ticket_id"].as_str().and_then(|id|id.parse().ok()) {
                                if ui.button(crate::tr!("Verknüpften Intent öffnen")).clicked() { app.view_intent(ticket);close=true; }
                            } else { ui.label(crate::tr!("Kein Intent aus diesem Chat erstellt.")); }
                        }
                        Some(Err(_)) => { app.notice(crate::tr!("Verknüpfter Intent konnte nicht geladen werden."));close=true; }
                    }
                }
                Self::Read { request, path, .. } if is_project_usage(path) => {
                    match app.responses.get(request) {
                        Some(Ok(value)) => match serde_json::from_value::<ProjectUsage>(value.clone()) {
                            Ok(report) => {
                                let created = app.snapshot.as_ref()
                                    .and_then(|s| s.projects.iter().find(|p| p.id == report.project_id))
                                    .map(|p| p.created_unix_ms);
                                project_usage_summary(ui, &report, created, chrono::Local::now().date_naive());
                            }
                            Err(error) => usage_load_failed(ui, &crate::tr!("Verbrauch konnte nicht ausgewertet werden: {}", error)),
                        },
                        Some(Err(error)) => usage_load_failed(ui, &crate::tr!("Verbrauch konnte nicht geladen werden: {}", error.message)),
                        None => {
                            ui.colored_label(MUTED, crate::tr!("Verbrauch wird geladen …"));
                            crate::skeleton::show(ui, crate::skeleton::Kind::Rows);
                        }
                    }
                    if ui.add_enabled(app.responses.contains_key(request),egui::Button::new(crate::tr!("Neu laden"))).clicked() {
                        *request=app.next_request;
                        app.next_request+=1;
                        app.in_flight.insert(*request);
                        app.backend.request(*request,"GET".into(),path.clone(),Value::Null);
                    }
                }
                Self::Read { request, path, .. } => {
                    egui::ScrollArea::both().id_salt("read-dialog").max_height(height).show(ui, |ui| {
                        match app.responses.get(request).cloned() {
                            Some(Ok(value)) => { read_content(ui, app, &value, path); },
                            Some(Err(e)) => { ui.colored_label(RED, &e.message); },
                            None => { crate::skeleton::show(ui, crate::skeleton::Kind::Form); },
                        }
                    });
                    ui.horizontal(|ui| { if ui.button(crate::tr!("Schließen")).clicked() { close = true; }
                        if path != "/v1/devices" {
                            if let Some(Ok(v)) = app.responses.get(request) { if ui.button(crate::tr!("Exportieren …")).clicked() { app.backend.save_json("yoloforge-details.json", v.clone()); } }
                        }
                    });
                }
            }
            });
            #[cfg(test)]
            ui.ctx().data_mut(|data| data.insert_temp(modal_id.with("test-body-scroll"), (_body.inner_rect,_body.content_size)));
            };
            if blocked.is_some() {
                design::action_scope(ui, blocked, draw);
            } else {
                draw(ui);
            }
        });
        #[cfg(test)]
        if matches!(self, Self::ModelSetupRequired) {
            ctx.data_mut(|data| data.insert_temp(egui::Id::new("test-model-setup-rect"), response.response.rect));
        }
        #[cfg(test)]
        if matches!(self, Self::IntentHistory { .. }) {
            ctx.data_mut(|data| data.insert_temp(egui::Id::new("test-intent-history-bounds"), response.response.rect));
        }
        #[cfg(test)]
        if matches!(self, Self::LocalCopy { .. }) {
            ctx.data_mut(|data| data.insert_temp(egui::Id::new("test-local-copy-bounds"), response.response.rect));
        }
        if let Self::ProjectSettings(settings) = self {
            if !close && !settings.confirmation_open()
                && (header_close || response.should_close()) {
                close = settings.request_close(app);
            }
            if !close {
                close = settings.overlay(ctx, app);
            }
         } else if matches!(self, Self::FactorySettings) {
            if let Some(mut settings) = app.factory_settings.take() {
                if !close && !settings.confirmation_open() && (header_close || response.should_close()) {
                    close = settings.request_close(app);
                }
                if !close {
                    close = settings.overlay(ctx, app);
                }
                app.factory_settings = Some(settings);
            }
         } else if matches!(self, Self::Task(task) if task.is_transferring(app))
            || matches!(self, Self::Form(form) if form.intent_confirmation_loading(app))
        {
            design::dialog_loading_overlay(&response.response, frame.corner_radius);
        } else if !matches!(self, Self::Onboarding | Self::LocalFactory) && app.image_preview.is_none() && (header_close || response.should_close()) {
            close = true;
        }
        if !close && matches!(self, Self::FactorySettings) {
            crate::model_settings::show_add_dialog(ctx, app);
        }
        if !close && matches!(self, Self::ModelSetupRequired) {
            crate::model_settings::show_add_dialog(ctx, app);
        }
        // Closing always preserves task drafts, including unconfirmed requests in the journal.
        if let Self::Task(task) = self {
            if task.dirty || close {
                task.persist(app);
                task.dirty = false;
            }
        }
        if close {
            if matches!(self, Self::ModelSetupRequired) {
                crate::model_settings::cancel_setup(app);
            }
            if matches!(self, Self::Connection { .. }) && !app.connection_active() && app.dialog.is_none() {
                app.dialog = Some(Self::Onboarding);
            }
            if matches!(self, Self::ModelDefaultsConfigured { .. }) {
                crate::model_settings::open_defaults(app);
            }
            if let Self::FactorySettings = self {
                if let Some(settings) = app.factory_settings.take() {
                    settings.persist(app);
                    app.factory_settings = Some(settings);
                }
            }
            if let Self::ProjectSettings(settings) = self {
                settings.persist(app);
            }
            if let Self::Form(form) = self {
                form.persist(app);
            }
        }
        close
    }
}

fn show_local_copy(ui: &mut egui::Ui, app: &mut App, project: ProjectId, confirm_remove: &mut bool, height: f32) {
    let copy = app.settings.local_copies.iter().find(|c| c.server == app.server && c.project == project);
    let picking = app.local_copy_picker.is_some().then_some(crate::tr!("Die Ordnerauswahl ist noch geöffnet."));
    let body = egui::ScrollArea::vertical().id_salt(("local-copy-body", *confirm_remove))
        .max_height(design::settings_body_height(ui, ui.cursor().top() + height))
        .min_scrolled_height(0.0).auto_shrink([false, true]).show(ui, |ui| {
            if *confirm_remove {
                if let Some(copy) = copy {
                    ui.add(egui::Label::new(egui::RichText::new(copy.path.as_str()).monospace()).wrap().selectable(true));
                }
                ui.add_space(8.0);
                ui.label(crate::tr!("Entfernt nur die Zuordnung. Dateien bleiben erhalten."));
                return;
            }
            if let Some(project) = app.available_projects().iter().find(|p| p.id == project) {
                ui.label(egui::RichText::new(crate::tr!("Projekt: {}", project.name)).strong());
                ui.add_space(8.0);
            }
            if let Some(copy) = copy {
                ui.label(crate::tr!("Zugeordneter Ordner auf diesem Gerät"));
                ui.add(egui::Label::new(egui::RichText::new(copy.path.as_str()).monospace()).wrap().selectable(true));
            } else {
                ui.label(egui::RichText::new(crate::tr!("Keine lokale Kopie registriert")).strong());
            }
            ui.add_space(8.0);
            if copy.is_none() {
                ui.label(crate::tr!("Wähle einen leeren Ordner oder den Stammordner einer vorhandenen Arbeitskopie des Projekts."));
            }
            ui.label(crate::tr!("Die Ordnerauswahl wird direkt übernommen. Der Factory-Stand wird automatisch abgeglichen, ohne lokale Änderungen zu überschreiben."));
        });
    #[cfg(test)]
    ui.ctx().data_mut(|d| {
        let visible_height = body.inner_rect.height().min(body.content_size.y);
        d.insert_temp(egui::Id::new("test-local-copy-body"), egui::Rect::from_min_size(
            body.inner_rect.min, egui::vec2(body.inner_rect.width(), visible_height),
        ));
    });
    let _ = body;
    ui.separator();
    let has_copy = copy.is_some();
    design::dialog_footer(ui, |ui| {
        if *confirm_remove {
            let remove = design::accent_button(ui, egui::Button::new(crate::tr!("Zuordnung entfernen")), picking, RED.gamma_multiply(0.7));
            let cancel = ui.button(crate::tr!("Abbrechen"));
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-local-copy-confirm"), (remove.rect, cancel.rect)));
            if remove.clicked() {
                app.settings.local_copies.retain(|c| c.server != app.server || c.project != project);
                app.local_copy_status.remove(&project);
                app.clear_local_copy_error(project);
                app.backend.persist(app.settings.clone());
                app.sync_details.refresh = true;
                app.project_notice(ToastKind::Success, Some(project), crate::tr!("Zuordnung entfernt. Dateien bleiben erhalten."));
                *confirm_remove = false;
            } else if cancel.clicked() {
                *confirm_remove = false;
            }
        } else {
            let unsupported = app.snapshot.as_ref().is_none_or(|s| !server_supports(s, project_sync::TARGETS_CAPABILITY));
            let choose = design::accent_button(ui, egui::Button::new(if has_copy {
                crate::tr!("Ordner ändern …")
            } else {
                crate::tr!("Ordner auswählen …")
            }), picking.or(design::offline(app.online)).or(unsupported.then_some(crate::tr!("Factory-Server für GUI-eigene lokale Kopien aktualisieren."))), BLUE.gamma_multiply(0.7));
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-local-copy-choose"), (choose.rect, choose.enabled())));
            if choose.clicked() {
                app.local_copy_picker = Some((app.server.clone(), project));
                app.backend.choose_local_copy(project);
            }
            if has_copy {
                let remove = design::button(ui, egui::Button::new(crate::tr!("Zuordnung entfernen")), picking);
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-local-copy-remove"), remove.rect));
                if remove.clicked() {
                    *confirm_remove = true;
                }
            }
        }
    });
}

fn is_project_usage(path: &str) -> bool {
    path.strip_prefix("/v1/projects/")
        .and_then(|path| path.strip_suffix("/usage"))
        .is_some_and(|id| id.parse::<ProjectId>().is_ok())
}

fn usage_load_failed(ui: &mut egui::Ui, message: &str) {
    ui.colored_label(RED, message);
}

fn project_usage_summary(
    ui: &mut egui::Ui,
    report: &ProjectUsage,
    project_created_unix_ms: Option<u64>,
    today: chrono::NaiveDate,
) {
    if !report.groups.iter().any(|group| group.assistant_messages > group.messages_missing_tokens) {
        ui.label(crate::tr!("Noch kein Tokenverbrauch erfasst."));
        return;
    }
    // Match the session counters: use input and output, not the separate
    // cache/reasoning counters, whose overlap depends on the provider.
    let total: u128 = report.groups.iter().map(|group| {
        u128::from(group.tokens.input) + u128::from(group.tokens.output)
    }).sum();
    let local_date = |ms| {
        i64::try_from(ms).ok()
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|date| date.with_timezone(&chrono::Local).date_naive())
            .filter(|date| *date <= today)
    };
    let observed = report.first_observed_unix_ms.and_then(local_date);
    let created = project_created_unix_ms.filter(|ms| *ms != 0).and_then(local_date);
    let start = observed.or(created);
    let since_label = if observed.is_none() && created.is_some() {
        crate::tr!("Berechnet seit Projektanlage")
    } else {
        crate::tr!("Erfasst seit")
    };
    let average = start.map(|start| {
        let days = (today - start).num_days() as u128 + 1;
        (total + days / 2) / days
    });
    for (label, value) in [
        (crate::tr!("Tokens insgesamt"), german_count(total)),
        (since_label, start.map_or_else(|| crate::tr!("Unbekannt").into(), |date| date.format("%d.%m.%Y").to_string())),
        (crate::tr!("Durchschnitt pro Tag"), average.map_or_else(|| crate::tr!("Nicht verfügbar").into(), |count| format!("{} Tokens", german_count(count)))),
    ] {
        design::settings_field(ui, label, |ui| { ui.strong(value); });
    }
}

fn german_count(value: u128) -> String {
    let digits = value.to_string();
    let mut formatted = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.bytes().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            formatted.push('.');
        }
        formatted.push(char::from(digit));
    }
    formatted
}

fn history_line(ui: &mut egui::Ui, at: u64, message: impl Into<egui::RichText>, color: egui::Color32) {
    ui.horizontal_top(|ui| {
        ui.colored_label(MUTED, timestamp(at));
        ui.add(egui::Label::new(message.into().color(color)).wrap());
    });
}

impl TaskDialog {
    pub(crate) fn refocus_prompt(&mut self) {
        self.focused = false;
    }

    fn is_transferring(&self, app: &App) -> bool {
        !self.read_only && self.request.is_some_and(|id| app.in_flight.contains(&id))
    }

    fn restore_submission(&mut self, app: &App) {
        if self.request.is_some_and(|id| app.responses.get(&id)
            .is_some_and(|result| result.as_ref().is_err_and(|error| !error.uncertain))) {
            self.request = None;
        }
        if self.read_only || self.request.is_some() || self.session_prompt || self.local_task.is_some() {
            return;
        }
        self.request = app.settings.pending.iter().find(|r| {
            r.server == app.server
                && crate::model_settings::pending_task(&r.path, &r.body).is_some_and(|task|
                    task["project_id"] == json!(self.draft.project) && task["id"] == json!(self.draft.ticket)
                        && !app.settings.offline_tasks.iter().any(|local| task["request_id"] == json!(local.id))
                        && (self.draft.ticket.is_some() || task["prompt"] == json!(self.draft.prompt)
                            && task["images"] == json!(self.draft.images)))
        }).map(|r| r.id);
    }

    fn has_prompt_content(&self) -> bool {
        !self.draft.prompt.trim().is_empty()
            || !self.draft.images.is_empty()
            || !self.draft.files.is_empty()
    }

    pub(crate) fn offline(draft: TaskDraft, id: RequestId) -> Box<Self> {
        let Dialog::Task(mut task) = Dialog::task(draft.server.clone(), draft.project, None) else { unreachable!() };
        task.draft = draft;
        task.local_task = Some(id);
        task
    }

    fn prepare_offline(&mut self, app: &mut App, action: TaskSubmitAction) {
        if self.draft.ticket.is_some() {
            app.notice(crate::tr!("Bestehende Serveraufgaben können erst nach Wiederverbindung geändert werden."));
            return;
        }
        if !self.has_prompt_content() {
            self.error = Some(crate::tr!("Bitte Text oder Anhänge angeben.").into());
            return;
        }
        if let Err(error) = validate_images(&self.draft.images).and_then(|()| validate_files(&self.draft.files)) {
            self.error = Some(error.into());
            return;
        }
        match app.save_offline_task(self.local_task, self.draft.clone()) {
            Ok(id) => {
                self.local_task = Some(id);
                self.local_done = true;
                self.submit_action = action;
                self.error = None;
                self.dirty = false;
                if app.online { app.sync_offline_tasks(false); }
            }
            Err(error) => app.project_notice(crate::app::ToastKind::Error, Some(self.draft.project), error),
        }
    }
    pub(crate) fn session(app: &App, project: ProjectId, root: CommandId) -> Box<Self> {
        let Dialog::Task(mut composer) = Dialog::task(app.server.clone(), project, None) else { unreachable!() };
        composer.session_prompt = true;
        composer.draft.requested_session = Some(root);
        if let Some(saved) = app.settings.session_prompts.iter().find(|saved|
            saved.draft.server == app.server && saved.draft.requested_session == Some(root))
        {
            composer.draft = saved.draft.clone();
            // A draft is not an immutable submission. Only an outstanding
            // journal entry may retain its retry identity across a restart.
            if let Some(request) = app.settings.pending.iter().find(|request|
                request.server == saved.draft.server && request.body["request_id"] == json!(saved.id)
                    && request.body["prompt"].as_str() == Some(saved.draft.prompt.as_str())
                    && request.body.get("images").unwrap_or(&json!([])) == &json!(saved.draft.images)
                    && request.body.get("files").unwrap_or(&json!([])) == &json!(saved.draft.files))
            {
                composer.id = saved.id;
                composer.request = Some(request.id);
            }
        }
        composer
    }

    pub(crate) fn intent_session(app:&App,project:ProjectId,intent:TicketId)->Box<Self> {
        let mut composer=Self::session(app,project,CommandId(intent.0));
        composer.draft.ticket=Some(intent);
        composer
    }

    /// Admission belongs to the request lifecycle, not to the next visible
    /// composer frame or the lifetime of the transient response cache.
    pub(crate) fn complete_session_prompt(
        &mut self, request: &crate::persistence::PendingWrite, result: &Result<Value, crate::backend::Failure>,
    ) -> bool {
        if !self.session_prompt || request.server != self.draft.server
            || request.body["request_id"] != json!(self.id)
            || result.as_ref().is_err_and(|error| error.uncertain) {
            return false;
        }
        if result.is_ok() && request.body["prompt"].as_str() == Some(self.draft.prompt.as_str())
            && request.body.get("images").unwrap_or(&json!([])) == &json!(self.draft.images)
            && request.body.get("files").unwrap_or(&json!([])) == &json!(self.draft.files) {
            self.draft.prompt.clear();
            self.draft.images.clear();
            self.draft.files.clear();
            self.image_keys.clear();
            self.focused = false;
        }
        self.request = None;
        self.id = RequestId::new();
        self.dirty = true;
        true
    }

    pub(crate) fn restore_rejected_session_prompt(&mut self, request: &crate::persistence::PendingWrite) {
        if !self.session_prompt || self.draft.server != request.server || self.has_prompt_content() { return; }
        self.draft.prompt = request.body["prompt"].as_str().unwrap_or_default().into();
        self.draft.images = serde_json::from_value(request.body["images"].clone()).unwrap_or_default();
        self.draft.files = serde_json::from_value(request.body["files"].clone()).unwrap_or_default();
        self.dirty = true;
    }

    pub(crate) fn show_session_prompt(&mut self, ui: &mut egui::Ui, app: &mut App, blocked: Option<&'static str>, footer: &mut SessionPromptFooter) -> Option<u64> {
        let reopen = self.draft.requested_session.and_then(|root| app.completed_prompt_ticket(root));
        self.show_prompt_in_session(ui, app, None, reopen, blocked, footer)
    }

    pub(crate) fn show_prompt_in_session(
        &mut self, ui: &mut egui::Ui, app: &mut App,
        direct: Option<(Option<&'static str>, Option<factory_protocol::directs::DirectSelection>)>,
        reopen: Option<(TicketId, bool)>,
        session_blocked: Option<&'static str>,
        footer: &mut SessionPromptFooter,
    ) -> Option<u64> {
        let root = self.draft.requested_session.expect("Session composer target");
        // A persisted submission owns its retry identity, not the next draft.
        // Also release composers restored from versions that kept the submitted
        // text locked until a receipt was rendered.
        if direct.is_some() && self.request.is_some() {
            let submitted = app.settings.pending.iter().any(|request| Some(request.id) == self.request
                && request.server == self.draft.server
                && request.body["prompt"].as_str() == Some(self.draft.prompt.as_str())
                && request.body.get("images").unwrap_or(&json!([])) == &json!(self.draft.images)
                && request.body.get("files").unwrap_or(&json!([])) == &json!(self.draft.files));
            if submitted { self.release_submitted_prompt(); }
            else {
                self.request = None;
                self.id = RequestId::new();
                self.dirty = true;
            }
        }
        let intent_target=self.draft.ticket.filter(|_|direct.is_none() && app.snapshot.as_deref().is_some_and(|s|
            server_supports(s,factory_protocol::intent_history::CAPABILITY)));
        let intent_state=intent_target.and_then(|id|app.snapshot.as_ref()?.tickets.iter().find(|t|t.id==id)).map(|t|t.status);
        let intent_mode=intent_state.map(factory_protocol::intent_history::composer_mode);
        let incompatible = direct.is_some() && app.snapshot.as_deref()
            .is_some_and(|s| !server_supports(s, factory_protocol::directs::CAPABILITY));
        let native_root = if direct.is_some() {
            app.snapshot.as_ref().and_then(|s| s.directs.iter().find(|d| d.id == root)).and_then(|d| d.root_command_id)
        } else {
            intent_target.and_then(|id|app.snapshot.as_ref()?.tickets.iter().find(|t|t.id==id)?.execution_command
                .and_then(|id|app.snapshot.as_ref()?.commands.iter().find(|c|c.id==id)).map(RunnerCommand::session_root))
                .or(Some(root))
        };
        let native_path = native_root.map(|id| format!("/v1/commands/{id}/queued-prompt"));
        let direct_queue = direct.is_some() && app.snapshot.as_deref().is_some_and(|s|
            s.directs.iter().find(|d| d.id == root).is_some_and(|d| crate::directs::durable_prompt_queue(s, d)));
        let native_queue = (!direct_queue || app.snapshot.as_deref().is_some_and(|s|server_supports(s,SESSION_PROMPT_DELIVERY_CAPABILITY)))
            && reopen.is_none() && native_root.is_some_and(|id| app.native_prompt_queue(id));
        let normal_path = if direct.is_some() { format!("/v1/directs/{root}/prompt") } else { format!("/v1/commands/{}/manual-prompt",native_root.unwrap_or(root)) };
        let idle_path=if direct.is_some() {format!("/v1/directs/{root}/idle/prompt")}else{format!("/v1/commands/{root}/idle/manual-prompt")};
        let reopen_path = reopen.map(|(ticket, implementation)| {
            let action = if implementation { "implementation-prompt" } else { "discussion-prompt" };
            format!("/v1/tasks/{ticket}/{action}")
        });
        let intent_path=intent_target.and_then(|id|match intent_mode? {
            factory_protocol::intent_history::ComposerMode::Supplement|factory_protocol::intent_history::ComposerMode::Interject=>Some(format!("/v1/tasks/{id}/inputs")),
            factory_protocol::intent_history::ComposerMode::Rework=>Some(format!("/v1/tasks/{id}/implementation-prompt")),
            factory_protocol::intent_history::ComposerMode::Discussion if intent_state.is_some_and(|s|s.completed())=>
                Some(format!("/v1/tasks/{id}/discussion-prompt")),
            factory_protocol::intent_history::ComposerMode::Discussion if !native_root.is_some_and(|root|
                app.snapshot.as_ref().is_some_and(|s|s.commands.iter().any(|c|c.session_root()==root
                    && c.agent_spec.as_ref().is_some_and(|spec|spec.discussion))))=>
                Some(format!("/v1/tasks/{id}/inputs")),
            _=>None,
        });
        let path = intent_path.as_ref().or(reopen_path.as_ref()).unwrap_or_else(|| if native_queue { native_path.as_ref().unwrap_or(&normal_path) } else { &normal_path });
        if self.request.is_none() {
            self.request = app.settings.pending.iter().find(|r|
                r.server == self.draft.server && (intent_path.as_ref()==Some(&r.path) || r.path == normal_path || r.path==idle_path || native_path.as_ref() == Some(&r.path)
                     || r.path.ends_with("/discussion-prompt") || r.path.ends_with("/implementation-prompt"))
                    && r.body["request_id"] == json!(self.id)).map(|r| r.id);
        }
        let mcp_submitted = self.poll_mcp_prompt(app);
        let blocked = design::offline(app.online).or(design::incompatible(incompatible)).or(design::pending(self.request.is_some() || self.mcp_prompt_check.is_some()))
            .or(direct.as_ref().map_or(session_blocked, |(blocked, _)| *blocked));
        if blocked.is_none() && ui.is_enabled() && ui.is_visible() && app.dialog.is_none() && app.image_preview.is_none() {
            app.session_attachment_target = Some((root, self.id));
        }
        footer.offer_attachments = true;
        footer.intent_delivery = intent_mode==Some(factory_protocol::intent_history::ComposerMode::Interject)
            || direct.is_none() && app.snapshot.as_deref().is_some_and(|s|
            s.commands.iter().find(|c|c.session_root()==root)
                .is_some_and(|c|c.agent_spec.as_ref().is_some_and(|spec|!spec.discussion)));
        footer.offer_delivery = reopen.is_none() && (direct.is_some() || footer.intent_delivery && (native_queue || intent_path.is_some()) && blocked.is_none())
            && app.snapshot.as_deref().is_some_and(|s| server_supports(s, SESSION_PROMPT_DELIVERY_CAPABILITY));
        let label = if intent_mode==Some(factory_protocol::intent_history::ComposerMode::Supplement) {
            crate::tr!("Ergänzen")
        } else if intent_mode==Some(factory_protocol::intent_history::ComposerMode::Rework) || reopen.is_some_and(|(_, implementation)| implementation) {
            crate::tr!("Nacharbeit anfordern")
        } else if footer.intent_delivery { crate::tr!("Reinrufen") } else { crate::tr!("Senden") };
        let (submit_from_prompt, submit) = session_prompt_bar_with_action(ui, root, footer, label, blocked,
            |ui| self.show_body(ui, app));
        let shortcut=ui.ctx().data_mut(|d|
            d.remove_temp::<PromptDelivery>(egui::Id::new(("session-delivery-shortcut",root))));
        let selected=footer.delivery.take();
        let delivery=if submit.clicked() {None}else{selected.or(shortcut)};
        if delivery.is_some() && !footer.offer_delivery && blocked.is_none() {
            app.project_notice(ToastKind::Error,Some(self.draft.project),crate::tr!("Diese Session unterstützt die Zustellaktion noch nicht."));
            return None;
        }
        if footer.pick_attachments {
            app.backend.pick_attachments(self.id);
        }
        let mut submitted = mcp_submitted;
        if submit.clicked() || (submit.enabled() && (submit_from_prompt || delivery.is_some()) && app.dialog.is_none()) {
            let validation = if !self.has_prompt_content() {
                Err(crate::tr!("Bitte Text oder Anhänge angeben."))
            } else {
                validate_images(&self.draft.images).and_then(|()| validate_files(&self.draft.files))
            };
            if let Err(error) = validation {
                app.project_notice(ToastKind::Error, Some(self.draft.project), error);
            } else {
                self.persist(app);
                 let mut body = if let Some((_, selection)) = direct.as_ref().filter(|_| !native_queue) {
                    json!(factory_protocol::directs::PromptDirect {
                        request_id: self.id, prompt: self.draft.prompt.clone(),
                        selection: selection.clone(), images: self.draft.images.clone(), files: self.draft.files.clone(),
                    })
                } else { json!(PromptSession {
                    request_id: self.id, prompt: self.draft.prompt.clone(),
                    images: self.draft.images.clone(), files: self.draft.files.clone(),
                }) };
                 if intent_path.is_none() && native_queue && direct.is_none() && app.snapshot.as_deref().is_some_and(|s|
                     server_supports(s, SESSION_PROMPT_CONTINUATION_CAPABILITY)) {
                     body["allow_continuation"] = json!(true);
                 }
                 if intent_path.as_ref().is_some_and(|p|p.ends_with("/inputs")) || native_queue && footer.offer_delivery {
                      body["delivery"] = json!(delivery.unwrap_or(if footer.intent_delivery || intent_path.as_ref().is_some_and(|p|p.ends_with("/inputs")) {
                          PromptDelivery::Steer
                      } else { PromptDelivery::Queue }));
                 }
                 let path=if intent_path.is_none() && !native_queue && delivery.is_some_and(|mode|mode!=PromptDelivery::Queue) {idle_path.clone()}else{path.clone()};
                  if direct.is_none() && body.pointer("/selection/optional_mcps").is_some_and(Value::is_array) {
                      let read = crate::model_settings::ephemeral(app, "GET",
                          format!("/v1/projects/{}/mcp/local", self.draft.project), Value::Null);
                      self.mcp_prompt_check = Some((read, path, body));
                  } else {
                      self.request = Some(app.write(crate::tr!("Session prompten"), "POST", path, body));
                  }
                submitted = self.request;
                if let Some(tab) = app.tabs.iter_mut().find(|tab| tab.root == native_root.unwrap_or(root)) {
                     if let Some((intent, _)) = reopen { tab.intent = Some(intent); }
                    tab.selected_execution = None;
                    tab.follow = true;
                }
                self.dirty = true;
            }
        }
        if direct.is_some() && submitted.is_some() {
            self.release_submitted_prompt();
        }
        if self.dirty {
            self.persist(app);
            self.dirty = false;
        }
        submitted
    }

    fn release_submitted_prompt(&mut self) {
        self.request = None;
        self.id = RequestId::new();
        self.draft.prompt.clear();
        self.draft.images.clear();
        self.draft.files.clear();
        self.image_keys.clear();
        self.focused = false;
        self.dirty = true;
    }

    pub(crate) fn receive_history(&mut self, before: Option<u64>, result: Result<TaskHistoryPage, String>) {
        self.history.loading = false;
        match result {
            Ok(page) => {
                self.history.error = None;
                let empty = self.history.entries.is_empty();
                let oldest = self.history.entries.last().map(|e| e.sequence);
                self.history.entries.extend(page.entries);
                self.history.entries.sort_by_key(|entry| std::cmp::Reverse(entry.sequence));
                self.history.entries.dedup_by_key(|entry| entry.sequence);
                if before.is_some() || empty {
                    self.history.next_before = page.next_before;
                } else if let (Some(oldest), Some(next_before)) = (oldest, page.next_before) {
                    // If the newest page jumped over our cached timeline, reset
                    // older pagination so there is no invisible gap.
                    if next_before > oldest {
                        self.history.entries.retain(|entry| entry.sequence >= next_before);
                        self.history.next_before = Some(next_before);
                    }
                }
            }
            Err(error) => self.history.error = Some(error),
        }
    }

    fn show_history(&mut self, ui: &mut egui::Ui, app: &mut App) -> bool {
        let Some(id) = self.draft.ticket else { return false };
        if self.draft.server != app.server || app.snapshot.as_ref().is_some_and(|snapshot| {
            snapshot.tickets.iter().any(|ticket| ticket.id == id && task_bucket(snapshot, ticket) == TaskBucket::Draft)
        }) {
            return false;
        }
        ui.add_space(8.0);
        ui.separator();
        design::section_heading(ui, crate::tr!("Verlauf"));
        self.show_history_body(ui, app, false)
    }

    fn show_history_body(&mut self, ui: &mut egui::Ui, app: &mut App, standalone: bool) -> bool {
        let Some(ticket) = self.draft.ticket else { return false };
        if self.draft.server != app.server {
            return false;
        }
        let cursor = app.snapshot.as_ref().map_or(0, |s| s.event_cursor);
        if app.online && !self.history.loading && self.history.error.is_none()
            && self.history.cursor != Some(cursor)
        {
            self.history.loading = true;
            self.history.cursor = Some(cursor);
            app.backend.task_history(self.id, ticket, None);
        }
        ui.scope(|ui| {
            let mut font = egui::TextStyle::Body.resolve(ui.style());
            font.size += 1.0;
            ui.style_mut().text_styles.insert(egui::TextStyle::Body, font);
            self.show_history_entries(ui, app, ticket, standalone)
        }).inner
    }

    fn show_history_entries(&mut self, ui: &mut egui::Ui, app: &mut App, ticket: TicketId, standalone: bool) -> bool {
        let snapshot = app.snapshot.clone();
        let intent = snapshot.as_ref().and_then(|s| s.tickets.iter().find(|t| t.id == ticket));
        let mut linked = std::collections::BTreeSet::new();
        if let Some((s, intent)) = snapshot.as_deref().zip(intent) {
            if self.read_only && intent.execution_command.is_none() {
                let status = task_display_status(s, intent);
                history_line(ui, intent.updated_unix_ms, status, crate::views::status_color(status));
            }
            if let Some(reason) = task_runner_blocker(s, intent) {
                design::routing_note_spacing(ui);
                history_line(ui, intent.updated_unix_ms, reason, AMBER);
            }
            // The current execution and queued/running review should be reachable
            // even before the paginated journal has returned.
            if self.read_only {
                for c in s.commands.iter().rev().filter(|c| {
                    Some(c.id) == intent.execution_command
                        || (matches!(c.state, CommandState::Pending | CommandState::Accepted)
                            && c.agent_spec.as_ref().is_some_and(|a| a.review_of == Some(ticket)))
                }) {
                    if self.history.entries.iter().any(|entry| entry.command_id == Some(c.id)) {
                        continue;
                    }
                    linked.insert(c.id);
                    if self.show_intent_run(ui, app, c, None, standalone) {
                        return true;
                    }
                }
            }
        }
        let mut entries = self.history.entries.iter().filter(|entry| entry.message != DISCUSSION_OPEN_NOTE).peekable();
        if entries.peek().is_none() {
            if let Some((ticket, note)) = app.snapshot.as_ref().and_then(|s| s.tickets.iter().find(|t| t.id == ticket))
                .and_then(|t| visible_routing_note(t).map(|note| (t, note)))
            {
                design::routing_note_spacing(ui);
                history_line(ui, ticket.updated_unix_ms, note,
                    crate::views::intent_wait_color(ticket.status, ticket.state_changed_unix_ms),
                );
            } else if app.online && !self.history.loading && self.history.error.is_none() {
                ui.colored_label(MUTED, crate::tr!("Noch keine Einträge."));
            }
        }
        for entry in entries {
            let open = ui.push_id(entry.sequence, |ui| {
                if let Some(order) = entry.factory_order {
                    return crate::conversation::factory_order_block(ui, |ui| {
                        use factory_protocol::FactoryOrderKind::*;
                        ui.colored_label(crate::app::PURPLE, match order {
                            Prompt => crate::tr!("Factory-Auftrag · Prompt"),
                            Deterministic => crate::tr!("Factory-Auftrag · deterministisch"),
                        });
                        history_line(ui, entry.created_unix_ms, crate::i18n::label(&entry.message), ui.visuals().text_color());
                        if let Some(c) = entry.command_id.filter(|id| self.read_only && linked.insert(*id))
                            .and_then(|id| snapshot.as_ref()?.commands.iter().find(|c| c.id == id))
                            .filter(|c| c.kind == CommandKind::RunAgent)
                        {
                            return self.show_intent_run(ui, app, c, Some(entry), standalone);
                        }
                        false
                    }).inner;
                }
                if self.read_only {
                    if let Some(c) = entry.command_id.filter(|id| linked.insert(*id))
                        .and_then(|id| snapshot.as_ref()?.commands.iter().find(|c| c.id == id))
                    {
                        return self.show_intent_run(ui, app, c, Some(entry), standalone);
                    }
                }
                let level = if entry.level == TaskHistoryLevel::Info {
                    task_routing_level(&entry.message)
                } else {
                    entry.level
                };
                let message = crate::i18n::label(&entry.message);
                let color = if matches!(entry.message.as_str(), "Merger eingereiht" | "Git Merge eingereiht") {
                    crate::views::status_color(message)
                } else {
                    design::history_color(level, ui.visuals().text_color())
                };
                history_line(ui, entry.created_unix_ms, message, color);
                false
            });
            if open.inner { return true; }
        }
        if !app.online {
            return false;
        }
        if self.history.loading {
            if self.read_only {
                ui.label(crate::tr!("Verlauf wird geladen …"));
            }
        } else if self.history.error.is_some() {
            if design::button(ui, egui::Button::new(crate::tr!("Verlauf erneut laden")), None).clicked() {
                self.history.error = None;
                self.history.cursor = None;
            }
        } else if let Some(before) = self.history.next_before {
            if design::button(ui, egui::Button::new(crate::tr!("Ältere Einträge laden")), None).clicked() {
                self.history.loading = true;
                app.backend.task_history(self.id, ticket, Some(before));
            }
        }
        false
    }

    fn show_intent_run(&self, ui: &mut egui::Ui, app: &mut App, c: &RunnerCommand, entry: Option<&TaskHistoryEntry>, standalone: bool) -> bool {
        ui.push_id(c.id, |ui| {
            ui.horizontal_top(|ui| {
                ui.colored_label(MUTED, timestamp(entry.map_or(c.created_unix_ms, |entry| entry.created_unix_ms)));
                let stage = intent_run_stage(c);
                let attempt = || app.snapshot.as_deref().and_then(|s| {
                    let ticket = s.tickets.iter().find(|t| Some(t.id) == self.draft.ticket)?;
                    intent_stage_attempt(s, ticket, c, stage)
                });
                let title = match stage {
                    "Discussion" => crate::tr!("Diskussion").into(),
                    "Git Merge" => crate::tr!("Git Merge").into(),
                    "Implementer" => crate::tr!("Implementierung").into(),
                    "Integrator" => attempt().map_or_else(|| stage.into(), |n| crate::tr!("Integrator Versuch {}", n)),
                    _ => intent_run_role(c).into(),
                };
                ui.strong(title);
                let pending_merger = app.snapshot.as_deref().and_then(|s| merger_pending_status(s, c));
                let (summary, color) = if let Some(status) = pending_merger {
                    (status.to_owned(), crate::views::status_color(status))
                } else {
                    let (summary, level) = intent_run_summary(c, entry);
                    let color = level.map_or_else(|| crate::views::status_color(command_status(c)),
                        |level| design::history_color(level, ui.visuals().text_color()));
                    (summary, color)
                };
                let link = (app.online && c.kind == CommandKind::RunAgent)
                    .then(|| if standalone { crate::tr!("Anzeigen") } else { crate::tr!("OpenCode anzeigen") });
                let font = egui::TextStyle::Body.resolve(ui.style());
                let link_space = link.map_or(0.0, |text| {
                    ui.fonts_mut(|fonts| fonts.layout_no_wrap(text.into(), font.clone(), color).size().x)
                        + ui.spacing().item_spacing.x
                });
                let job = design::elided_text_job(
                    design::elide_first_line(&summary, 88),
                    font, color, (ui.available_width() - link_space).max(0.0), 1,
                );
                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                ui.label(galley).on_hover_text(summary);
                if let Some(link) = link {
                    let open = ui.link(link);
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-intent-run-open", c.id)), open.rect));
                    if open.clicked() {
                        if let Some(ticket) = self.draft.ticket.filter(|_| standalone) {
                            app.view_intent_run(ticket, Some(c.id));
                        } else {
                            app.open_intent_execution(self.draft.project, c.session_root(), c.id);
                        }
                        return true;
                    }
                }
                false
            }).inner
        }).inner
    }

    fn show_read_only_body(&mut self, ui: &mut egui::Ui, app: &mut App) -> bool {
        if !self.payloads_complete {
            if let Some(ticket) = app
                .snapshot
                .as_ref()
                .and_then(|s| app.ticket_for_view(s, self.draft.ticket?))
                .cloned()
            {
                let data = app.task_data(&ticket);
                let source = data.as_deref().unwrap_or(&ticket);
                self.draft.revision = source.revision;
                self.draft.prompt = source
                    .prompt
                    .clone()
                    .unwrap_or_else(|| source.description.clone());
                self.draft.images = source.images.clone();
                self.draft.files = source.files.clone();
                self.draft.requested_session = source.requested_session;
                self.payloads_complete = data.is_some();
            }
        }
        if !self.payloads_complete && app.online {
            let blocked = match self.draft.ticket {
                None => Some(crate::tr!("Kein gespeicherter Intent zum Nachladen vorhanden.")),
                Some(id) => app.task_loading.contains_key(&id).then_some(crate::tr!("Anhänge werden bereits geladen.")),
            };
            if design::button(ui, egui::Button::new(crate::tr!("Anhänge erneut laden")), blocked)
                .clicked()
            {
                if let Some(id) = self.draft.ticket {
                    app.task_errors.remove(&id);
                }
            }
        }
        if !self.draft.images.is_empty() || !self.draft.files.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for (i, image) in self.draft.images.iter().enumerate() {
                    let detail = if self.payloads_complete {
                        design::attachment_details(&image.mime, &image.data)
                    } else {
                        crate::tr!("{} · vollständige Anhangdaten noch nicht verfügbar", image.mime)
                    };
                    design::attachment_preview_tile(ui, &image.name, &detail, |ui| {
                        if self.payloads_complete {
                            app.image_thumbnail(
                                ui,
                                format!(
                                    "task-view/{:?}/{}/{i}",
                                    self.draft.ticket, self.draft.revision.0
                                ),
                                image,
                                design::ATTACHMENT_SIZE - egui::vec2(8.0, 8.0),
                            )
                        } else {
                            ui.label(egui::RichText::new(egui_phosphor::regular::IMAGE).size(32.0))
                        }
                    });
                }
                for file in &self.draft.files {
                    let detail = if self.payloads_complete {
                        design::attachment_details(&file.mime, &file.data)
                    } else {
                        crate::tr!("{} · vollständige Anhangdaten noch nicht verfügbar", file.mime)
                    };
                    design::attachment_preview_tile(ui, &file.name, &detail, |ui| {
                        if self.payloads_complete {
                            design::file_thumbnail(ui, file)
                        } else {
                            ui.label(egui::RichText::new(egui_phosphor::regular::FILE).size(32.0))
                        }
                    });
                }
            });
        }
        design::task_prompt_read_only(ui, &self.draft.prompt, 3);
        self.show_run_assignment(ui, app);
        self.show_history(ui, app)
    }

    fn show_run_assignment(&mut self, ui: &mut egui::Ui, app: &mut App) {
        let Some(id) = self.draft.ticket else { return };
        if app.models.managed() && app.online && self.draft.server == app.server {
            self.model.load(app, &format!("/v1/tasks/{id}/models"));
        }
        let snapshot = app.snapshot.as_deref();
        let ticket = snapshot.and_then(|s| s.tickets.iter().find(|t| t.id == id));
        let command = snapshot.zip(ticket).and_then(|(s, t)| task_command(s, t));
        let model = self.model.value.as_ref().and_then(Option::as_ref)
            .and_then(|models| models.implementer.clone())
            .or_else(|| {
                let profile = &command?.agent_spec.as_ref()?.profile;
                (!profile.model_id.is_empty()).then(|| factory_protocol::models::ModelSelection {
                    access_id: profile.provider_id.clone(),
                    model_id: profile.model_id.clone(),
                })
            });
        if let Some(model) = model {
            let accesses = app.models.factory.value.as_ref().map_or(&[][..], |catalog| catalog.accesses.as_slice());
            let text = crate::tr!("Modell: {}", crate::model_settings::label(accesses, &model));
            ui.add(egui::Label::new(&text).truncate()).on_hover_text(text);
        }
        let assigned = command.or_else(|| {
            let root = ticket?.requested_session?;
            snapshot?.commands.iter().find(|c| c.id == root)
        });
        let runner = assigned.map(|c| c.runner_id).or_else(|| ticket?.requested_runner).map_or("Auto Runner", |id| {
            snapshot.and_then(|s| s.runners.iter().find(|r| r.id == id))
                .map_or(crate::tr!("Runner nicht verfügbar"), |r| r.name.as_str())
        });
        let text = crate::tr!("Zuordnung: {title}", title = runner);
        let detail = snapshot.zip(assigned)
            .map_or_else(|| text.clone(), |(s, c)| format!("{text}\n{}", session_title(s, c)));
        ui.add(egui::Label::new(text).truncate()).on_hover_text(detail);
    }

    fn show_layout(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        height: f32,
        modal_id: egui::Id,
    ) -> bool {
        let expanded = !self.read_only && self.advanced;
        let show_execution_options = expanded && (app.online && app.models.managed() || self.has_runner_choice(app));
        let rows = if show_execution_options { 3.0 } else if expanded { 2.0 } else { 1.0 };
        let footer_height = rows * ui.spacing().interact_size.y + (rows + 1.0) * ui.spacing().item_spacing.y
            + if expanded { 44.0 } else { 20.0 };
        let body = egui::ScrollArea::vertical()
            .id_salt((modal_id, "body"))
            .max_height((height - footer_height).max(40.0))
            .auto_shrink([false, true])
            .show(ui, |ui| self.show_body(ui, app));
        ui.separator();
        let close = if self.read_only {
            body.inner || ui.horizontal(|ui| self.show_footer(ui, app, false, false)).inner
        } else {
            self.show_footer(ui, app, body.inner, show_execution_options)
        };
        #[cfg(test)]
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                modal_id.with("test-body-scroll"),
                (
                    egui::Rect::from_min_size(
                        body.inner_rect.min,
                        egui::vec2(
                            body.inner_rect.width(),
                            body.inner_rect.height().min(body.content_size.y),
                        ),
                    ),
                    body.content_size,
                ),
            )
        });
        close
    }
    pub(crate) fn persist(&self, app: &mut App) {
        if self.read_only {
            return;
        }
        if let Some((direct,_,_)) = self.direct_conversion {
            app.settings.direct_intent_drafts.retain(|d| d.direct != direct || d.draft.server != self.draft.server);
            if !self.request.is_some_and(|id|app.responses.get(&id).is_some_and(Result::is_ok)) {
                app.settings.direct_intent_drafts.push(crate::persistence::DirectIntentDraft { direct, draft: self.draft.clone() });
            }
            app.settings_dirty = true;
            return;
        }
        if let Some(id) = self.local_task {
            if !self.local_done {
                if let Some(task) = app.settings.offline_tasks.iter_mut().find(|t| t.id == id) {
                    task.edit = Some(self.draft.clone());
                    app.settings_dirty = true;
                }
            }
            return;
        }
        if self.session_prompt {
            app.settings.session_prompts.retain(|saved|
                saved.draft.server != self.draft.server || saved.draft.requested_session != self.draft.requested_session);
            if self.request.is_some_and(|id| app.responses.get(&id).is_some_and(Result::is_ok)) {
                app.settings_dirty = true;
                return;
            }
            if !self.draft.prompt.is_empty() || !self.draft.images.is_empty() || !self.draft.files.is_empty() || self.request.is_some() {
                app.settings.session_prompts.push(crate::persistence::SessionPromptDraft {
                    id: self.id, draft: self.draft.clone(),
                });
            }
            app.settings_dirty = true;
            return;
        }
        app.settings.task_drafts.retain(|d| {
            !(d.server == self.draft.server
                && d.project == self.draft.project
                && d.ticket == self.draft.ticket)
        });
        if !self.draft.prompt.is_empty()
            || !self.draft.images.is_empty()
            || !self.draft.files.is_empty()
             || self.draft.implementer.is_some()
             || self.draft.local_mcps.is_some()
             || self.draft.requested_runner.is_some()
            || (self.draft.edit_token.is_some()
                && !self
                    .request
                    .is_some_and(|id| app.responses.get(&id).is_some_and(Result::is_ok)))
        {
            app.settings.task_drafts.push(self.draft.clone());
        }
        app.settings_dirty = true;
    }
    fn show_body(&mut self, ui: &mut egui::Ui, app: &mut App) -> bool {
        ui.spacing_mut().item_spacing.y = 6.0;
        if !self.read_only && !self.session_prompt && app.online {
            self.load_model(app);
        }
        if self.read_only {
            return self.show_read_only_body(ui, app);
        }
        let locked = !self.session_prompt && self.request.is_some();
        if self.image_keys.len() != self.draft.images.len() {
            self.image_keys = self
                .draft
                .images
                .iter()
                .map(|image| image_digest(std::slice::from_ref(image)))
                .collect();
        }
        let submit_from_prompt = ui.add_enabled_ui(!locked, |ui| {
            let mut remove_image = None;
            let mut remove_file = None;
            if !self.draft.images.is_empty() || !self.draft.files.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for (i, image) in self.draft.images.iter().enumerate() {
                        if design::attachment_tile(
                            ui,
                            &image.name,
                            &design::attachment_details(&image.mime, &image.data),
                            design::pending(locked),
                            |ui| {
                                app.image_thumbnail(
                                    ui,
                                    format!("draft/{}", self.image_keys[i]),
                                    image,
                                    design::ATTACHMENT_SIZE - egui::vec2(8.0, 8.0),
                                )
                            },
                        ) {
                            remove_image = Some(i);
                        }
                    }
                    for (i, file) in self.draft.files.iter().enumerate() {
                        if design::attachment_tile(
                            ui,
                            &file.name,
                            &design::attachment_details(&file.mime, &file.data),
                            design::pending(locked),
                            |ui| design::file_thumbnail(ui, file),
                        ) {
                            remove_file = Some(i);
                        }
                    }
                });
            }
            if let Some(i) = remove_image {
                self.draft.images.remove(i);
                self.image_keys.remove(i);
                self.dirty = true;
            }
            if let Some(i) = remove_file {
                self.draft.files.remove(i);
                self.dirty = true;
            }
            let snapshot = app.snapshot.clone();
            let mut history = Vec::new();
            if let Some(s) = snapshot.as_deref() {
                if let Some(root) = self.draft.requested_session.filter(|_| self.session_prompt) {
                    let session_root = s.directs.iter().find(|direct| direct.id == root)
                        .and_then(|direct| direct.root_command_id).unwrap_or(root);
                    history = s.commands.iter().filter(|c| c.session_root() == session_root)
                        .filter_map(|c| {
                            let spec = c.agent_spec.as_ref()?;
                            spec.user_prompt.as_deref().or_else(|| {
                                (spec.manual_turn || spec.discussion || spec.role == factory_protocol::directs::ROLE)
                                    .then(|| spec.prompt.strip_prefix(DISCUSSION_INSTRUCTIONS)
                                        .and_then(|rest| rest.strip_prefix('\n'))
                                        .map(|rest| rest.strip_prefix(DISCUSSION_REPOSITORY_INSTRUCTIONS).unwrap_or(rest).trim_start_matches('\n'))
                                        .unwrap_or(&spec.prompt))
                            })
                                .map(|text| (c.created_unix_ms, text))
                        }).collect();
                    if let Some(tab) = app.tabs.iter().find(|tab| tab.root == session_root || tab.root == root) {
                        let mut seen = std::collections::HashSet::new();
                        for entry in tab.archives.values().flatten().rev() {
                            let message = &entry.message;
                            if message["type"].as_str().or(message["role"].as_str()) != Some("user")
                                || !seen.insert(message["id"].as_str().unwrap_or_default())
                            { continue; }
                            if let Some(text) = message["text"].as_str().or_else(|| match crate::conversation::parts(message).as_slice() {
                                [crate::conversation::Part::Text(text)] => Some(*text),
                                _ => None,
                            }) {
                                if !history.iter().any(|(_, known)| *known == text) {
                                    history.push((message["time"]["created"].as_u64().unwrap_or(entry.captured_unix_ms), text));
                                }
                            }
                        }
                    }
                } else {
                    history = s.tickets.iter().filter(|t| t.status != TicketState::Draft && t.project_id == self.draft.project)
                        .filter_map(|t| t.prompt.as_deref().map(|text| (t.created_unix_ms, text))).collect();
                }
            }
            history.sort_by_key(|(time, _)| *time);
            let history: Vec<_> = history.into_iter().map(|(_, text)| text).filter(|text| !text.trim().is_empty()).collect();
            let (prompt, submit) = design::task_prompt_with_history(ui, &mut self.draft.prompt, 3, &history);
            if self.session_prompt {
                if let Some(root) = self.draft.requested_session {
                    crate::session_interrupt::register_editor(ui.ctx(), root, prompt.id, ui.layer_id(), prompt.rect);
                }
            }
            if self.session_prompt && prompt.has_focus() && prompt.enabled()
                && !ui.data(|d|d.get_temp::<bool>(prompt.id.with("prompt-ime-composing")).unwrap_or_default())
                && !ui.input(|i|i.events.iter().any(|e|matches!(e,egui::Event::Ime(_)))) {
                if let Some(root)=self.draft.requested_session {
                    if let Some(delivery)=session_delivery_shortcut(ui) {
                        ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("session-delivery-shortcut",root)),delivery));
                    }
                }
            }
            if !self.focused && prompt.enabled() && ui.is_visible() && !ui.is_sizing_pass()
                && (!self.session_prompt || app.dialog.is_none())
                && ui.memory(|memory| memory.allows_interaction(ui.layer_id()))
            {
                prompt.request_focus();
                self.focused = true;
            }
            if prompt.changed() {
                self.dirty = true;
            }
            submit
        }).inner;
        if let Some(error) = self.error.as_ref().filter(|_| !self.session_prompt) {
            ui.colored_label(RED, error);
        }
        submit_from_prompt
    }
    fn load_model(&mut self, app: &mut App) {
        if !app.models.managed() { return; }
        crate::model_settings::load_project(app, self.draft.project);
        if let Some(ticket) = self.draft.ticket {
            self.model.load(app, &format!("/v1/tasks/{ticket}/models"));
            if !self.draft.model_loaded {
                if let Some(value) = &self.model.value {
                    self.draft.implementer = value.as_ref().and_then(|models| models.implementer_override.clone());
                    if let Some(base) = &mut self.draft.base {
                        if !base.model_known && app.snapshot.as_ref().is_some_and(|snapshot|
                            snapshot.tickets.iter().any(|t| t.id == ticket && t.revision == self.draft.revision))
                        {
                            base.model_known = true;
                            base.implementer = self.draft.implementer.clone();
                        }
                    }
                    self.draft.model_loaded = true;
                }
            }
        }
    }
    fn show_model(&mut self, ui: &mut egui::Ui, app: &mut App) {
        if !app.models.managed() { return; }
        if let Some(error) = &self.model.error {
            ui.colored_label(RED, error);
            if let Some(ticket) = self.draft.ticket {
            if design::button(ui, egui::Button::new(crate::tr!("Modellauswahl erneut laden")), design::offline(app.online)).clicked() {
                    self.model.fetch(app, &format!("/v1/tasks/{ticket}/models"));
                }
            }
        }
        let Some(catalog) = app.models.factory.value.as_ref() else { return; };
        let default_label = crate::model_settings::effective_implementer(app, self.draft.project)
            .map_or_else(|| "Default".into(), |model| format!("Default ({})",
                crate::model_settings::label(&catalog.accesses, model)));
        let available = app.models.ready_catalog();
        ui.add_enabled_ui(self.draft.ticket.is_none() || self.draft.model_loaded, |ui| {
            if crate::model_settings::choice(ui, ("task-implementer", self.id), &available,
                &mut self.draft.implementer, &default_label, design::pending(self.request.is_some())
                    .or((self.draft.ticket.is_some() && !self.draft.model_loaded).then_some(crate::tr!("Bitte die gespeicherte Modellauswahl abwarten."))))
            {
                self.dirty = true;
                self.draft.model_loaded = true;
            }
        });
    }

    const RUNNER_CHOICE_WIDTH: f32 = 110.0;

    fn has_runner_choice(&self, app: &App) -> bool {
        self.draft.requested_runner.is_some() || app.snapshot.as_deref()
            .is_some_and(|s| server_supports(s, INTENT_RUNNER_CAPABILITY))
    }

    fn show_runner(&mut self, ui: &mut egui::Ui, app: &App, editable: bool) {
        let mut runners = app.snapshot.iter().flat_map(|s| &s.runners)
            .filter(|r| !app.runner_removed(r.id) && !r.capabilities.iter().any(|c|
                c == factory_protocol::project_sync::MERGER_WORKER_CAPABILITY)).collect::<Vec<_>>();
        runners.sort_by(|a,b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
        let selected = self.draft.requested_runner;
        let text = selected.map_or("Auto Runner", |id| runners.iter().find(|r| r.id == id)
            .map_or(crate::tr!("Runner nicht verfügbar"), |r| r.name.as_str()));
        ui.add_enabled_ui(editable, |ui| {
            let response = egui::ComboBox::from_id_salt(("intent-runner", self.id))
                 .width(Self::RUNNER_CHOICE_WIDTH).truncate().selected_text(text).show_ui(ui, |ui| {
                    ui.set_min_width(180.0);
                    for (id, name) in std::iter::once((None, "Auto Runner"))
                        .chain(runners.iter().map(|r| (Some(r.id),r.name.as_str()))) {
                        if design::navigation_row(ui, name, selected == id, None).clicked() {
                            self.draft.requested_runner = id;
                            self.dirty = true;
                            ui.close();
                        }
                    }
                }).response.on_hover_text(crate::tr!("Runner wählen: {}", text))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-runner", self.id)), response.rect));
            design::disabled_tooltip(response, design::pending(!editable));
        });
    }

    fn submit(&mut self, app: &mut App, action: TaskSubmitAction) {
        self.submit_checked(app, action, false);
    }

    fn poll_mcp_submission(&mut self, app: &mut App) -> bool {
        let Some((id, action)) = self.mcp_check else { return false; };
        let Some(result) = app.responses.remove(&id) else { return true; };
        self.mcp_check = None;
        match result.ok().and_then(|v| serde_json::from_value::<factory_protocol::mcp::ProjectLocalMcps>(v).ok()) {
            Some(grants) => {
                crate::mcp_settings::receive_project(app, self.draft.project, grants);
                self.submit_checked(app, action, true);
            }
            None => app.notice_error(crate::tr!("MCP-Einstellungen konnten nicht geladen werden.")),
        }
        false
    }

    pub(crate) fn preparing_prompt(&self) -> bool { self.mcp_prompt_check.is_some() }

    pub(crate) fn cancel_preparing_prompt(&mut self) {
        self.mcp_prompt_check = None;
    }

    fn poll_mcp_prompt(&mut self, app: &mut App) -> Option<u64> {
        let (read, _, _) = self.mcp_prompt_check.as_ref()?;
        let result = app.responses.remove(read)?;
        let (_, path, mut body) = self.mcp_prompt_check.take().unwrap();
        let Some(grants) = result.ok().and_then(|v|
            serde_json::from_value::<factory_protocol::mcp::ProjectLocalMcps>(v).ok())
        else {
            app.notice_error(crate::tr!("MCP-Einstellungen konnten nicht geladen werden."));
            return None;
        };
        crate::mcp_settings::receive_project(app, self.draft.project, grants);
        let mut selected = serde_json::from_value(body["selection"]["optional_mcps"].clone()).ok();
        crate::mcp_settings::reconcile_selection(app, self.draft.project, &mut selected);
        body["selection"]["optional_mcps"] = json!(selected);
        self.request = Some(app.write(crate::tr!("Session prompten"), "POST", path, body));
        self.request
    }

    fn submit_checked(&mut self, app: &mut App, action: TaskSubmitAction, mcp_checked: bool) {
        if self.direct_conversion.is_some() && !app.online {
            return;
        }
        if !app.online || self.local_task.is_some() {
            self.prepare_offline(app, action);
            return;
        }
        if app.models.managed() && self.draft.ticket.is_some() && !self.draft.model_loaded {
            self.error = Some(crate::tr!("Bitte die gespeicherte Modellauswahl abwarten.").into());
            return;
        }
        let supports_runner = app.snapshot.as_deref().is_some_and(|s| server_supports(s, INTENT_RUNNER_CAPABILITY));
        let supports_interview = app.snapshot.as_deref().is_some_and(|s| server_supports(s, INTENT_GRILL_ME_CAPABILITY));
        if !supports_interview && self.draft.grill_me == Some(true) {
            self.error = Some(crate::tr!("Diese Factory unterstützt Grill me nicht. Factory aktualisieren oder Grill me deaktivieren.").into());
            return;
        }
        if !supports_runner && self.draft.requested_runner.is_some() {
            self.error = Some(crate::tr!("Diese Factory unterstützt keine Runner-Auswahl für Intents. Factory aktualisieren oder Auto Runner wählen.").into());
            return;
        }
        let save_draft = matches!(action, TaskSubmitAction::SaveDraft | TaskSubmitAction::SaveDraftAndNew);
        if app.models.needs_setup() && !save_draft {
            self.error = Some(crate::tr!("OpenCode zuerst in den Factory-Einstellungen einrichten.").into());
            return;
        }
        if !self.has_prompt_content() {
            self.error = Some(crate::tr!("Bitte Text oder Anhänge angeben.").into());
            return;
        }
        if let Err(error) = validate_images(&self.draft.images).and_then(|()| validate_files(&self.draft.files)) {
            self.error = Some(error.into());
            return;
        }
        if !mcp_checked && self.draft.local_mcps.is_some() {
            if self.mcp_check.is_none() {
                let id = crate::model_settings::ephemeral(app, "GET",
                    format!("/v1/projects/{}/mcp/local", self.draft.project), Value::Null);
                self.mcp_check = Some((id, action));
            }
            return;
        }
        self.error = None;
        if app.snapshot.as_ref().is_some_and(|snapshot| snapshot.tickets.iter().any(|ticket|
            Some(ticket.id) == self.draft.ticket && ticket.revision.0 > self.draft.revision.0))
        {
            app.project_notice(crate::app::ToastKind::Error, Some(self.draft.project), crate::tr!(
                "Der Intent wurde inzwischen geändert. Dein Entwurf bleibt erhalten. Übernimm deine Änderungen bei Bedarf in einen neuen Intent."
            ));
            return;
        }
        self.submit_action = action;
        crate::mcp_settings::reconcile_selection(app, self.draft.project, &mut self.draft.local_mcps);
        self.draft.requested_session = None;
        let body = SubmitTask {
            runner_selection: (supports_runner && (self.draft.ticket.is_some() || self.draft.requested_runner.is_some()))
                .then_some(IntentRunnerSelection { runner_id: self.draft.requested_runner }),
            include_project_knowledge: Some(self.draft.include_project_knowledge),
            grill_me: self.draft.grill_me.filter(|_| supports_interview),
            edit_token: self.draft.edit_token,
            task: SaveTask {
                requested_session: None,
                request_id: RequestId::new(),
                id: self.draft.ticket,
                expected_revision: self.draft.revision,
                project_id: self.draft.project,
                prompt: self.draft.prompt.clone(),
                images: self.draft.images.clone(),
            },
            draft: save_draft,
            files: self.draft.files.clone(),
        };
        let label = if body.draft { crate::tr!("Entwurf speichern") } else { crate::tr!("Aufgabe einreihen") };
        let (path, value) = if let Some((direct,source,with_changes)) = self.direct_conversion {
            let mode=if with_changes { "with-changes" } else { "without-changes" };
            (format!("/v1/directs/{direct}/finish/intent/{}/{mode}",source.map_or_else(||"none".into(),|id|id.to_string())),
                json!(factory_protocol::models::SubmitTaskWithModel {submission:body,
                    implementer:self.draft.implementer.clone(),local_mcps:self.draft.local_mcps.clone()}))
        } else if app.models.managed() || self.draft.implementer.is_some() || self.draft.local_mcps.is_some() {
            ("/v1/tasks/submit-with-model".into(), json!(factory_protocol::models::SubmitTaskWithModel {
                submission: body, implementer: self.draft.implementer.clone(),
                local_mcps: self.draft.local_mcps.clone(),
            }))
        } else { ("/v1/tasks/submit".into(), json!(body)) };
        self.request = Some(app.write(label, "POST", path, value));
        if let Some(key) = &self.direct_action {
            app.settings.pending_direct_actions.insert(self.request.unwrap(), key.clone());
            app.backend.persist(app.settings.clone());
        }
    }

    fn queue_from_list(&mut self, app: &mut App) -> bool {
        use crate::persistence::DraftQueueResolution;
        if self.mcp_check.is_some() {
            let waiting = self.poll_mcp_submission(app);
            if let Some(error) = self.error.take() {
                app.project_notice(crate::app::ToastKind::Error, Some(self.draft.project), error);
            }
            return !waiting && self.request.is_none();
        }
        let project = Some(self.draft.project);
        let newer = app.online && app.server == self.draft.server && app.snapshot.as_ref().is_some_and(|s|
            s.tickets.iter().any(|t| Some(t.id) == self.draft.ticket && t.status == TicketState::Draft && t.revision.0 > self.draft.revision.0));
        if let Some(request) = self.request {
            if let Some(result) = app.responses.get(&request) {
                if let Err(error) = result {
                    let uncertain = error.uncertain;
                    app.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                    if !uncertain && newer {
                        app.enqueue_draft(self.draft.ticket.unwrap());
                        return true;
                    }
                    if !uncertain {
                        app.project_notice(crate::app::ToastKind::Error, project,
                            crate::tr!("Intent konnte nicht eingereiht werden. Der Entwurf bleibt erhalten. Details stehen im Log."));
                    }
                }
                return true;
            }
            return false;
        }
        if !app.online || app.server != self.draft.server {
            app.project_notice(crate::app::ToastKind::Error, project,
                crate::tr!("Zum Einreihen zuerst mit der Factory verbinden und erneut versuchen."));
            return true;
        }
        if newer {
            app.enqueue_draft(self.draft.ticket.unwrap());
            return true;
        }
        // Do not mistake a still-loading managed Factory for a legacy one and
        // send an empty model override over the saved server choice.
        if app.models.setup_pending() { return false; }
        self.load_model(app);
        if app.models.managed() && !self.draft.model_loaded {
            if let Some(error) = &self.model.error {
                app.action_errors.push((crate::overview::now_ms(), error.clone()));
                app.project_notice(crate::app::ToastKind::Error, project,
                    crate::tr!("Gespeicherte Modellauswahl konnte nicht geladen werden. Bitte erneut einreihen."));
                return true;
            }
            return false;
        }
        if let Some(local) = app.settings.task_drafts.iter_mut().find(|local|
            local.server == self.draft.server && local.project == self.draft.project
                && local.ticket == self.draft.ticket && local.revision != self.draft.revision
                && local.queue_resolution != Some(DraftQueueResolution::LocalCopySaved))
        {
            let fresh = &self.draft;
            let mut rebased = local.clone();
            if !rebased.model_loaded { rebased.implementer = fresh.implementer.clone(); }
            if rebased.local_mcps.is_none() { rebased.local_mcps = fresh.local_mcps.clone(); }
            let local_content = rebased.content_digest();
            let same = local_content == fresh.content_digest() && rebased.implementer == fresh.implementer;
            let unchanged = local.base.as_ref().is_some_and(|base|
                base.content == local_content && (!local.model_loaded
                    || base.model_known && base.implementer == local.implementer));
            let server_unchanged = local.base.as_ref().is_some_and(|base|
                base.content == fresh.content_digest() && (if base.model_known {
                    base.implementer == fresh.implementer
                } else { !local.model_loaded }));
            if !same && !unchanged {
                if server_unchanged {
                    rebased.revision = fresh.revision;
                    rebased.base = fresh.base.clone();
                    rebased.edit_token = fresh.edit_token;
                    rebased.model_loaded = fresh.model_loaded;
                    self.draft = rebased;
                } else {
                    local.queue_resolution = Some(DraftQueueResolution::Conflict);
                    app.settings_dirty = true;
                    app.project_notice(crate::app::ToastKind::Error, project, crate::tr!(
                        "Serverentwurf und lokale Änderungen lassen sich nicht sicher zusammenführen. Wähle „Lokale Änderungen separat sichern“ und danach erneut „Einreihen“."
                    ));
                    return true;
                }
            }
        }
        self.draft.queue_resolution = None;
        self.persist(app);
        self.submit(app, TaskSubmitAction::Queue);
        if let Some(error) = self.error.take() {
            app.project_notice(crate::app::ToastKind::Error, project, error);
        }
        self.request.is_none() && self.mcp_check.is_none()
    }

    fn show_footer(&mut self, ui: &mut egui::Ui, app: &mut App, submit_from_prompt: bool, show_execution_options: bool) -> bool {
        if self.read_only {
            let execution = app.snapshot.as_ref().and_then(|s| {
                let ticket = s.tickets.iter().find(|t| Some(t.id) == self.draft.ticket)?;
                task_session_command(s, ticket).map(|c| (c.session_root(), c.id, ticket.status))
            });
            return ui
                .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut close = ui.button(crate::tr!("Schließen")).clicked();
                    if let Some(ticket) = app.snapshot.as_ref().and_then(|s|
                        s.tickets.iter().find(|t| Some(t.id) == self.draft.ticket && retryable_task(s, t))).cloned()
                    {
                        let path = format!("/v1/tasks/{}/retry", ticket.id);
                        let pending = app.settings.pending.iter().any(|r| r.server == app.server && r.path == path);
                        let retry = design::button(ui, egui::Button::new(crate::tr!("Erneut einreihen")), design::offline(app.online).or(design::pending(pending)));
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-retry", ticket.id)), retry.rect));
                        if retry.clicked() { app.requeue_task(&ticket); }
                    }
                    if let Some((root, id, status)) = execution {
                        let open = ui.button(crate::tr!("OpenCode anzeigen"));
                        #[cfg(test)]
                        ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new(("test-task-dialog-opencode", self.id)), open.rect));
                        if open.clicked() {
                            app.open_intent_session(self.draft.project, root, id, status);
                            close = true;
                        }
                    }
                    close
                })
                .inner;
        }
        ui.add_space(8.0);
        if self.advanced {
            let editable = self.request.is_none();
            if show_execution_options {
                let show_runner = self.has_runner_choice(app);
                ui.horizontal(|ui| {
                    if app.online && app.models.managed() {
                        let runner_space = if show_runner {
                            Self::RUNNER_CHOICE_WIDTH + 2.0 * ui.spacing().button_padding.x + ui.spacing().item_spacing.x
                        } else { 0.0 };
                        let model_width = (ui.available_width() - runner_space).clamp(132.0, 420.0);
                        design::action_scope(ui, design::pending(!editable), |ui| {
                            let _model_control = ui.scope(|ui| {
                                ui.set_width(model_width);
                                self.show_model(ui, app);
                            });
                            #[cfg(test)]
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-model", self.id)), _model_control.response.rect));
                        });
                    }
                    if show_runner {
                        self.show_runner(ui, app, editable);
                    }
                });
            }
            ui.horizontal(|ui| {
                let knowledge = design::action_widget(ui, egui::Checkbox::new(&mut self.draft.include_project_knowledge,
                    crate::tr!("Projektwissen hinzufügen")), design::pending(!editable))
                    .on_hover_text(crate::tr!("Agenten können Projektwissen bei Bedarf per Tool abrufen."));
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-knowledge", self.id)), knowledge.rect));
                if knowledge.changed() {
                    self.dirty = true;
                }
                let attachments = design::icon_button(ui, egui_phosphor::regular::PAPERCLIP,
                    crate::tr!("Bilder und Dateien hinzufügen"), design::pending(!editable));
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-attachments", self.id)), attachments.rect));
                if attachments.clicked() { app.backend.pick_attachments(self.id); }
                if app.online {
                    ui.add_enabled_ui(editable, |ui| {
                        let (button, _) = egui::containers::menu::MenuButton::new("MCPs")
                            .config(egui::containers::menu::MenuConfig::new()
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside))
                            .ui(ui, |ui| {
                                ui.set_min_width(220.0);
                                let changed = egui::ScrollArea::vertical()
                                    .max_height((ui.ctx().content_rect().height() - 128.0).clamp(80.0, 320.0))
                                    .show(ui, |ui| crate::mcp_settings::task_choices(ui, app, self.draft.project, &mut self.draft.local_mcps)).inner;
                                if changed {
                                    self.dirty = true;
                                }
                            });
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-mcps", self.id)), button.rect));
                        design::action_tooltip(ui, button, design::pending(!editable))
                            .on_hover_text(crate::tr!("MCPs für diese Aufgabe auswählen"))
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                    });
                }
            });
            ui.add_space(8.0);
            let _separator = ui.separator();
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-footer-divider", self.id)), _separator.rect));
            ui.add_space(8.0);
        }
        ui.horizontal(|ui| {
            let advanced = design::icon_button(ui, egui_phosphor::regular::SLIDERS_HORIZONTAL,
                if self.advanced { crate::tr!("Erweiterte Optionen ausblenden") } else { crate::tr!("Erweiterte Optionen anzeigen") }, None);
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-advanced", self.id)), advanced.rect));
            if advanced.clicked() { self.advanced = !self.advanced; }
            let mut enabled = self.draft.grill_me.unwrap_or_default();
            let grill_me = design::action_widget(ui, egui::Checkbox::new(&mut enabled, crate::tr!("Grill me")),
                design::pending(self.request.is_some()));
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-grill-me", self.id)), grill_me.rect));
            if grill_me.changed() {
                self.draft.grill_me = Some(enabled);
                self.dirty = true;
            }
            if let Some((ticket, deletion)) = app.snapshot.as_deref().and_then(|s| {
                let ticket = s.tickets.iter().find(|t| Some(t.id) == self.draft.ticket && t.status == TicketState::Draft)?;
                Some((ticket, crate::views::intent_deletion(s, ticket)?))
            }) {
                let delete = design::icon_button(ui, egui_phosphor::regular::TRASH, crate::tr!("Intent löschen"),
                    app.intent_delete_blocker(ticket.id).or(design::pending(self.request.is_some())));
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-draft-delete", self.id)), delete.rect));
                if delete.clicked() {
                    self.delete_confirmation = Some(Box::new(deletion.confirmation(ticket)));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
             ui.spacing_mut().item_spacing.x = 24.0;
            let local = !app.online || self.local_task.is_some();
            let queued = self.keep_queued;
            let converting = self.direct_conversion.is_some();
            let taken = queued && self.draft.ticket.is_some_and(|id| app.snapshot.as_ref()
                .is_some_and(|s| !s.editable_tasks.contains_key(&id)));
            let blocked = design::pending(self.request.is_some()).or(design::offline(app.online || (!converting && self.draft.ticket.is_none())))
                .or(taken.then(|| crate::tr!("Die Factory hat diesen Intent bereits übernommen.")));
             let keep = !queued && app.settings.task_keep_open;
             let draft = !queued && !local && app.settings.task_as_draft;
             let label = if queued { crate::tr!("Speichern") } else { match (local && !converting, draft, keep) {
                (true, _, false) => crate::tr!("Lokal vorbereiten"),
                (true, _, true) => crate::tr!("Vorbereiten & neu"),
                (false, true, false) => crate::tr!("Entwurf"),
                (false, true, true) => crate::tr!("Entwurf & neu"),
                (false, false, false) => crate::tr!("Einreihen"),
                (false, false, true) => crate::tr!("Einreihen & neu"),
            }};
            let submit = design::accent_button(ui, egui::Button::new(label).min_size(egui::vec2(200.0, 36.0)), blocked, design::primary_action_fill());
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-action", self.id, false)), submit.rect));
            if submit.clicked() || (submit.enabled() && submit_from_prompt) {
                self.submit(app, match (draft, keep) {
                    (false, false) => TaskSubmitAction::Queue,
                    (false, true) => TaskSubmitAction::QueueAndNew,
                    (true, false) => TaskSubmitAction::SaveDraft,
                    (true, true) => TaskSubmitAction::SaveDraftAndNew,
                });
            }
            design::action_scope(ui, design::pending(self.request.is_some()).or(blocked), |ui| {
                if !queued && !local {
                    let draft = design::action_widget(ui, egui::Checkbox::new(&mut app.settings.task_as_draft, crate::tr!("Entwurf")), None);
                    if draft.changed() { app.settings_dirty = true; }
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-as-draft", self.id)), draft.rect));
                }
                if queued { return; }
                let keep = design::action_widget(ui, egui::Checkbox::new(&mut app.settings.task_keep_open, crate::tr!("Nicht schließen")), None);
                if keep.changed() { app.settings_dirty = true; }
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-task-keep-open", self.id)), keep.rect));
            });
            });
        });
        false
    }
}

pub(crate) fn answer_text(value: &Value, schema: Option<&Value>) -> String {
    if let Some(label) = schema
        .and_then(|s| s["options"].as_array())
        .and_then(|options| options.iter().find(|option| option["value"] == *value))
        .and_then(|option| option["label"].as_str())
    {
        return label.to_string();
    }
    match value {
        Value::Null => crate::tr!("Noch nicht beantwortet.").into(),
        Value::String(text) => text.clone(),
        Value::Bool(value) => if *value { crate::tr!("Ja") } else { crate::tr!("Nein") }.into(),
        Value::Number(value) => value.to_string(),
        Value::Array(values) => values.iter().map(|v| answer_text(v, schema)).collect::<Vec<_>>().join("\n"),
        Value::Object(values) => values.iter()
            .map(|(key, value)| format!("{key}: {}", answer_text(value, None)))
            .collect::<Vec<_>>().join("\n"),
    }
}

pub(crate) fn question_answer_text(question: &Question, field: Option<&Value>) -> String {
    let answer = question.answer.as_ref().and_then(|answer| {
        field.map_or(Some(answer), |field| field["key"].as_str().and_then(|key| answer.get(key)))
    });
    if question.external.kind == QuestionKind::Permission {
        match answer.and_then(|answer| answer["decision"].as_str()) {
            Some("once") => crate::tr!("Einmal erlaubt").into(),
            Some("always") => crate::tr!("Dauerhaft erlaubt").into(),
            Some("reject") => crate::tr!("Abgelehnt").into(),
            _ => answer.map_or_else(|| crate::tr!("Noch nicht beantwortet.").into(), |v| answer_text(v, field)),
        }
    } else {
        answer.map_or_else(|| crate::tr!("Noch nicht beantwortet.").into(), |v| answer_text(v, field))
    }
}

impl QuestionAnswer {
    fn new(question: Question) -> Self {
        let values = question.external.payload["fields"].as_array().into_iter().flatten()
            .filter_map(|field| {
                let key = field["key"].as_str()?;
                let value = question.answer.as_ref().and_then(|answer| answer.get(key))
                    .or(field.get("default")).cloned().unwrap_or(Value::Null);
                Some((key.to_owned(), value))
            }).collect();
        Self { question, values, custom_answers: BTreeMap::new(), decision: String::new(), images: Vec::new() }
    }

    fn restore_draft(&mut self, app: &App) {
        if let Some(draft) = app.settings.question_drafts.iter()
            .find(|d| d.server == app.server && d.question == self.question.id)
        {
            self.values.extend(draft.values.clone());
            self.custom_answers.clone_from(&draft.custom_answers);
            self.decision.clone_from(&draft.decision);
            self.images.clone_from(&draft.images);
        }
    }

    fn save_draft(&self, app: &mut App) {
        let drafts = &mut app.settings.question_drafts;
        if let Some(draft) = drafts.iter_mut()
            .find(|d| d.server == app.server && d.question == self.question.id)
        {
            if draft.values == self.values && draft.custom_answers == self.custom_answers
                && draft.decision == self.decision && draft.images == self.images
            {
                return;
            }
            draft.values.clone_from(&self.values);
            draft.custom_answers.clone_from(&self.custom_answers);
            draft.decision.clone_from(&self.decision);
            draft.images.clone_from(&self.images);
        } else {
            drafts.push(crate::persistence::QuestionDraft {
                server: app.server.clone(), question: self.question.id,
                values: self.values.clone(), custom_answers: self.custom_answers.clone(),
                decision: self.decision.clone(),
                images: self.images.clone(),
            });
        }
        app.settings_dirty = true;
    }

    fn path(&self) -> String {
        format!("/v1/questions/{}/answer", self.question.id)
    }

    fn pending_request(&self, app: &App) -> Option<u64> {
        let path = self.path();
        app.settings.pending.iter().find(|r| r.server == app.server && r.path == path).map(|r| r.id)
    }

    fn send(&self, app: &mut App, body: AnswerQuestion) {
        let mut body = json!(body);
        if !self.images.is_empty() { body["images"] = json!(self.images); }
        app.write(crate::tr!("Frage beantworten"), "POST", self.path(), body);
    }

    fn offer_images(&self, app: &App) -> bool {
        self.question.external.kind == QuestionKind::Form
            && !self.question.external.external_id.starts_with("intent-clarification-")
            && !self.question.external.external_id.starts_with("routing-clarification-")
            && app.snapshot.as_ref().is_some_and(|s| crate::model::server_supports(s,
                factory_protocol::QUESTION_ANSWER_IMAGES_CAPABILITY))
    }

    fn pick_images(&self, app: &mut App) {
        self.save_draft(app);
        app.backend.pick_question_images(app.server.clone(), self.question.id);
    }

    fn show_images(&mut self, ui: &mut egui::Ui, app: &mut App, blocked: Option<&str>) {
        if self.images.is_empty() { return; }
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            for (index, image) in self.images.iter().enumerate() {
                if design::attachment_tile(
                    ui,
                    &image.name,
                    &design::attachment_details(&image.mime, &image.data),
                    blocked,
                    |ui| app.image_thumbnail(
                        ui,
                        format!("draft/{}", image_digest(std::slice::from_ref(image))),
                        image,
                        design::ATTACHMENT_SIZE - egui::vec2(8.0, 8.0),
                    ),
                ) {
                    remove = Some(index);
                }
            }
        });
        if let Some(index) = remove {
            self.images.remove(index);
            self.save_draft(app);
        }
    }

    fn payload(&self) -> Result<AnswerQuestion, String> {
        validate_images(&self.images).map_err(str::to_string)?;
        let q = &self.question;
        let answer = if q.external.kind == QuestionKind::Permission {
            if self.decision.is_empty() {
                return Err(crate::tr!("Bitte jede Berechtigung ausdrücklich entscheiden.").into());
            }
            json!({"decision": self.decision})
        } else {
            let mut answer = serde_json::Map::new();
            let fields = q.external.payload["fields"]
                .as_array()
                .ok_or(crate::tr!("Unbekanntes Frageformat"))?;
            for schema in fields {
                if !field_enabled(schema, &self.values) || schema["type"] == "external" {
                    continue;
                }
                let key = schema["key"].as_str().ok_or(crate::tr!("Feldschlüssel fehlt"))?;
                let value = self.values.get(key).unwrap_or(&Value::Null);
                if value.is_null() && schema["required"] != true {
                    continue;
                }
                validate_field(schema, value)
                    .map_err(|e| format!("{}: {e}", schema["title"].as_str().unwrap_or(key)))?;
                answer.insert(key.into(), value.clone());
            }
            if !fields.is_empty() && fields.iter().all(|s| s["type"] == "external") {
                return Err(
                    crate::tr!("Externes Formular: Bitte zuerst den angezeigten Link verwenden.").into(),
                );
            }
            Value::Object(answer)
        };
        if answer.to_string().len() > 32768 {
            return Err(crate::tr!("Antwort maximal 32 KiB").into());
        }
        Ok(AnswerQuestion {
            request_id: RequestId::new(),
            legacy_revision: None,
            answer,
        })
    }
}

#[derive(Default)]
pub(crate) struct SessionPromptFooter {
    pub(crate) interrupt_hint: bool,
    offer_delivery: bool,
    intent_delivery: bool,
    delivery: Option<PromptDelivery>,
    pub(crate) details: String,
    pub(crate) status: Option<(std::borrow::Cow<'static, str>, egui::Color32)>,
    pub(crate) discussion: Option<(CommandId, Option<&'static str>)>,
    pub(crate) discussion_action: Option<DiscussionAction>,
    offer_attachments: bool,
    question_images: bool,
    question_images_blocked: Option<&'static str>,
    pick_attachments: bool,
    indicator: Option<crate::conversation::WorkingIndicator>,
}

impl SessionPromptFooter {
    pub(crate) const ROW_HEIGHT: f32 = 36.0;
    const ACTION_GAP: f32 = 12.0;

    fn row(&mut self, ui: &mut egui::Ui, submit: Option<(&str, Option<&str>)>) -> Option<egui::Response> {
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), Self::ROW_HEIGHT),
            egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let gap=ui.spacing().item_spacing.x.max(Self::ACTION_GAP);
            if self.offer_delivery {
                ui.spacing_mut().item_spacing.x=0.0;
                let menu=design::accent_button(ui,egui::Button::new(egui_phosphor::regular::CARET_DOWN)
                    .corner_radius(egui::CornerRadius {nw:0,sw:0,ne:4,se:4}),
                    submit.and_then(|(_,blocked)|blocked),BLUE.gamma_multiply(0.7));
                menu.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,menu.enabled(),crate::tr!("Zustellaktion")));
                #[cfg(test)]
                ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("test-session-delivery-menu"),menu.rect));
                egui::Popup::menu(&menu).show(|ui|{
                        for (mode,label) in prompt_delivery_choices() {
                            if self.intent_delivery && mode == PromptDelivery::Queue { continue; }
                            let label = if self.intent_delivery && mode == PromptDelivery::Interrupt {
                                crate::tr!("Unterbrechen und sofort senden")
                            } else { label };
                            let response=ui.button(label);
                            #[cfg(test)]
                            ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("test-session-delivery-choice",mode as u8)),response.rect));
                            if response.clicked() {self.delivery=Some(mode);ui.close();}
                        }
                });
                menu.on_hover_text(crate::tr!("Zustellaktion"));
            }
            // egui advances the cursor with the spacing active during allocation.
            // Keep the split button joined, but reserve the gap after its main half.
            ui.spacing_mut().item_spacing.x=gap;
            let response = submit.map(|(label, blocked)| design::accent_button(ui,
                if self.offer_delivery {egui::Button::new(label).corner_radius(egui::CornerRadius {nw:4,sw:4,ne:0,se:0})}
                else {egui::Button::new(label)},
                blocked, BLUE.gamma_multiply(0.7)));
            if submit.is_some() {
                if let Some((_root, blocked)) = self.discussion {
                    for (label, action) in [
                        (crate::tr!("Abschließen"), DiscussionAction::Close),
                        (crate::tr!("Umsetzen"), DiscussionAction::Implement),
                    ] {
                        let button=design::button(ui,egui::Button::new(label),blocked);
                        #[cfg(test)]
                        ui.data_mut(|d|d.insert_temp(egui::Id::new(("test-discussion-footer-action",_root,
                            matches!(action,DiscussionAction::Implement))),(button.rect,button.enabled())));
                        if button.clicked() {self.discussion_action=Some(action);}
                    }
                }
                if self.offer_attachments {
                    let attachments = design::icon_button(ui, egui_phosphor::regular::PAPERCLIP,
                        if self.question_images { crate::tr!("Bilder hinzufügen") } else { crate::tr!("Bilder und Dateien hinzufügen") },
                        if self.question_images { self.question_images_blocked } else { submit.and_then(|(_, blocked)| blocked) });
                    #[cfg(test)]
                    ui.data_mut(|d| d.insert_temp(egui::Id::new("test-session-attachments"), attachments.rect));
                    self.pick_attachments = attachments.clicked();
                }
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if self.interrupt_hint {
                    ui.label(egui::RichText::new(crate::tr!("esc nochmal drücken für Abbruch"))
                        .monospace().color(crate::app::PURPLE));
                    if !self.details.is_empty() {
                        ui.add(egui::Label::new(egui::RichText::new(&self.details).monospace().color(MUTED))
                            .truncate().show_tooltip_when_elided(false))
                            .on_hover_text(&self.details);
                    }
                    return;
                }
                self.indicator = Some(crate::conversation::WorkingIndicator::reserve(ui));
                if let Some((label, color)) = self.status.as_ref() {
                    let mut details = egui::text::LayoutJob::default();
                    let font_id = egui::TextStyle::Monospace.resolve(ui.style());
                    details.append(label, 0., egui::TextFormat { font_id: font_id.clone(), color: *color, ..Default::default() });
                    if !self.details.is_empty() {
                        details.append(&format!(" · {}", self.details), 0., egui::TextFormat { font_id, color: MUTED, ..Default::default() });
                    }
                    let tooltip = details.text.clone();
                    ui.add(egui::Label::new(details).truncate().show_tooltip_when_elided(false)).on_hover_text(tooltip);
                } else if !self.details.is_empty() {
                    ui.add(egui::Label::new(egui::RichText::new(&self.details).monospace().color(MUTED))
                        .truncate().show_tooltip_when_elided(false))
                        .on_hover_text(&self.details);
                }
            });
            response
        }).inner
    }

    pub(crate) fn ensure_visible(&mut self, ui: &mut egui::Ui) {
        if self.indicator.is_none() && !self.interrupt_hint {
            egui::Frame::new().inner_margin(crate::conversation::SURFACE_INSET)
                .show(ui, |ui| self.row(ui, None));
        }
    }

    pub(crate) fn paint(self, active: bool) {
        if let Some(indicator) = self.indicator { indicator.paint(active); }
    }
}

pub(crate) fn prompt_delivery_choices() -> [(PromptDelivery,&'static str);3] {
    [(PromptDelivery::Queue,crate::tr!("Nach Abschluss senden")),
     (PromptDelivery::Steer,crate::tr!("Beim nächsten Schritt senden")),
     (PromptDelivery::Interrupt,crate::tr!("Unterbrechen und senden"))]
}

fn session_delivery_shortcut(ui: &mut egui::Ui) -> Option<PromptDelivery> {
    ui.input_mut(|input|{
        let mut delivery=None;
        input.events.retain(|event|{
            if let egui::Event::Key {key:egui::Key::Enter,pressed:true,repeat,modifiers,..}=event {
                if modifiers.ctrl && !modifiers.shift && !modifiers.mac_cmd {
                    if !repeat {delivery=Some(if modifiers.alt {PromptDelivery::Interrupt}else{PromptDelivery::Steer});}
                    return false;
                }
            }
            true
        });
        delivery
    })
}

pub(crate) fn waiting_session_prompt(ui: &mut egui::Ui, root: CommandId, footer: &mut SessionPromptFooter, blocked: &'static str) {
    session_prompt_bar(ui, root, footer, Some(blocked), |ui| {
        ui.add_enabled_ui(false, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            design::task_prompt_with_history(ui, &mut String::new(), 3, &[]);
        });
        false
    });
}

pub(crate) fn session_prompt_bar<T>(
    ui: &mut egui::Ui, root: CommandId, footer: &mut SessionPromptFooter, blocked: Option<&'static str>,
    editor: impl FnOnce(&mut egui::Ui) -> T,
) -> (T, egui::Response) {
    session_prompt_bar_with_action(ui, root, footer, crate::tr!("Senden"), blocked, editor)
}

fn session_prompt_bar_with_action<T>(
    ui: &mut egui::Ui, root: CommandId, footer: &mut SessionPromptFooter, label: &str,
    blocked: Option<&'static str>, editor: impl FnOnce(&mut egui::Ui) -> T,
) -> (T, egui::Response) {
    let editor_height = (ui.ctx().content_rect().height() * 0.35).clamp(100.0, 280.0);
    let (enter, submit) = egui::Frame::new()
        .inner_margin(crate::conversation::SURFACE_INSET)
        .show(ui, |ui| {
            let enter = egui::ScrollArea::vertical().id_salt(("session-prompt-editor", root))
                .max_height(editor_height)
                // Measure against the editor budget rather than the bottom panel's cached height.
                .min_scrolled_height(editor_height)
                .auto_shrink([false, true])
                .show(ui, editor).inner;
            let submit = footer.row(ui, Some((label, blocked))).unwrap();
            (enter, submit)
        }).inner;
    #[cfg(test)]
    ui.ctx().data_mut(|d| {
        d.insert_temp(egui::Id::new(("test-session-prompt-submit", root)), submit.rect);
        d.insert_temp(egui::Id::new(("test-session-prompt-enabled", root)), submit.enabled());
    });
    (enter, submit)
}

pub(crate) fn session_question_fields(question: &Question) -> Option<&[Value]> {
    if question.external.kind != QuestionKind::Form { return None; }
    let fields = question.external.payload["fields"].as_array()?;
    (!fields.is_empty() && fields.iter().all(|schema| schema["hidden"] != true && schema["key"].is_string()
        && schema["when"].as_array().is_none_or(Vec::is_empty)
        && matches!(schema["type"].as_str(), Some("string" | "multiselect")))).then_some(fields)
}

fn session_question_tab(root: CommandId, question: &Question) -> egui::Id {
    egui::Id::new(("session-question-tab", root, question.id))
}

fn session_field_valid(schema: &Value, value: &Value) -> bool {
    !value.is_null() && validate_field(schema, value).is_ok()
        && !value.as_array().is_some_and(Vec::is_empty)
        && !value.as_str().is_some_and(|text| text.trim().is_empty())
}

fn session_field_title(schema: &Value) -> &str {
    schema["title"].as_str().or(schema["key"].as_str()).unwrap_or(crate::tr!("Frage"))
}

fn session_field_preview(schema: &Value, value: &Value) -> String {
    if value.is_null() { String::new() } else { answer_text(value, Some(schema)) }
}

// Keep predefined selections and the custom draft independent, even when the
// custom text is identical to one of the option values.
fn session_field_value(entry: &QuestionAnswer, schema: &Value) -> Value {
    let key = schema["key"].as_str().unwrap();
    let value = &entry.values[key];
    if schema["type"] == "multiselect" {
        if let Some(custom) = entry.custom_answers.get(key).filter(|draft| draft.selected && !draft.text.trim().is_empty()) {
            let mut selected = value.as_array().cloned().unwrap_or_default();
            let custom = json!(custom.text);
            if !selected.contains(&custom) { selected.push(custom); }
            return json!(selected);
        }
    }
    value.clone()
}

pub(crate) fn session_question_controls(ui: &mut egui::Ui, app: &mut App, root: CommandId, question: &Question, blocked: Option<&'static str>) {
    let fields = session_question_fields(question).unwrap();
    let mut entry = QuestionAnswer::new(question.clone());
    entry.restore_draft(app);
    let tab_id = session_question_tab(root, question);
    let mut tab = ui.data(|d| d.get_temp::<usize>(tab_id)).unwrap_or(0).min(fields.len());
    let blocked = blocked.or(design::pending(entry.pending_request(app).is_some()));
    if fields.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            for (index, schema) in fields.iter().enumerate() {
                let value = session_field_value(&entry, schema);
                let status = if session_field_valid(schema, &value) { crate::tr!("Bereit") }
                    else if value.is_null() && schema["required"] != true { crate::tr!("Optional") }
                    else { crate::tr!("Offen") };
                let title = format!("{status} · {}", session_field_title(schema));
                let response = design::tab(ui, &title, tab == index, 180.0, false).0;
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-inline-question-tab", question.id, index)), response.rect));
                if response.clicked() { tab = index; ui.ctx().request_repaint(); }
            }
            let index = fields.len();
            let response = design::tab(ui, crate::tr!("Übersicht"), tab == index, 180.0, false).0;
            #[cfg(test)]
            ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-inline-question-tab", question.id, index)), response.rect));
            if response.clicked() { tab = index; ui.ctx().request_repaint(); }
        });
        ui.data_mut(|d| d.insert_temp(tab_id, tab));
        ui.add_space(design::QUESTION_SECTION_GAP);
    }
    let Some(schema) = fields.get(tab) else {
        for schema in fields {
            let value = session_field_value(&entry, schema);
            let preview = session_field_preview(schema, &value);
            let preview = if !preview.trim().is_empty() { &preview } else if schema["required"] == true {
                crate::tr!("Antwort fehlt")
            } else { crate::tr!("Keine Antwort") };
            ui.label(format!("{}: {preview}", session_field_title(schema)));
        }
        return;
    };
    let key = schema["key"].as_str().unwrap();
    let value = entry.values.get_mut(key).unwrap();
    let before = (value.clone(), entry.custom_answers.get(key).cloned());
    design::action_scope(ui, blocked, |ui| {
        question_field_heading(ui, schema);
        ui.push_id(key, |ui| {
            if let Some(options) = single_choice_options(schema) {
                single_choice_radios(ui, options, schema["custom"] == true, value, &mut entry.custom_answers, key);
            } else if schema["type"] == "multiselect" {
                let options = schema["options"].as_array().map_or(&[][..], Vec::as_slice);
                let mut selected = value.as_array().cloned().unwrap_or_default();
                for (i, option) in options.iter().enumerate() {
                    let checked = selected.contains(&option["value"]);
                    if ui.push_id(i, |ui| question_option(ui, checked, true, question_option_label(option), option["description"].as_str())).inner {
                        if checked { selected.retain(|v| v != &option["value"]); }
                        else { selected.push(option["value"].clone()); }
                        *value = if selected.is_empty() { Value::Null } else { json!(selected) };
                    }
                }
                if schema["custom"] == true {
                    let own = entry.custom_answers.get(key).is_some_and(|draft| draft.selected);
                    if ui.push_id("own", |ui| question_option(ui, own, true, crate::tr!("Eigene Antwort"), None)).inner {
                        entry.custom_answers.entry(key.to_owned()).or_default().selected = !own;
                    }
                }
            }
        });
    });
    if before.0 != *value || before.1.as_ref() != entry.custom_answers.get(key) {
        entry.save_draft(app);
        ui.ctx().request_repaint();
    }
}

pub(crate) fn session_question_prompt(ui: &mut egui::Ui, app: &mut App, root: CommandId, question: &Question, footer: &mut SessionPromptFooter) {
    footer.discussion = None;
    let fields = session_question_fields(question).unwrap();
    let tab_id = session_question_tab(root, question);
    let tab = ui.data(|d| d.get_temp::<usize>(tab_id)).unwrap_or(0).min(fields.len());
    let multi = fields.len() > 1;
    let review = tab == fields.len();
    let mut entry = QuestionAnswer::new(question.clone());
    if crate::model::needs_answer(question) { entry.restore_draft(app); }
    let pending = design::pending(entry.pending_request(app).is_some() || !crate::model::needs_answer(question));
    footer.question_images = entry.offer_images(app);
    footer.offer_attachments = footer.question_images;
    footer.question_images_blocked = pending.or(design::offline(app.online));
    let invalid = |entry: &QuestionAnswer| fields.iter().any(|schema| {
        let value = session_field_value(entry, schema);
        (!value.is_null() || schema["required"] == true || fields.len() == 1)
            && !session_field_valid(schema, &value)
    });
    let blocked = pending.or_else(|| if review || !multi {
        design::offline(app.online).or(invalid(&entry).then_some(crate::tr!("Ergänze die fehlenden oder ungültigen Antworten.")))
    } else { None });
    let label = if !multi { crate::tr!("Antwort abgeben") }
        else if review { crate::tr!("Antworten absenden") } else { crate::tr!("Prüfen & absenden") };
    let offer_images = footer.question_images;
    let (enter, submit) = session_prompt_bar_with_action(ui, root, footer, label, blocked, |ui| {
        entry.show_images(ui, app, pending);
        let schema = fields.get(tab);
        let key = schema.and_then(|schema| schema["key"].as_str()).unwrap_or_default();
        let value = entry.values.get(key).unwrap_or(&Value::Null);
        let mut own = false;
        let (mut text, edit_blocked) = match schema {
            Some(schema) if single_choice_options(schema).is_some() => {
                let options = single_choice_options(schema).unwrap();
                let custom = schema["custom"] == true;
                let (selected, custom_selected) = single_choice_selection(options, custom, value, &entry.custom_answers, key);
                own = custom_selected;
                (single_choice_text(options, value, selected, own), single_choice_edit_blocker(custom, selected, own))
            }
            Some(schema) if schema["type"] == "multiselect" => {
                let custom = entry.custom_answers.get(key).filter(|draft| draft.selected);
                own = custom.is_some();
                (custom.map_or_else(|| session_field_preview(schema, value), |draft| draft.text.clone()),
                    (!own).then_some(crate::tr!("Wähle eine Antwort aus den Optionen.")))
            }
            Some(_) => (value.as_str().unwrap_or_default().to_owned(), None),
            None => (String::new(), Some(crate::tr!("Prüfe deine Antworten in der Übersicht."))),
        };
        // Keep answer cursor, undo history and IME state separate from the normal prompt.
        if offer_images && pending.or(edit_blocked).is_none() && app.online {
            entry.save_draft(app);
            app.question_attachment_target = Some((root, question.id));
        }
        let (input, enter) = ui.push_id(("question-answer", question.id, key), |ui| {
            design::answer_prompt(ui, &mut text, 3, pending.or(edit_blocked))
        }).inner;
        #[cfg(test)]
        ui.data_mut(|d| {
            d.insert_temp(egui::Id::new(("test-session-radio-editor", root)), input.rect);
            d.insert_temp(egui::Id::new(("test-session-radio-editor-enabled", root)), input.enabled());
        });
        if let Some(schema) = schema.filter(|_| input.changed()) {
            let value = entry.values.get_mut(key).unwrap();
            if own && schema["type"] == "multiselect" {
                let custom = entry.custom_answers.get_mut(key).unwrap();
                custom.text = text;
            } else if own {
                save_custom_choice(value, &mut entry.custom_answers, key, text);
            } else {
                *value = if text.trim().is_empty() { Value::Null } else { json!(text) };
            }
            entry.save_draft(app);
            ui.ctx().request_repaint();
        }
        enter
    });
    if footer.pick_attachments { entry.pick_images(app); }
    if submit.clicked() && multi && !review {
        ui.data_mut(|d| d.insert_temp(tab_id, fields.len()));
        ui.ctx().request_repaint();
    } else if (submit.clicked() || (!multi && enter && pending.is_none() && app.online && app.dialog.is_none())) && !invalid(&entry) {
        let effective_values = fields.iter().map(|schema| (schema["key"].as_str().unwrap().to_owned(), session_field_value(&entry, schema)))
            .collect::<BTreeMap<_, _>>();
        entry.save_draft(app);
        entry.values = effective_values;
        match entry.payload() {
            Ok(body) => {
                entry.send(app, body);
            }
            Err(error) => app.project_notice(crate::app::ToastKind::Error, None, error),
        }
    }
}

/// Edit an open question in the session transcript without a modal or another scroll area.
pub(crate) fn inline_question_answer(ui: &mut egui::Ui, app: &mut App, question: &Question) {
    let mut entry = QuestionAnswer::new(question.clone());
    entry.restore_draft(app);
    let pending = entry.pending_request(app);
    let error_id = ui.make_persistent_id(("inline-question-validation", question.update_seq.0));
    let tab_id = ui.make_persistent_id("question-tab");
    let permission = question.external.kind == QuestionKind::Permission;
    let fields = question.external.payload["fields"].as_array();
    if !permission && fields.is_none_or(Vec::is_empty) {
        ui.label(crate::tr!("Dieses Frageformat kann hier nicht beantwortet werden."));
        return;
    }

    let (previous_values, previous_custom, previous_decision) =
        (entry.values.clone(), entry.custom_answers.clone(), entry.decision.clone());
    let mut submit_from_editor = false;
    let visible: Vec<_> = fields.into_iter().flatten()
        .filter(|schema| schema["hidden"] != true && field_enabled(schema, &entry.values))
        .collect();
    let mut selected = ui.data(|data| data.get_temp::<String>(tab_id))
        .and_then(|key| visible.iter().position(|field| field["key"] == key))
        .unwrap_or(0);
    if !permission && visible.len() > 1 {
        let width = (ui.available_width() / visible.len() as f32 - ui.spacing().item_spacing.x)
            .clamp(96.0, 180.0);
        ui.horizontal_wrapped(|ui| {
            for (index, schema) in visible.iter().enumerate() {
                let title = schema["title"].as_str().or(schema["key"].as_str()).unwrap_or(crate::tr!("Frage"));
                let response = design::tab(ui, title, selected == index, width, false).0;
                #[cfg(test)]
                ui.data_mut(|data| data.insert_temp(egui::Id::new(("test-inline-question-tab", question.id, index)), response.rect));
                if response.clicked() {
                    selected = index;
                    if let Some(key) = schema["key"].as_str() {
                        ui.data_mut(|data| data.insert_temp(tab_id, key.to_owned()));
                    }
                }
            }
        });
    }
    design::action_scope(ui, design::pending(pending.is_some()), |ui| {
        if permission {
            permission_options(ui, &mut entry.decision);
        } else if let Some(schema) = visible.get(selected) {
            if let Some(key) = schema["key"].as_str() {
                if visible.len() > 1 {
                    ui.add_space(design::QUESTION_SECTION_GAP);
                }
                submit_from_editor = ui.push_id(key, |ui| question_field(
                    ui, schema, entry.values.entry(key.to_owned()).or_insert(Value::Null),
                    &mut entry.custom_answers, key,
                )).inner;
            }
        }
    });
    if previous_values != entry.values || previous_custom != entry.custom_answers || previous_decision != entry.decision {
        entry.save_draft(app);
        ui.data_mut(|data| data.remove::<String>(error_id));
    }

    let missing_choice = !permission && visible.iter().any(|schema| {
        (visible.len() == 1 || schema["required"] == true)
            && single_choice_options(schema).is_some()
            && schema["key"].as_str().is_some_and(|key| {
                entry.values.get(key).is_none_or(Value::is_null)
            })
    });
    ui.add_space(design::QUESTION_SECTION_GAP);
    entry.show_images(ui, app, design::pending(pending.is_some()));
    let button_padding = 8.0;
    let row_height = ui.spacing().interact_size.y + 2.0 * button_padding;
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), row_height), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let blocked = design::offline(app.online).or(design::pending(pending.is_some()))
            .or(missing_choice.then_some(crate::tr!("Wähle zuerst eine Antwort aus.")));
        let label = if visible.len() > 1 { crate::tr!("Alle Antworten abschicken") } else { crate::tr!("Antwort abgeben") };
        // The transcript uses zero vertical button padding for compact rows.
        ui.spacing_mut().button_padding.y = button_padding;
        let submit = design::accent_button(
            ui, egui::Button::new(label),
            blocked, BLUE.gamma_multiply(0.7),
        );
        if entry.offer_images(app) && design::icon_button(ui, egui_phosphor::regular::PAPERCLIP,
            crate::tr!("Bilder hinzufügen"), design::offline(app.online).or(design::pending(pending.is_some()))).clicked() {
            entry.pick_images(app);
        }
        #[cfg(test)]
        ui.data_mut(|data| {
            data.insert_temp(egui::Id::new(("test-inline-question-submit", question.id)), submit.rect);
            data.insert_temp(egui::Id::new(("test-inline-question-submit-enabled", question.id)), submit.enabled());
        });
        if submit.clicked() || (submit.enabled() && visible.len() <= 1 && submit_from_editor) {
            match entry.payload() {
                Ok(body) => {
                    entry.save_draft(app);
                    entry.send(app, body);
                    ui.data_mut(|data| data.remove::<String>(error_id));
                }
                Err(error) => ui.data_mut(|data| {
                    if let Some(key) = visible.iter().find_map(|schema| {
                        let key = schema["key"].as_str()?;
                        let value = entry.values.get(key).unwrap_or(&Value::Null);
                        ((!value.is_null() || schema["required"] == true)
                            && validate_field(schema, value).is_err()).then_some(key)
                    }) {
                        data.insert_temp(tab_id, key.to_owned());
                    }
                    data.insert_temp(error_id, error);
                }),
            }
        }
        if pending.is_some_and(|id| app.in_flight.contains(&id)) {
            ui.label(crate::tr!("Wird übertragen …"));
            ui.spinner();
        }
    });
    if let Some(error) = ui.data(|data| data.get_temp::<String>(error_id)) {
        ui.add(egui::Label::new(egui::RichText::new(error).color(RED)).wrap());
    }
}

impl FormDialog {
    fn is_project_create(&self) -> bool {
        self.method == "POST" && self.path == "/v1/projects"
    }

    fn show_project_create(&mut self, ui: &mut egui::Ui, app: &mut App, height: f32) -> bool {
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
        let failure = self.request.and_then(|id| app.responses.get(&id))
            .and_then(|result| result.as_ref().err()).filter(|failure| !failure.uncertain)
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
                let correct = failure.is_some() && ui.button(crate::tr!("Eingaben korrigieren")).clicked();
                return (false, false, correct);
            }
            let blocked = design::offline(app.online).or(invalid)
                .or(design::picking(self.logo_picker.busy() || self.folder_picker.is_some()));
            let forward = design::accent_button(ui, egui::Button::new(if importing {
                crate::tr!("Projekt importieren")
            } else if second {
                crate::tr!("Projekt anlegen")
            } else { crate::tr!("Weiter") }), blocked, BLUE.gamma_multiply(0.7));
            let back = Some(ui.button(crate::tr!("Zurück")));
            #[cfg(test)]
            ui.ctx().data_mut(|data| {
                data.insert_temp(egui::Id::new("test-project-create-forward"), (forward.rect, forward.enabled()));
                data.insert_temp(egui::Id::new("test-project-create-back"), back.as_ref().map(|back| back.rect));
            });
            (forward.clicked(), back.is_some_and(|back| back.clicked()), false)
        });
        if correct {
            self.request = None;
            self.error = None;
            self.body["request_id"] = json!(RequestId::new());
        }
        if back {
            if second { self.body["_create_step"] = json!(0); }
            else { self.body["_create_kind"] = Value::Null; }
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
                        let validated = if importing { validate_import_path(path) }
                            else { validate_new_copy_path(path).map(|()| path.to_owned()) };
                        match validated {
                            Ok(path) => Some(path),
                            Err(error) => { self.error = Some(error); return false; }
                        }
                    } else { None };
                    self.request = Some(app.create_project(if importing { crate::tr!("Projekt importieren") } else { &self.title },
                        body, local_path, importing));
                }
            }
        }
        false
    }

    fn show_project_create_choice(&mut self, ui: &mut egui::Ui, app: &App, height: f32) -> bool {
        egui::ScrollArea::vertical().id_salt((self.id, "project-kind"))
            .max_height(height).min_scrolled_height(0.0).auto_shrink([false, true]).show(ui, |ui| {
                let blocked = design::offline(app.online).or(design::picking(self.folder_picker.is_some()));
                let unsupported = app.snapshot.as_deref().is_none_or(|snapshot|
                    !server_supports(snapshot, project_sync::TARGETS_CAPABILITY));
                let gap = 16.0;
                let side = ((ui.available_width() - gap) / 2.0).max(0.0);
                let (new, import) = ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    let new = design::choice_tile(ui, side, egui_phosphor::regular::PLUS,
                        crate::tr!("Neues Projekt"), blocked);
                    let import = design::choice_tile(ui, side, egui_phosphor::regular::FOLDER_SIMPLE,
                        crate::tr!("Lokalen Ordner importieren"), blocked.or(unsupported
                            .then_some(crate::tr!("Factory-Server für GUI-eigene lokale Kopien aktualisieren."))));
                    (new, import)
                }).inner;
                #[cfg(test)]
                ui.ctx().data_mut(|data| {
                    data.insert_temp(egui::Id::new("test-project-kind-new"), new.rect);
                    data.insert_temp(egui::Id::new("test-project-kind-import"), (import.rect, import.enabled()));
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
                    ui.horizontal(|ui| { ui.spinner(); ui.label(crate::tr!("Ordnerauswahl geöffnet …")); });
                }
                if let Some(error) = &self.error { ui.colored_label(RED, error); }
            });
        false
    }

    fn open_project_folder_picker(&mut self, context: &egui::Context) {
        let (send, receive) = std::sync::mpsc::channel();
        self.folder_picker = Some(receive);
        #[cfg(not(test))]
        {
            let context = context.clone();
            crate::native_dialog::spawn(move || {
                let path = rfd::FileDialog::new().pick_folder()
                    .and_then(|path| path.into_os_string().into_string().ok());
                let _ = send.send(path);
                context.request_repaint();
            });
        }
        #[cfg(test)]
        let _ = (send, context);
    }

    fn poll_project_import_folder(&mut self, context: &egui::Context) {
        if self.body["_create_kind"] != "import_pick" { return; }
        let selection = self.folder_picker.as_ref().map(|picker| picker.try_recv());
        match selection {
            Some(Ok(Some(path))) => {
                match validate_import_path(&path) {
                    Ok(path) => {
                        if self.body["name"].as_str().is_none_or(|name| name.trim().is_empty()) {
                            self.body["name"] = json!(std::path::Path::new(&path).file_name()
                                .map(|name| name.to_string_lossy().to_string()).unwrap_or_default());
                        }
                        self.body["_create_copy_path"] = json!(path);
                        self.body["_create_kind"] = json!("import");
                        self.body["_create_step"] = json!(0);
                        self.body["_create_copy"] = json!(true);
                        self.error = None;
                    }
                    Err(error) => { self.error = Some(error); self.body["_create_kind"] = Value::Null; }
                }
                self.folder_picker = None;
            }
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(Duration::from_millis(100));
            }
            _ => {
                self.folder_picker = None;
                self.body["_create_kind"] = if self.body["_create_copy_path"].as_str().is_some_and(|path| !path.is_empty()) {
                    json!("import")
                } else { Value::Null };
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn complete_project_import_picker(&mut self, path: Option<String>) {
        let (send, receive) = std::sync::mpsc::channel();
        send.send(path).unwrap();
        self.folder_picker = Some(receive);
    }

    fn project_create_copy_path(&mut self, ui: &mut egui::Ui) {
        if let Some(picker) = &self.folder_picker {
            match picker.try_recv() {
                Ok(path) => {
                    if let Some(path) = path {
                        self.body["_create_copy_path"] = json!(path);
                        self.error = None;
                    }
                    self.folder_picker = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ui.ctx().request_repaint_after(Duration::from_millis(100)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.folder_picker = None,
            }
        }
        let mut path = self.body["_create_copy_path"].as_str().unwrap_or("").to_owned();
        design::settings_field(ui, crate::tr!("Lokaler Pfad"), |ui| {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - design::ICON_BUTTON_SIZE
                    - ui.spacing().item_spacing.x - design::INPUT_MARGIN.sum().x).max(1.0);
                let input = ui.add(design::singleline(&mut path)
                    .hint_text(design::input_hint(crate::tr!("/pfad/zur/lokalen-kopie"))).desired_width(width));
                if input.changed() { self.error = None; }
                if design::icon_button(ui, egui_phosphor::regular::FOLDER_OPEN,
                    crate::tr!("Ordner für lokale Kopie auswählen"), design::picking(self.folder_picker.is_some())).clicked() {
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
            self.body.as_object().is_some_and(|body| body.iter().any(|(key, value)| {
                !matches!(key.as_str(), "request_id" | "expected_revision") && baseline.get(key) != Some(value)
            }))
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
            if self.body["name"].as_str().is_none_or(|name| name.trim().is_empty()) {
                return Err(crate::tr!("Bitte einen Projektnamen eingeben.").into());
            }
            self.project_request(app)
        } else {
            Ok(self.body.clone())
        }
    }

    fn personal_path_payload(&self, app: &App) -> Result<Value, String> {
        let mut body = self.body.clone();
        let path = body["path"].as_str().unwrap_or_default().trim();
        if path.is_empty() { return Ok(body); }
        let state = self.path.strip_prefix("/v1/projects/").and_then(|tail| tail.strip_suffix("/mirror"))
            .and_then(|id| id.parse::<ProjectId>().ok())
            .and_then(|id| crate::project_sync_view::state(app, id));
        let verified = state.filter(|s| s.conflict.is_empty()).and_then(|s| s.head.as_deref())
            .and_then(|head| crate::personal_checkout::checked_copy(path, head).ok())
            .and_then(|path| path.into_os_string().into_string().ok())
            .ok_or_else(|| crate::tr!("Arbeitskopie nicht verfügbar. Pfad und bestätigten Git-Stand prüfen.").to_owned())?;
        body["path"] = json!(verified);
        Ok(body)
    }

    pub(crate) fn saves_project_settings(&self) -> bool {
        self.is_project_update()
            || self.path.starts_with("/v1/projects/") && ["/session-limit", "/supervisor", "/token-budget", "/mirror"]
                .iter().any(|suffix| self.path.ends_with(suffix))
    }
    pub(crate) fn is_project_update(&self) -> bool {
        is_project_update(&self.method, &self.path)
    }

    pub(crate) fn matches_body(&self, other: &Value) -> bool {
        same_form_body(&self.method, &self.path, &self.body, other)
    }

    fn is_project_editor(&self) -> bool {
        (self.method == "POST" && self.path == "/v1/projects") || self.is_project_update()
    }

    fn is_project_delete(&self) -> bool {
        self.method == "DELETE" && self.body.get("confirm_name").is_some()
    }

    pub(crate) fn deleting_project(&self) -> Option<ProjectId> {
        self.is_project_delete().then(|| self.path.strip_prefix("/v1/projects/")?.parse().ok()).flatten()
    }

    fn show_delete_footer(&mut self, ui: &mut egui::Ui, app: &mut App) {
        let active = self.project_delete_blockers(app);
        let confirmed = self.path.strip_prefix("/v1/projects/")
            .and_then(|id| id.parse::<ProjectId>().ok())
            .and_then(|id| app.snapshot.as_ref()?.projects.iter().find(|project| project.id == id))
            .is_some_and(|project| self.body["confirm_name"].as_str() == Some(project.name.as_str()));
        let button = design::dialog_footer(ui, |ui| {
            let button = design::accent_button(ui, egui::Button::new(crate::tr!("Projekt löschen")),
                design::offline(app.online).or(design::pending(self.request.is_some()))
                    .or((!active.is_empty()).then_some(crate::tr!("Das Projekt hat laufende oder eingereihte Aufträge.")))
                    .or((!confirmed).then_some(crate::tr!("Gib zur Bestätigung den vollständigen Projektnamen ein."))), RED.gamma_multiply(0.7));
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new("test-project-delete-confirm"), button.rect);
                d.insert_temp(egui::Id::new("test-project-delete-right"), ui.max_rect().right());
            });
            if let Some(id) = self.request {
                if app.in_flight.contains(&id) {
                    ui.spinner();
                } else {
                    ui.label(crate::tr!("Die App gleicht die Zustellung automatisch ab."));
                }
            }
            button
        });
        #[cfg(test)]
        ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-project-delete-button"), (button.rect, button.enabled())));
        if button.clicked() {
            self.request = Some(app.write(&self.title, &self.method, self.path.clone(), self.body.clone()));
        }
    }

    fn project_delete_blockers(&self, app: &App) -> Vec<(String, Target)> {
        let Some(project) = self.deleting_project() else { return vec![]; };
        let Some(snapshot) = &app.snapshot else { return vec![]; };
        let mut blockers = Vec::new();
        for command in snapshot.commands.iter().filter(|c| matches!(c.state, CommandState::Pending | CommandState::Accepted)
            && command_project(snapshot, c) == Some(project)) {
            let ticket = snapshot.tickets.iter().find(|t| t.execution_command == Some(command.id));
            let label = ticket.map_or_else(|| command.id.to_string(), |t| if t.key.is_empty() { t.title.clone() } else { t.key.clone() });
            blockers.push((label, ticket.map_or(Target::RunDetails(command.id), |t| Target::Task(project, t.id))));
        }
        for reset in &snapshot.draft_resets {
            if let Some(ticket) = snapshot.tickets.iter().find(|t| t.id == reset.ticket_id && t.project_id == project) {
                blockers.push((ticket.key.clone(), Target::Task(project, ticket.id)));
            }
        }
        if let Some(releases) = app.releases.overviews.get(&project) {
            blockers.extend(releases.history.iter().filter(|run| run.status == releases::Status::Running)
                .map(|run| (run.script.clone(), Target::Release(project, run.id))));
        }
        blockers
    }

    fn project_fields(&mut self, ui: &mut egui::Ui, app: &mut App) -> Option<&'static str> {
        let editing = self.method == "PATCH";
        let mut name = self.body["name"].as_str().unwrap_or("").to_owned();
        let mut key = self.body["key"].as_str().unwrap_or("").to_owned();
        let mut changed = false;
        let name_field = design::settings_field(ui, "Name", |ui| {
            ui.add(design::singleline(&mut name).desired_width(f32::INFINITY))
        });
        changed |= name_field.changed();
        let key_field = design::settings_field(ui, crate::tr!("Projektkürzel"), |ui| ui.add(
            design::singleline(&mut key)
                .hint_text(design::input_hint(if editing { crate::tr!("z. B. WOAI") } else { crate::tr!("Leer lassen für ein automatisches Kürzel") }))
                .desired_width(f32::INFINITY),
        ));
        changed |= key_field.changed();
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(
            egui::Id::new("test-project-basic-field-rects"),
            [name_field.rect, key_field.rect],
        ));
        if editing { ui.colored_label(MUTED, crate::tr!("Das Repository wird von der Factory verwaltet.")); }
        if let Some(error) = self.logo_picker.show(ui, &mut self.body, editing, design::pending(self.request.is_some())) {
            app.notice_error(error);
        }
        if changed {
            self.error = None;
            self.body["name"] = json!(name);
            self.body["key"] = json!(key);
        }
        design::picking(self.logo_picker.busy())
            .or(name.trim().is_empty().then_some(crate::tr!("Gib einen Namen ein.")))
    }

    fn project_mirror_fields(&mut self, ui: &mut egui::Ui, app: &App) -> bool {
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
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
                }
                Err(TryRecvError::Disconnected) => self.folder_picker = None,
            }
        }
        let project = self.path.strip_prefix("/v1/projects/")
            .and_then(|tail| tail.strip_suffix("/mirror"))
            .and_then(|id| id.parse::<ProjectId>().ok())
            .and_then(|id| app.snapshot.as_ref()?.projects.iter().find(|project| project.id == id));
        if project.is_none_or(|project| project.repository != "factory:managed") {
            ui.label(crate::tr!("Lokale Spiegelkopien sind nur für Factory-verwaltete Projekte verfügbar."));
            return false;
        }
        let runners: Vec<_> = app.local_runners.iter()
            .filter(|runner| runner.visible(&app.server)).collect();
        if runners.is_empty() {
            ui.label(crate::tr!("Auf diesem Desktop ist kein lokaler Runner eingerichtet."));
            return false;
        }
        let mut runner = serde_json::from_value::<RunnerId>(self.body["runner_id"].clone())
            .ok().filter(|id| runners.iter().any(|candidate| candidate.id == *id))
            .unwrap_or(runners[0].id);
        let previous = runner;
        design::settings_field(ui, crate::tr!("Lokaler Runner"), |ui| {
            let selected = runners.iter().find(|candidate| candidate.id == runner)
                .map_or_else(|| crate::tr!("Runner nicht verfügbar").into(), |candidate| candidate.name.clone());
            let selector = egui::ComboBox::from_id_salt("project-mirror-runner")
                .selected_text(selected).width(ui.available_width()).show_ui(ui, |ui| {
                    for candidate in &runners {
                        if design::navigation_row(ui, &candidate.name, candidate.id == runner, None).clicked() {
                            runner = candidate.id;
                            ui.close();
                        }
                    }
                });
            design::action_tooltip(ui, selector.response, None);
        });
        if runner != previous {
            self.body["runner_id"] = json!(runner);
            self.body["path"] = json!(project.and_then(|project| project.mirrors.get(&runner))
                .map_or("", |mirror| mirror.path.as_str()));
        }
        let mut path = self.body["path"].as_str().unwrap_or("").to_owned();
        design::settings_field(ui, crate::tr!("Lokaler Testordner"), |ui| {
            ui.add_enabled_ui(self.folder_picker.is_none(), |ui| {
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - design::ICON_BUTTON_SIZE
                        - ui.spacing().item_spacing.x - design::INPUT_MARGIN.sum().x).max(1.0);
                    let field = ui.add(design::singleline(&mut path)
                        .hint_text(design::input_hint(crate::tr!("/pfad/zur/testkopie")))
                        .desired_width(width));
                    let folder = design::icon_button(
                        ui, egui_phosphor::regular::FOLDER_OPEN,
                        crate::tr!("Testordner auswählen"), design::pending(self.request.is_some()).or(design::picking(self.folder_picker.is_some())),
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
                            let _ = send.send(picker.pick_folder()
                                .and_then(|path| path.into_os_string().into_string().ok()));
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
        ui.colored_label(MUTED, crate::tr!("Die Arbeitskopie selbst verschieben; hier nur den neuen Pfad registrieren."));
        self.folder_picker.is_none()
    }

    fn project_request(&self, app: &App) -> Result<Value, String> {
        let mut body = self.body.clone();
        body.as_object_mut().unwrap().remove("runner_mapping");
        let name = body["name"].as_str().unwrap_or("").trim().to_owned();
        if name.is_empty() { return Err(crate::tr!("Bitte einen Projektnamen eingeben.").into()); }
        let key = body["key"].as_str().unwrap_or("").trim().to_ascii_uppercase();
        body.as_object_mut().unwrap().remove("_repository_kind");
        for key in ["_create_kind", "_create_step", "_create_copy", "_create_copy_path"] {
            body.as_object_mut().unwrap().remove(key);
        }
        let existing = self.path.strip_prefix("/v1/projects/")
            .and_then(|id| id.parse::<ProjectId>().ok())
            .and_then(|id| app.snapshot.as_ref()?.projects.iter().find(|project| project.id == id));
        if self.is_project_update() {
            body.as_object_mut().unwrap().remove("runner_mapping");
        }
        body["name"] = json!(name);
        if !key.is_empty()
            && (key.len() > 10 || !key.starts_with(|c: char| c.is_ascii_uppercase())
                || !key.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()))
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
        if self.is_project_create() { return self.show_project_create(ui, app, height); }
        self.show_form(ui, app, height, None, false)
    }

    pub(crate) fn show_in_settings(&mut self, ui: &mut egui::Ui, app: &mut App, bottom: f32, height: f32) -> bool {
        if self.settings_baseline.is_some() {
            self.show_form(ui, app, height, Some(bottom), true);
            return false;
        }
        let saves_settings = self.is_project_update() || self.path == "/v1/projects/setup"
            || self.path.starts_with("/v1/projects/") && ["/profile", "/scheduler", "/session-limit", "/supervisor", "/token-budget", "/mirror"]
                .iter().any(|suffix| self.path.ends_with(suffix));
        self.show_form(ui, app, height, saves_settings.then_some(bottom), false)
    }

    fn restore_pending(&mut self, app: &App) {
        if self.request.is_none() {
            if let Some(pending) = app.settings.pending.iter().find(|r| {
                r.server == app.server
                    && r.path == self.path
                    && r.method == self.method
                    && self.matches_body(&r.body)
            }) {
                self.request = Some(pending.id);
                if self.is_project_editor() {
                    for key in ["request_id", "expected_revision", "name", "key", "repository", "runner_mapping", "logo"] {
                        if let Some(value) = pending.body.get(key).filter(|value| key == "logo" || !value.is_null()) {
                            self.body[key] = value.clone();
                        }
                    }
                    if self.is_project_create() {
                        self.body["_create_kind"] = json!(if pending.import_existing { "import" } else { "new" });
                        self.body["_create_step"] = json!(if pending.import_existing { 0 } else { 1 });
                        self.body["_create_copy"] = json!(pending.local_copy_path.is_some());
                        self.body["_create_copy_path"] = json!(pending.local_copy_path.as_deref().unwrap_or(""));
                    }
                } else {
                    self.body = pending.body.clone();
                }
            }
        }
    }

    fn intent_confirmation(&self) -> Option<(&'static str, egui::Color32, &'static str)> {
        if crate::project_sync_view::local_target_removal(&self.method, &self.path).is_some() {
            return Some((crate::tr!("Entfernen"), RED, "test-local-target-remove-confirm"));
        }
        if self.direct_archive_target().is_some() {
            return Some((crate::tr!("Archivieren"),BLUE,"test-direct-archive-confirm"));
        }
        if self.method == "DELETE" && self.path.starts_with("/v1/directs/") {
            return Some((crate::tr!("Löschen"),RED,"test-direct-delete-confirm"));
        }
        if self.method == "PATCH" && self.path.starts_with("/v1/tickets/") {
            if self.body["status"] == "cancelled" {
                return Some((crate::tr!("Intent abbrechen"), RED, "test-intent-cancel-confirm"));
            }
            if self.body["status"] == "done" {
                return Some((crate::tr!("Als umgesetzt bestätigen"), BLUE, "test-intent-complete-confirm"));
            }
        }
        if !self.path.starts_with("/v1/tasks/") { return None; }
        if self.method == "DELETE" {
            Some((crate::tr!("Löschen"), RED, "test-task-delete-confirm"))
        } else if self.method == "POST" && self.path.ends_with("/accept-solution") {
            Some((crate::tr!("Lösung annehmen"), BLUE, "test-inbox-solution-confirm"))
        } else if self.method == "POST" && self.path.ends_with("/return-to-draft") {
            Some((crate::tr!("Session und Worktree verwerfen"), RED, "test-inbox-draft-confirm"))
        } else if self.method == "POST" && self.path.ends_with("/action") {
            let action = serde_json::from_value::<IntentAction>(self.body["action"].clone()).ok()?;
            Some((crate::views::intent_action_label(action),
                if action == IntentAction::Merge { AMBER } else { BLUE }, "test-session-intent-action-confirm"))
        } else { None }
    }

    fn direct_archive_target(&self) -> Option<CommandId> {
        if self.method != "POST" { return None; }
        self.path.strip_prefix("/v1/directs/")?.strip_suffix("/archive")?.parse().ok()
    }

    fn intent_confirmation_loading(&self, app: &App) -> bool {
        self.intent_confirmation().is_some() && self.request.is_some_and(|id| app.in_flight.contains(&id))
    }

    fn show_form(&mut self, ui: &mut egui::Ui, app: &mut App, height: f32, settings_bottom: Option<f32>, staged: bool) -> bool {
        if !staged { self.restore_pending(app); }
        if self.method == "POST" && self.path.starts_with("/v1/devices/") && self.path.ends_with("/revoke") {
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
                let input = ui.add(egui::DragValue::new(&mut minutes)
                    .range(0.5..=1440.0)
                    .speed(0.1)
                    .max_decimals(2))
                    .on_hover_text(crate::tr!("Mindestabstand zwischen zwei Supervisor-Prüfungen."));
                if input.changed() {
                    self.body["interval_seconds"] = json!((minutes * 60.0).round() as u64);
                }
            });
        } else if self.path.starts_with("/v1/projects/") && self.path.ends_with("/session-limit") {
            let mut limit = self.body["max_sessions"].as_u64()
                .unwrap_or_else(|| u64::from(default_session_limit()));
            design::settings_field(ui, crate::tr!("Gleichzeitig arbeitende Factory-Sessions"), |ui| {
                let viewport = ui.ctx().content_rect();
                let anchor = ui.cursor().top();
                let room = (anchor - viewport.top())
                    .max(viewport.bottom() - anchor - ui.spacing().interact_size.y);
                let rows = 16.0 * (design::LIST_ROW_HEIGHT + ui.spacing().item_spacing.y);
                let limit_picker = egui::ComboBox::from_id_salt(("project-session-limit", self.id))
                    .selected_text(limit.to_string())
                    .width(ui.available_width())
                    .height(rows.min((room - 24.0).max(design::LIST_ROW_HEIGHT)))
                    .show_ui(ui, |ui| {
                        for value in 1..=16 {
                            let option = design::navigation_row(ui, &value.to_string(), limit == value, None);
                            #[cfg(test)]
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-project-limit-option", value)), option.rect));
                            if option.clicked() {
                                limit = value;
                                ui.close();
                            }
                        }
                     })
                     .response.on_hover_cursor(egui::CursorIcon::PointingHand);
                let limit_picker = design::action_tooltip(ui, limit_picker, None);
                #[cfg(test)]
                 ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-project-limit-picker"), limit_picker.rect));
                #[cfg(not(test))]
                let _ = limit_picker;
            });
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
                    .max_height(if staged { (bottom - ui.cursor().top()).max(0.0) } else { design::settings_body_height(ui, bottom) })
                    .show(ui, fields);
            } else {
                let footer_height = ui.spacing().interact_size.y.max(
                    ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y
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
            if !self.is_project_update() || app.settings.pending.iter().any(|r| r.id == id) {
            }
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
                ui.collapsing(crate::tr!("Bestätigtes Ergebnis"), |ui| json_read(ui, result));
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
                    ui.collapsing(crate::tr!("Aktuellen Serverstand mit meinem Entwurf vergleichen"), |ui| {
                        if project_editor {
                            for (label, key) in [("Name", "name"), (crate::tr!("Projektkürzel"), "key"), (crate::tr!("Lokaler Pfad"), "repository")] {
                                let value = current[key].as_str().unwrap_or("");
                                if key != "repository" || value.starts_with('/') {
                                    ui.label(format!("{label}: {value}"));
                                }
                            }
                        } else {
                            json_read(ui, &current);
                        }
                    });
                    ui.small(crate::tr!("Revision erst nach Vergleich übernehmen. Eigene Eingaben bleiben erhalten und werden nicht stillschweigend mit fremden Änderungen zusammengeführt."));
                    if ui
                        .button(crate::tr!("Serverrevision {revision} übernehmen und Entwurf erneut prüfen", revision = revision))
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
        let blocked = design::offline(app.online).or(design::pending(self.request.is_some()))
            .or(invalid);
        let submit = if let Some(bottom) = settings_bottom {
            design::settings_footer(ui, bottom, |ui|
                design::settings_save_button(ui, blocked).clicked())
        } else if self.request.is_none() {
            design::accent_button(
                ui, egui::Button::new(if project_editor && self.method == "POST" {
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
                    Err(error) => { app.notice_error(error); return false; }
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

    fn show_project_delete(&mut self, ui: &mut egui::Ui, app: &mut App) -> bool {
        if self.request.is_some_and(|id| app.responses.get(&id).is_some_and(Result::is_ok)) {
            return true;
        }
        if self.request.is_some_and(|id| app.responses.get(&id).is_some_and(|result|
            result.as_ref().is_err_and(|error| !error.uncertain)))
        {
            self.request = None;
            self.body["request_id"] = json!(RequestId::new());
        }
        ui.label(crate::i18n::label(&self.help));
        let blockers = self.project_delete_blockers(app);
        if !blockers.is_empty() {
            ui.label(crate::tr!("Das Projekt hat laufende oder eingereihte Aufträge."));
            for (name, target) in blockers {
                if ui.link(name).clicked() {
                    app.navigate(target);
                    return true;
                }
            }
        }
        let project = app.snapshot.as_ref().and_then(|snapshot|
            snapshot.projects.iter().find(|project| self.path == format!("/v1/projects/{}", project.id)));
        // Revisions are concurrency guards, not user input. A rejected request
        // keeps the confirmation draft and requires another explicit click.
        if self.request.is_none() {
            if let Some(project) = project {
                self.body["expected_revision"] = json!(project.revision);
            }
        }
        let mut name = self.body["confirm_name"].as_str().unwrap_or("").to_owned();
        design::settings_field(ui, crate::tr!("Projektname zur Bestätigung"), |ui| {
            let input = ui.add_enabled(self.request.is_none(), design::singleline(&mut name).desired_width(f32::INFINITY));
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-project-delete-name"), input.rect));
            #[cfg(not(test))]
            let _ = input;
        });
        self.body["confirm_name"] = json!(name);
        false
    }

    fn show_intent_confirmation(&mut self, ui: &mut egui::Ui, app: &mut App, action: &str, color: egui::Color32, _test_id: &str) -> bool {
        // Do not silently retarget the confirmation if the Intent changed.
        let direct_delete = self.method == "DELETE" && self.path.starts_with("/v1/directs/");
        let rejected = self.request.is_some_and(|id| app.responses.get(&id)
            .is_some_and(|r| r.as_ref().is_err_and(|error| !error.uncertain)));
        let local_target = crate::project_sync_view::local_target_removal(&self.method, &self.path).is_some();
        if rejected && (direct_delete || local_target || self.direct_archive_target().is_some()) {
            // A definite rejection is not an in-flight write. Keep the dialog
            // usable; a deliberate retry needs a fresh idempotency key.
            self.request = None;
            self.body["request_id"] = json!(RequestId::new());
        }
        let capability = if local_target { Some(project_sync::REMOVE_TARGET_CAPABILITY) }
            else if self.path.ends_with("/action") { Some(INTENT_ACTION_CAPABILITY) }
            else if self.method != "DELETE" { None }
            else if direct_delete { Some(factory_protocol::directs::DELETE_CAPABILITY) }
            else if self.path.ends_with("/intent") { Some(DELETE_TASK_CAPABILITY) }
            else if self.path.ends_with("/inactive") { Some(DELETE_INACTIVE_TASK_CAPABILITY) }
            else { Some(DELETE_FAILED_TASK_CAPABILITY) };
        let incompatible = capability.is_some_and(|cap| app.snapshot.as_deref()
            .is_some_and(|s| !server_supports(s, cap)));
        let state_blocked = self.path.ends_with("/action").then(|| {
            let target = (|| {
                let request = serde_json::from_value::<RunIntentAction>(self.body.clone()).ok()?;
                let id = self.path.split('/').nth(3)?.parse::<TicketId>().ok()?;
                let snapshot = app.snapshot.as_deref()?;
                let ticket = snapshot.tickets.iter().find(|t| t.id == id)?;
                Some((snapshot, ticket, request.action))
            })();
            match target {
                Some((snapshot, ticket, action)) => crate::views::intent_action_blocker(snapshot, ticket, action),
                None => Some(crate::tr!("Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt.")),
            }
        }).flatten().or_else(|| {
            let archive = self.direct_archive_target();
            let id = if direct_delete { self.path.strip_prefix("/v1/directs/")?.parse().ok()? } else { archive? };
            let snapshot = app.snapshot.as_deref()?;
            match snapshot.directs.iter().find(|direct| direct.id == id) {
                Some(direct) if archive.is_some() => crate::directs::archive_blocker(app, snapshot, direct),
                Some(direct) => crate::directs::delete_blocker(app, snapshot, direct),
                None => Some(crate::tr!("Dieser Chat ist nicht mehr verfügbar.")),
            }
        });
        design::dialog_footer(ui, |ui| {
            let draft_changed = self.draft_delete.is_some_and(|id| app.snapshot.as_deref().is_none_or(|s|
                !s.tickets.iter().any(|t| t.id == id && t.status == TicketState::Draft)));
            let blocked = design::offline(app.online).or(design::incompatible(incompatible))
                .or(design::pending(self.request.is_some())).or(state_blocked).or(draft_changed.then(||
                    crate::tr!("Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt.")));
            let confirm = design::accent_button(ui, egui::Button::new(action), blocked, color.gamma_multiply(0.7));
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(_test_id), confirm.rect));
            if confirm.clicked() {
                self.request = Some(app.write(&self.title, &self.method, self.path.clone(), self.body.clone()));
            }
            let close = ui.button(crate::tr!("Abbrechen")).clicked();
            if let Some(id) = self.request.filter(|_| !rejected) {
                if !app.in_flight.contains(&id) {
                    ui.label(crate::tr!("Die App gleicht die Zustellung automatisch ab."));
                }
            }
            close
        })
    }

    fn show_device_revoke(&mut self, ui: &mut egui::Ui, app: &mut App) -> bool {
        if self.request.is_some_and(|id| app.responses.get(&id).is_some_and(Result::is_ok)) { return true; }
        if self.request.is_some_and(|id| app.responses.get(&id).is_some_and(|r|
            r.as_ref().is_err_and(|error| !error.uncertain))) { self.request = None; }
        ui.label(crate::i18n::label(&self.help));
        ui.add_space(12.0);
        let mut close = false;
        ui.horizontal(|ui| {
            let confirm = design::accent_button(ui, egui::Button::new(crate::tr!("Zugang widerrufen")),
                design::offline(app.online).or(design::pending(self.request.is_some())), RED.gamma_multiply(0.7));
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-device-revoke-confirm"), confirm.rect));
            if confirm.clicked() {
                self.request = Some(app.write(crate::tr!("Gerätezugang widerrufen"), "POST", self.path.clone(), Value::Null));
            }
            if ui.button(if self.request.is_some() { crate::tr!("Zurück") } else { crate::tr!("Abbrechen") }).clicked() { close = true; }
            if self.request.is_some() {
                ui.label(crate::tr!("Widerruf ausstehend"));
            }
        });
        close
    }
}

pub(crate) fn is_project_update(method: &str, path: &str) -> bool {
    method == "PATCH" && path.strip_prefix("/v1/projects/")
        .is_some_and(|id| id.parse::<ProjectId>().is_ok())
}

fn validate_new_copy_path(path: &str) -> Result<(), String> {
    if path.len() > 2048 || path.chars().any(char::is_control) {
        return Err(crate::tr!("Der lokale Pfad ist zu lang oder enthält ungültige Zeichen.").into());
    }
    let path = std::path::Path::new(path);
    if !path.is_absolute() {
        return Err(crate::tr!("Bitte einen absoluten lokalen Pfad angeben.").into());
    }
    if path.exists() {
        if !path.is_dir() {
            return Err(crate::tr!("Der lokale Pfad muss ein Ordner sein.").into());
        }
        let mut entries = std::fs::read_dir(path).map_err(|error| error.to_string())?;
        if entries.next().is_some() {
            return Err(crate::tr!("Wähle für das neue Projekt einen leeren Ordner. Vorhandene Dateien bleiben unverändert.").into());
        }
    }
    Ok(())
}

fn validate_import_path(path: &str) -> Result<String, String> {
    if path.len() > 2048 || path.chars().any(char::is_control) || !std::path::Path::new(path).is_absolute() {
        return Err(crate::tr!("Bitte einen absoluten lokalen Pfad angeben.").into());
    }
    let path = std::path::Path::new(path).canonicalize().map_err(|error| error.to_string())?;
    if !path.is_dir() { return Err(crate::tr!("Der lokale Pfad muss ein Ordner sein.").into()); }
    std::fs::read_dir(&path).map_err(|error| error.to_string())?;
    path.into_os_string().into_string().map_err(|_| crate::tr!("Ungültiger lokaler Pfad.").into())
}

pub(crate) fn same_form_body(method: &str, path: &str, first: &Value, second: &Value) -> bool {
    if method == "PATCH" && path.starts_with("/v1/tickets/") {
        return first.get("status") == second.get("status") && first.get("expected_revision") == second.get("expected_revision");
    }
    if method == "POST" && path.starts_with("/v1/tasks/")
        && (path.ends_with("/accept-solution") || path.ends_with("/return-to-draft")) {
        return first.get("previous_command") == second.get("previous_command")
            && first.get("expected_revision") == second.get("expected_revision");
    }
    first.get("project_id") == second.get("project_id")
        && (!is_project_update(method, path) || first.get("name").is_some() == second.get("name").is_some())
}

/// Read only: preparing or creating a missing repository remains a runner job.
#[cfg(test)]
fn local_project_branch(path: &str) -> Result<String, String> {
    if path.len() > 2048 || path.chars().any(char::is_control) {
        return Err(crate::tr!("Der lokale Pfad ist zu lang oder enthält ungültige Zeichen.").into());
    }
    let path = std::path::Path::new(path);
    if !path.is_absolute() {
        return Err(crate::tr!("Bitte einen absoluten lokalen Pfad angeben.").into());
    }
    let metadata = match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok("main".into()),
        Ok(meta) if path.is_dir() => meta,
        _ => return Err(crate::tr!("Der lokale Pfad muss ein Ordner sein.").into()),
    };
    let mut entries = std::fs::read_dir(path)
        .map_err(|_| crate::tr!("Der lokale Ordner kann nicht gelesen werden."))?;
    if entries.next().transpose().map_err(|_| crate::tr!("Der lokale Ordner kann nicht gelesen werden."))?.is_none() {
        if !metadata.is_dir() {
            return Err(crate::tr!("Bitte den leeren Ordner direkt statt über einen Link angeben.").into());
        }
        return Ok("main".into());
    }
    if !path.join(".git").exists() {
        return Err(crate::tr!("Der Ordner ist nicht leer und enthält kein Git-Repository. Bitte einen leeren Ordner wählen.").into());
    }
    let run_git = |args: &[&str]| {
        let mut command = std::process::Command::new("git");
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                command.env_remove(key);
            }
        }
        if let Some(parent) = path.parent() {
            command.env("GIT_CEILING_DIRECTORIES", parent);
        }
        command.arg("-C").arg(path).args(args).output()
    };
    let branch = run_git(&["symbolic-ref", "--quiet", "HEAD"]).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            crate::tr!("Git wurde nicht gefunden. Bitte Git installieren und die App neu starten.")
        } else {
            crate::tr!("Git konnte nicht gestartet werden.")
        }
    })?;
    let branch = if branch.status.success() { String::from_utf8(branch.stdout).ok() } else { None };
    if let Some(branch) = branch.as_deref()
        .and_then(|branch| branch.trim_end().strip_prefix("refs/heads/"))
    {
        if !run_git(&["rev-parse", "--verify", "HEAD^{commit}"]).is_ok_and(|out| out.status.success()) {
            return Err(crate::tr!("Der ausgecheckte Branch hat keinen gültigen Commit.").into());
        }
        Ok(branch.into())
    } else {
        Err(crate::tr!("Git konnte keinen ausgecheckten Branch lesen. Bitte den Branch und den Zugriff auf das Repository prüfen.").into())
    }
}

pub fn json_read(ui: &mut egui::Ui, value: &Value) {
    let text = serde_json::to_string_pretty(value).unwrap_or_default();
    read_text(ui, &text, true);
}
pub fn read_text(ui: &mut egui::Ui, text: &str, monospace: bool) {
    let pages = text.len().div_ceil(16 * 1024).max(1);
    let id = ui.make_persistent_id(("text-page", monospace));
    let mut page = ui
        .data_mut(|d| d.get_temp::<usize>(id))
        .unwrap_or(0)
        .min(pages - 1);
    if pages > 1 {
        ui.horizontal_wrapped(|ui| {
            if design::button(ui, egui::Button::new(crate::tr!("‹ Vorheriger Textabschnitt")),
                (page == 0).then_some(crate::tr!("Der erste Abschnitt ist bereits sichtbar.")))
                .clicked()
            {
                page -= 1;
            }
            ui.label(crate::tr!("Abschnitt {} / {pages} · {} Bytes vollständig zugänglich", page + 1,
                text.len(), pages = pages));
            if design::button(ui, egui::Button::new(crate::tr!("Nächster Textabschnitt ›")),
                (page + 1 >= pages).then_some(crate::tr!("Der letzte Abschnitt ist bereits sichtbar.")))
                .clicked()
            {
                page += 1;
            }
            if ui.button(crate::tr!("Gesamten Text kopieren")).clicked() {
                ui.ctx().copy_text(text.to_string());
            }
        });
        ui.data_mut(|d| d.insert_temp(id, page));
    }
    let text = text_page(text, page);
    let label = if monospace {
        egui::RichText::new(text).monospace()
    } else {
        egui::RichText::new(text)
    };
    ui.add(egui::Label::new(label).wrap().selectable(true));
}
fn text_page(text: &str, page: usize) -> &str {
    let mut start = (page * 16 * 1024).min(text.len());
    let mut end = ((page + 1) * 16 * 1024).min(text.len());
    while !text.is_char_boundary(start) {
        start += 1;
    }
    while !text.is_char_boundary(end) {
        end += 1;
    }
    &text[start..end]
}

fn field_enabled(schema: &Value, values: &BTreeMap<String, Value>) -> bool {
    schema["when"].as_array().is_none_or(|conditions| {
        conditions.iter().all(|c| {
            let equal = c["key"].as_str().and_then(|k| values.get(k)) == c.get("value");
            match c["op"].as_str() {
                Some("eq") => equal,
                Some("neq") => !equal,
                _ => false,
            }
        })
    })
}

fn permission_options(ui: &mut egui::Ui, decision: &mut String) {
    for (value, label) in [
        ("once", crate::tr!("Einmal erlauben")),
        ("always", crate::tr!("Dauerhaft erlauben (erweiterte Freigabe)")),
        ("reject", crate::tr!("Ablehnen")),
    ] {
        if question_option(ui, decision.as_str() == value, false, label, None) {
            *decision = value.into();
        }
    }
}

fn question_option(ui: &mut egui::Ui, selected: bool, multiple: bool, label: &str, description: Option<&str>) -> bool {
    ui.add_space(design::QUESTION_OPTION_GAP);
    let width = ui.available_width();
    let row = ui.vertical(|ui| {
        ui.set_min_width(width);
        let label = egui::RichText::new(label).strong();
        let clicked = if multiple {
            let mut checked = selected;
            design::action_widget(ui, egui::Checkbox::new(&mut checked, label), None)
                .on_hover_cursor(egui::CursorIcon::PointingHand).changed()
        } else {
            design::action_widget(ui, egui::RadioButton::new(selected, label), None)
                .on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
        };
        let description_clicked = description.filter(|text| !text.trim().is_empty()).is_some_and(|text| {
            ui.add_space(design::QUESTION_OPTION_DESCRIPTION_GAP);
            let indent = ui.spacing().icon_width + ui.spacing().icon_spacing;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(indent);
                design::action_widget(ui, egui::Label::new(egui::RichText::new(text).color(MUTED)).wrap().sense(egui::Sense::click()), None)
                    .on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
            }).inner
        });
        clicked || description_clicked
    });
    #[cfg(test)]
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-question-option", label)), row.response.rect));
    row.inner
}

fn single_choice_options(schema: &Value) -> Option<&[Value]> {
    schema["options"].as_array()
        .filter(|options| schema["type"] == "string" && !options.is_empty())
        .map(Vec::as_slice)
}

fn question_option_label(option: &Value) -> &str {
    option["label"].as_str().or(option["value"].as_str()).unwrap_or(crate::tr!("Option"))
}

fn question_text_editor(ui: &mut egui::Ui, text: &mut String, blocked: Option<&'static str>) -> (bool, bool) {
    let (input, submit) = design::question_answer_editor(ui, text, blocked);
    #[cfg(test)]
    ui.ctx().data_mut(|d| {
        d.insert_temp(egui::Id::new("test-question-text-editor"), input.rect);
        d.insert_temp(egui::Id::new("test-question-text-editor-enabled"), input.enabled());
    });
    (input.changed(), submit)
}

fn single_choice_selection(
    options: &[Value], custom: bool, value: &Value,
    custom_answers: &BTreeMap<String, CustomQuestionAnswer>, key: &str,
) -> (Option<usize>, bool) {
    let selected = options.iter().position(|option| option["value"] == *value);
    let own = custom && custom_answers.get(key).map_or_else(
        || value.is_string() && selected.is_none(),
        |draft| draft.selected,
    );
    (selected, own)
}

fn single_choice_radios(
    ui: &mut egui::Ui, options: &[Value], custom: bool, value: &mut Value,
    custom_answers: &mut BTreeMap<String, CustomQuestionAnswer>, key: &str,
) -> (Option<usize>, bool) {
    let (mut selected, mut own) = single_choice_selection(options, custom, value, custom_answers, key);
    for (index, option) in options.iter().enumerate() {
        let clicked = ui.push_id(index, |ui| question_option(
            ui, !own && selected == Some(index), false, question_option_label(option),
            option["description"].as_str(),
        )).inner;
        if clicked {
            if own {
                let draft = custom_answers.entry(key.to_owned()).or_default();
                draft.selected = false;
                draft.text = value.as_str().unwrap_or_default().to_owned();
            }
            own = false;
            selected = Some(index);
            *value = option["value"].clone();
        }
    }
    if custom && ui.push_id("own", |ui| question_option(ui, own, false, crate::tr!("Eigene Antwort"), None)).inner && !own {
        own = true;
        let draft = custom_answers.entry(key.to_owned()).or_default();
        draft.selected = true;
        *value = json!(draft.text);
    }

    (selected, own)
}

fn single_choice_text(options: &[Value], value: &Value, selected: Option<usize>, own: bool) -> String {
    if own {
        value.as_str().unwrap_or_default().to_owned()
    } else {
        selected.map(|i| question_option_label(&options[i])).unwrap_or_default().to_owned()
    }
}

fn single_choice_edit_blocker(custom: bool, selected: Option<usize>, own: bool) -> Option<&'static str> {
    (!own).then_some(if !custom {
        crate::tr!("Für diese Frage sind nur vorgegebene Antworten möglich.")
    } else if selected.is_some() {
        crate::tr!("Wähle „Eigene Antwort“, um Text einzugeben.")
    } else {
        crate::tr!("Wähle zuerst eine Antwort aus.")
    })
}

fn save_custom_choice(value: &mut Value, custom_answers: &mut BTreeMap<String, CustomQuestionAnswer>, key: &str, text: String) {
    *value = json!(text);
    custom_answers.insert(key.to_owned(), CustomQuestionAnswer { selected: true, text });
}

fn single_choice_field(
    ui: &mut egui::Ui, options: &[Value], custom: bool, value: &mut Value,
    custom_answers: &mut BTreeMap<String, CustomQuestionAnswer>, key: &str,
) -> bool {
    let (selected, own) = single_choice_radios(ui, options, custom, value, custom_answers, key);
    ui.add_space(design::QUESTION_OPTION_GAP);
    let mut text = single_choice_text(options, value, selected, own);
    let (changed, submit) = question_text_editor(ui, &mut text, single_choice_edit_blocker(custom, selected, own));
    if own && changed {
        save_custom_choice(value, custom_answers, key, text);
    }
    submit
}

fn question_field_heading<'a>(ui: &mut egui::Ui, schema: &'a Value) -> &'a str {
    let title = schema["title"]
        .as_str()
        .or(schema["key"].as_str())
        .unwrap_or(crate::tr!("Feld"));
    design::question_heading(ui, &format!(
        "{title}{}",
        if schema["required"] == true { " *" } else { "" }
    ));
    if let Some(description) = schema["description"].as_str() {
        ui.add_space(design::QUESTION_HEADING_GAP);
        ui.label(description);
    }
    title
}

fn question_field(
    ui: &mut egui::Ui, schema: &Value, value: &mut Value,
    custom_answers: &mut BTreeMap<String, CustomQuestionAnswer>, key: &str,
) -> bool {
    let title = question_field_heading(ui, schema);
    if schema["type"] == "external" {
        if let Some(url) = schema["url"].as_str().filter(|u| {
            u.starts_with("https://")
                || u.starts_with("http://localhost")
                || u.starts_with("http://127.0.0.1")
        }) {
            let link = ui.hyperlink_to(crate::tr!("Externes Formular öffnen"), url);
            design::action_tooltip(ui, link, None);
        } else {
            ui.label(crate::tr!("Kein gültiger Link zum externen Formular vorhanden."));
        }
        return false;
    }
    if let Some(options) = single_choice_options(schema) {
        return single_choice_field(ui, options, schema["custom"] == true, value, custom_answers, key);
    }
    let multiple = schema["type"] == "multiselect";
    let options = schema["options"].as_array().filter(|v| !v.is_empty());
    if let Some(options) = options {
        for (index, option) in options.iter().enumerate() {
            let label = question_option_label(option);
            let description = option["description"].as_str();
            if multiple {
                let mut values = value.as_array().cloned().unwrap_or_default();
                let selected = values.contains(&option["value"]);
                if ui.push_id(index, |ui| question_option(ui, selected, true, label, description)).inner {
                    if selected {
                        values.retain(|v| v != &option["value"]);
                    } else {
                        values.push(option["value"].clone());
                    }
                    *value = Value::Array(values);
                }
            } else if ui.push_id(index, |ui| question_option(ui, *value == option["value"], false, label, description)).inner {
                *value = option["value"].clone();
            }
        }
        if schema["custom"] != true {
            return false;
        }
        ui.add_space(8.0);
        ui.label(crate::tr!("Eigene Antwort (optional)"));
    }
    match schema["type"].as_str() {
        Some("boolean") => {
            ui.horizontal(|ui| {
                if design::action_widget(ui, egui::RadioButton::new(*value == true, crate::tr!("Ja")), None).clicked() {
                    *value = json!(true);
                }
                if design::action_widget(ui, egui::RadioButton::new(*value == false, crate::tr!("Nein")), None).clicked() {
                    *value = json!(false);
                }
            });
        }
        Some("string") => {
            if options.is_none() {
                let gap = crate::conversation::line_height(ui);
                ui.add_space(gap);
            }
            let mut text = value.as_str().unwrap_or("").to_string();
            let (changed, submit) = question_text_editor(ui, &mut text, None);
            if changed {
                *value = json!(text);
            }
            return submit;
        }
        Some("number" | "integer") => {
            // Preserve invalid text in egui memory rather than silently resetting it.
            let id = ui.make_persistent_id((title, "numeric-answer"));
            let mut text = ui
                .data_mut(|d| d.get_temp::<String>(id))
                .unwrap_or_else(|| {
                    if value.is_null() {
                        String::new()
                    } else {
                        value.to_string()
                    }
                });
            if ui.add(design::singleline(&mut text)).changed() {
                *value = serde_json::from_str(&text).unwrap_or_else(|_| json!(text));
                ui.data_mut(|d| d.insert_temp(id, text));
            }
        }
        Some("multiselect") => {
            if value.is_null() {
                *value = json!([]);
            }
            structured_editor(ui, value, title);
        }
        _ => {
            ui.colored_label(
                RED,
                crate::tr!("Dieser Antworttyp wird hier nicht unterstützt."),
            );
        }
    }
    false
}
pub fn validate_field(schema: &Value, value: &Value) -> Result<(), String> {
    let valid = match schema["type"].as_str() {
        Some("string") => value.is_string(),
        Some("boolean") => value.is_boolean(),
        Some("number") => value.is_number(),
        Some("integer") => value.as_i64().is_some() || value.as_u64().is_some(),
        Some("multiselect") => value
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_string)),
        _ => false,
    };
    if !valid {
        return Err(crate::tr!("Bitte einen gültigen Wert eingeben").into());
    }
    if let Some(text) = value.as_str() {
        let len = text.chars().count() as u64;
        if (schema["required"] == true && text.trim().is_empty())
            || schema["minLength"].as_u64().is_some_and(|n| len < n)
            || schema["maxLength"].as_u64().is_some_and(|n| len > n)
        {
            return Err(crate::tr!("Textlänge außerhalb der erlaubten Grenzen").into());
        }
    }
    if let Some(n) = value.as_f64() {
        if schema["minimum"].as_f64().is_some_and(|v| n < v)
            || schema["maximum"].as_f64().is_some_and(|v| n > v)
        {
            return Err(crate::tr!("Zahl außerhalb des erlaubten Bereichs").into());
        }
    }
    if let Some(a) = value.as_array() {
        if schema["minItems"]
            .as_u64()
            .is_some_and(|n| (a.len() as u64) < n)
            || schema["maxItems"]
                .as_u64()
                .is_some_and(|n| (a.len() as u64) > n)
        {
            return Err(crate::tr!("Anzahl der Auswahlwerte außerhalb der Grenzen").into());
        }
    }
    if let Some(options) = schema["options"].as_array().filter(|o| !o.is_empty()) {
        let values = value
            .as_array()
            .cloned()
            .unwrap_or_else(|| vec![value.clone()]);
        if schema["custom"] != true
            && values
                .iter()
                .any(|v| !options.iter().any(|o| o["value"] == *v))
        {
            return Err(crate::tr!("Bitte eine angebotene Option auswählen").into());
        }
    }
    Ok(())
}

fn structured_editor(ui: &mut egui::Ui, value: &mut Value, key: &str) -> bool {
    ui.push_id(key, |ui| match value {
        Value::Object(map) => {
            let mut valid = true;
            for (key, value) in map {
                if key == "request_id" {
                    continue;
                }
                ui.label(field_label(key));
                valid &= structured_editor(ui, value, key);
            }
            valid
        }
        Value::Bool(v) => {
            design::action_widget(ui, egui::Checkbox::new(v, crate::tr!("Aktiviert")), None);
            true
        }
        Value::String(v) => {
            let rows = if v.contains('\n') { 4 } else { 1 };
            ui.add(
                design::multiline(v)
                    .desired_rows(rows)
                    .desired_width(f32::INFINITY),
            );
            true
        }
        _ => {
            let id = ui.make_persistent_id("json-value");
            let mut text = ui
                .data_mut(|d| d.get_temp::<String>(id))
                .unwrap_or_else(|| value.to_string());
            if ui
                .add(
                    design::multiline(&mut text)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY),
                )
                .changed()
            {
                ui.data_mut(|d| d.insert_temp(id, text.clone()));
            }
            match serde_json::from_str(&text) {
                Ok(v) => {
                    *value = v;
                    true
                }
                Err(_) => {
                    ui.colored_label(
                        RED,
                        crate::tr!("Ungültiger JSON-Wert. Bitte korrigieren; Senden ist gesperrt."),
                    );
                    false
                }
            }
        }
    })
    .inner
}

fn management_editor(ui: &mut egui::Ui, value: &mut Value, key: &str, app: &App, staged: bool) -> bool {
    if matches!(
        key,
        "expected"
            | "project_id"
            | "command_id"
            | "operation"
            | "runtime"
            | "expected_proof"
            | "repository_source"
            | "kind"
            | "action"
    ) {
        json_read(ui, value);
        return true;
    }
    if let Value::Object(map) = value {
        let mut valid = true;
        let mut names = map.keys().cloned().collect::<Vec<_>>();
        names.sort_by_key(|name| (field_rank(name), name.clone()));
        for name in names {
            if name == "request_id"
                || (staged && matches!(name.as_str(), "expected_revision" | "expected_stream_revision"))
                || (app.models.managed() && key == "profile"
                && matches!(name.as_str(), "provider_id" | "model_id")) {
                continue;
            }
            let v = map.get_mut(&name).expect("existing key");
            ui.push_id(&name, |ui| {
                ui.label(field_label(&name));
                valid &= management_editor(ui, v, &name, app, staged);
            });
        }
        return valid;
    }
    if let Some(s) = &app.snapshot {
        let options: Option<Vec<(Value, String)>> = match key {
            "runner_id" | "target_runner" => Some(
                s.runners
                    .iter()
                    .map(|r| {
                        (
                            json!(r.id),
                            format!("{} · {:?} · {}", r.name, r.connection, r.id),
                        )
                    })
                    .collect(),
            ),
            "stream_id" => Some(
                s.streams
                    .iter()
                    .filter(|w| Some(w.project_id) == app.settings.project)
                    .map(|w| (json!(w.id), format!("{} · {:?}", w.goal, w.status)))
                    .collect(),
            ),
            "checkpoint_command" | "review_command" => Some(
                s.commands
                    .iter()
                    .filter(|c| {
                        command_project(s, c) == app.settings.project
                            && c.kind
                                == if key == "checkpoint_command" {
                                    CommandKind::Checkpoint
                                } else {
                                    CommandKind::ReviewCheckpoint
                                }
                    })
                    .map(|c| (json!(c.id), format!("{} · {}", c.id, command_status(c))))
                    .collect(),
            ),
            "role" => Some(
                [
                    ("operator", "Operator"),
                    ("admin", "Administrator"),
                    ("runner", "Runner"),
                ]
                .into_iter()
                .map(|(v, t)| (json!(v), t.into()))
                .collect(),
            ),
            "transport" => Some(vec![
                (json!("local"), crate::tr!("Auf diesem Rechner").into()),
                (json!("ssh"), crate::tr!("Über das SSH-Profil des Runners").into()),
            ]),
            "status" => Some(
                [
                    ("backlog", "Backlog"),
                    ("ready", crate::tr!("Bereit")),
                    ("in_progress", crate::tr!("In Bearbeitung")),
                    ("recovery_queued", crate::model::intent_status_label(TicketState::RecoveryQueued)),
                    ("review", "Review"),
                    ("done", crate::tr!("Abgeschlossen")),
                    ("cancelled", crate::tr!("Abgebrochen")),
                ]
                .into_iter()
                .map(|(v, t)| (json!(v), t.into()))
                .collect(),
            ),
            _ => None,
        };
        if let Some(options) = options {
            let label = options.iter().find(|(v, _)| v == value).map_or_else(
                || {
                    if value.is_null() {
                        crate::tr!("Keine Auswahl").into()
                    } else {
                        value.to_string()
                    }
                },
                |(_, label)| label.clone(),
            );
            let selector = egui::ComboBox::from_id_salt(key)
                .selected_text(label)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    if key == "runner_id" {
                        ui.selectable_value(
                            value,
                            Value::Null,
                            crate::tr!("Keine Bindung (nur bei gerätebezogener Runner-Rolle erforderlich)"),
                        );
                    }
                    for (v, label) in options {
                        ui.selectable_value(value, v, label);
                    }
                }).response.on_hover_cursor(egui::CursorIcon::PointingHand);
            design::action_tooltip(ui, selector, None);
            return true;
        }
        if matches!(key, "runner_ids" | "ticket_ids" | "depends_on") {
            let options = if key == "runner_ids" {
                s.runners
                    .iter()
                    .map(|r| (json!(r.id), format!("{} · {:?}", r.name, r.connection)))
                    .collect::<Vec<_>>()
            } else {
                s.tickets
                    .iter()
                    .filter(|t| Some(t.project_id) == app.settings.project && t.status != TicketState::Draft)
                    .map(|t| (json!(t.id), task_summary(s, t)))
                    .collect()
            };
            let mut values = value.as_array().cloned().unwrap_or_default();
            for (id, label) in options {
                let mut checked = values.contains(&id);
                if design::action_widget(ui, egui::Checkbox::new(&mut checked, label), None).changed() {
                    if checked {
                        values.push(id);
                    } else {
                        values.retain(|v| v != &id);
                    }
                }
            }
            *value = json!(values);
            return true;
        }
    }
    if matches!(key, "work" | "orchestration" | "memory") {
        let mut unlimited = value.is_null();
        if design::action_widget(ui, egui::Checkbox::new(&mut unlimited, crate::tr!("Unbegrenzt")), None).changed() {
            *value = if unlimited { Value::Null } else { json!(0) };
        }
        if unlimited {
            return true;
        }
    }
    if let Value::Number(number) = value {
        if let Some(mut n) = number.as_u64() {
            if design::number(ui, &mut n).changed() {
                *value = json!(n);
            }
            return true;
        }
    }
    structured_editor(ui, value, key)
}

pub(crate) fn devices(ui: &mut egui::Ui, app: &mut App, devices: &[Device]) {
    let active: Vec<_> = devices.iter().filter(|device| !device.revoked).collect();
    if active.is_empty() { ui.label(crate::tr!("Keine aktiven Gerätezugänge.")); }
    for device in active {
        let path = format!("/v1/devices/{}/revoke", device.id);
        let pending = app.settings.pending.iter().any(|r| r.server == app.server && r.path == path);
        design::task_row_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    let revoke = design::button(ui, egui::Button::new(crate::tr!("Widerrufen …")),
                        pending.then_some(crate::tr!("Widerruf ausstehend")).or(design::offline(app.online))
                        .or((!app.access.as_ref().is_some_and(|a| a.role == DeviceRole::Admin)).then_some(crate::tr!("Ein Admin-Zugang ist erforderlich."))));
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-device-revoke", device.id)), revoke.rect));
                    if revoke.clicked() {
                        let own = app.access.as_ref().is_some_and(|a| a.device_id == Some(device.id));
                        app.dialog = Some(Dialog::form(crate::tr!("Gerätezugang widerrufen"),
                            &crate::tr!("Zugang für „{}“ dauerhaft sperren? Das Gerät kann sich danach nicht mehr verbinden.{}", device.name, if own { crate::tr!(" Das betrifft auch diese Desktop-Verbindung.") } else { "" }),
                            "POST", format!("/v1/devices/{}/revoke", device.id), Value::Null));
                    }
                    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 0.0),
                        egui::Layout::top_down(egui::Align::LEFT), |ui| {
                            ui.add(egui::Label::new(egui::RichText::new(&device.name).strong()).truncate())
                                .on_hover_text(&device.name);
                            ui.colored_label(MUTED, match device.role {
                                DeviceRole::Admin => "Administration",
                                DeviceRole::Operator => crate::tr!("Bedienung"),
                                DeviceRole::Runner => crate::tr!("Runner-Zugang"),
                            });
                            if app.access.as_ref().is_some_and(|a| a.device_id == Some(device.id)) {
                                ui.label(crate::tr!("Dieser Desktop"));
                            }
                            if pending { ui.colored_label(AMBER, crate::tr!("Widerruf ausstehend")); }
                        });
                });
            });
        });
    }
}

pub(crate) fn read_content(ui: &mut egui::Ui, app: &mut App, value: &Value, path: &str) {
    if path.starts_with("ssh-profile/") {
        let mut body = value.clone();
        if body["profile"].is_null() {
            body["profile"] = json!({"host":"","server":"http://127.0.0.1:7432","journal":"","opencode_registration":null});
        }
        ui.label(crate::tr!("Lokales SSH-Profil für nichtinteraktive Runner-Helfer. Hostschlüssel und Zugangsdaten bleiben in der normalen SSH-Konfiguration."));
        if ui.button(crate::tr!("SSH-Profil bearbeiten …")).clicked() {
            app.dialog = Some(Dialog::form(crate::tr!("SSH-Profil speichern"), crate::tr!("Absolute Pfade auf dem Runnerhost angeben. Eine zwischenzeitliche Änderung desselben Profils wird nicht überschrieben."), "LOCAL_SSH_SAVE", path.into(), body));
        }
        if !value["profile"].is_null() && ui.button(crate::tr!("SSH-Profil entfernen …")).clicked() {
            let mut body = value.clone();
            body["profile"] = Value::Null;
            app.dialog = Some(Dialog::form(
                crate::tr!("SSH-Profil entfernen"),
                crate::tr!("Die lokale SSH-Zuordnung entfernen; keine Runner oder Sessions werden beendet."),
                "LOCAL_SSH_SAVE",
                path.into(),
                body,
            ));
        }
    } else if let Ok(question) = serde_json::from_value::<Question>(value.clone()) {
        crate::conversation::question(ui, &question, None);
        return;
    } else if let Ok(snapshot) = serde_json::from_value::<Snapshot>(value.clone()) {
        let selected_project = app.settings.project;
        for w in snapshot
            .streams
            .iter()
            .filter(|w| Some(w.project_id) == selected_project)
        {
            app::card().show(ui, |ui| {
                ui.strong(&w.goal);
                ui.label(format!("{:?} · Runner {}", w.status, w.runner_id));
                for (label, kind) in [(crate::tr!("Vorbereiten …"), CommandKind::PrepareWorkspace), (crate::tr!("OpenCode prüfen …"), CommandKind::CheckOpenCode)] {
                    if ui.button(label).clicked() { app.dialog = Some(Dialog::form(label, crate::tr!("Technischen Auftrag an diesen Arbeitsbereich senden. Die Serverrevision schützt vor parallelen Änderungen."), "POST", format!("/v1/streams/{}/commands", w.id), json!(EnqueueCommand { request_id: RequestId::new(), expected_revision: w.revision, kind, prompt: None }))); }
                }
                for c in snapshot.commands.iter().filter(|c| c.stream_id == w.id) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("{:?} · {}", c.kind, command_status(c)));
                        ui.menu_button(crate::tr!("Verwalten …"), |ui| app.command_menu(ui, c));
                    });
                    ui.collapsing(crate::tr!("Auftrag {}", c.id), |ui| json_read(ui, &json!(c)));
                }
            });
        }
    } else if path.ends_with("/runtime-binding") {
        if let Ok(binding) = serde_json::from_value::<RuntimeBinding>(value.clone()) {
            ui.label(crate::tr!("Container {} · gestartet {}", binding.runtime.container_id, binding.runtime.started_at));
            if ui.button(crate::tr!("Diese Runtime gezielt beenden …")).clicked() {
                let revision = app
                    .snapshot
                    .as_ref()
                    .and_then(|s| s.streams.iter().find(|w| w.id == binding.stream_id))
                    .map_or(Revision(0), |w| w.revision);
                app.dialog = Some(Dialog::form(crate::tr!("Runtime unwiderruflich beenden"), crate::tr!("Nur die bestätigte dedizierte Runtime wird entfernt. Hintergrundprozesse werden erst nach bestätigtem Stopp als beendet behandelt. Worktree und Volumes bleiben erhalten; Archiv kann unvollständig sein."), "POST", format!("/v1/commands/{}/termination", binding.command_id), json!(RequestTermination { request_id: RequestId::new(), expected_stream_revision: revision, runtime: binding.runtime, previous_request: None, reason: String::new() })));
            }
        } else {
            ui.label(crate::tr!("Keine bestätigte dedizierte Container-Runtime verfügbar. Native Sessionsteuerung ist getrennt über den Arbeitsbereich möglich."));
        }
    } else if path.ends_with("/files") {
        if let Ok(index) = serde_json::from_value::<ArchiveBlobIndex>(value.clone()) {
            let command = path
                .split('/')
                .nth(3)
                .and_then(|s| s.parse::<CommandId>().ok());
            if index.files.is_empty() {
                ui.label(crate::tr!("Keine separat gesicherten Dateien. Inline-Anhänge und Unverfügbarkeitsgründe stehen zusätzlich bei der Originalnachricht."));
            }
            for file in index.files {
                app::card().show(ui, |ui| {
                    ui.strong(&file.name);
                    ui.label(crate::tr!("{} · {} Bytes · erfasst {}", file.mime,
                        file.bytes,
                        timestamp(file.captured_unix_ms)));
                    ui.colored_label(MUTED, &file.sha256);
                    if let Some(command) = command {
                        if design::button(ui, egui::Button::new(crate::tr!("SHA256-geprüft exportieren …")), design::offline(app.online))
                            .clicked()
                        {
                            app.backend.save_archive_file(
                                command,
                                file.sha256.clone(),
                                file.name.clone(),
                            );
                        }
                    }
                });
            }
        }
    } else if path == "/v1/devices" {
        if let Ok(devices) = serde_json::from_value::<Vec<Device>>(value.clone()) {
            self::devices(ui, app, &devices);
        }
        return;
    } else if let Ok(notes) = serde_json::from_value::<Vec<KnowledgeNote>>(value.clone()) {
        for note in notes {
            app::card().show(ui, |ui| {
            ui.strong(&note.title); ui.label(&note.content); ui.colored_label(MUTED, crate::tr!("Quelle: {} · Branch: {:?} · abgelöst: {}", note.source, note.branch, note.retired));
            if !note.retired && ui.button(crate::tr!("Wissen ablösen …")).clicked() { app.dialog = Some(Dialog::form(crate::tr!("Wissen ablösen"), crate::tr!("Der Eintrag bleibt historisch erhalten, wird aber nicht mehr automatisch als aktuelles Wissen verwendet."), "POST", format!("/v1/knowledge/{}/retire", note.id), json!(RetireKnowledge { request_id: RequestId::new(), expected_revision: note.revision }))); }
            ui.collapsing(crate::tr!("Metadaten"), |ui| json_read(ui, &json!(note)));
        });
        }
    } else if let Ok(policy) = serde_json::from_value::<SupervisorPolicy>(value.clone()) {
        ui.label(crate::tr!("{} · {} Auswertungen verbleibend · Intervall {} s", if policy.enabled {
                crate::tr!("Aktiv")
            } else {
                crate::tr!("Deaktiviert")
            },
            policy.remaining_evaluations,
            policy.interval_seconds));
    } else if let Ok(budget) = serde_json::from_value::<TokenBudget>(value.clone()) {
        if ui.button(crate::tr!("Tokenlimits ändern …")).clicked() {
            app.dialog = Some(Dialog::form(crate::tr!("Tokenbudget ändern"), crate::tr!("Limits gelten für beobachtete Tokenverbräuche. Fehlende historische Angaben sind keine Nullverbräuche. null bedeutet unbegrenzt."), "PUT", format!("/v1/projects/{}/token-budget", budget.project_id), json!(SetTokenBudget { request_id: RequestId::new(), expected_revision: budget.revision, limits: budget.limits })));
        }
    }
    ui.collapsing(crate::tr!("Vollständige Daten"), |ui| json_read(ui, value));
}
fn field_label(key: &str) -> &str {
    match key {
        "key" => crate::tr!("Projektkürzel (z. B. TEST oder WOAI; neu: leer = automatisch)"),
        "confirm_name" => crate::tr!("Projektname zur Bestätigung"),
        "expected_revision" | "expected_stream_revision" => {
            crate::tr!("Erwartete Serverrevision (bei Konflikt aktuellen Stand prüfen)")
        }
        "name" => "Name",
        "repository" => crate::tr!("Repository / Quelle"),
        "base_branch" => crate::tr!("Basisbranch"),
        "provider_id" => crate::tr!("Anbieter-ID"),
        "model_id" => crate::tr!("Modell-ID"),
        "toolchain" => "Toolchain",
        "start_command" => crate::tr!("Startbefehl"),
        "test_command" => crate::tr!("Testbefehl"),
        "enabled" => crate::tr!("Automatik aktiv"),
        "paused" => crate::tr!("Pausiert"),
        "runner_ids" => "Runner-IDs",
        "runner_id" => "Runner-ID",
        "max_parallel" => crate::tr!("Maximal parallele Aufträge"),
        "max_sessions" => crate::tr!("Maximal arbeitende Factory-Sessions"),
        "evaluation_budget" => crate::tr!("Auswertungsbudget"),
        "interval_seconds" => crate::tr!("Intervall in Sekunden"),
        "stream_id" => crate::tr!("Arbeitsbereich-ID"),
        "reason" => crate::tr!("Begründung"),
        "goal" => crate::tr!("Ziel"),
        "title" => crate::tr!("Titel"),
        "description" => crate::tr!("Beschreibung"),
        "content" => crate::tr!("Inhalt"),
        "acceptance_criteria" => crate::tr!("Erfolgskriterien"),
        "priority" => crate::tr!("Priorität (0–3)"),
        "ticket_ids" => crate::tr!("Aufgaben-IDs"),
        "depends_on" => crate::tr!("Abhängigkeiten (Aufgaben-IDs)"),
        "role" => crate::tr!("Rolle"),
        "ttl_seconds" => crate::tr!("Gültigkeit in Sekunden"),
        "repository_path" => crate::tr!("Repositorypfad auf dem Runner"),
        "service_registration" => crate::tr!("OpenCode-Service-Registrierung auf dem Runner"),
        _ => key,
    }
}
fn field_rank(key: &str) -> u8 {
    match key {
        "name" | "title" | "goal" | "operation" => 0,
        "repository" | "description" | "content" | "reason" => 10,
        "base_branch" | "acceptance_criteria" | "priority" | "transport" | "enabled" | "paused" => {
            20
        }
        "profile" | "provider_id" | "role" => 30,
        "model_id" | "setup" | "runner_id" | "runner_ids" => 40,
        "project_id"
        | "command_id"
        | "expected_revision"
        | "expected_stream_revision"
        | "expected" => 99,
        _ => 50,
    }
}
fn current_revision(app: &App, path: &str, body: &Value) -> Option<(u64, Value)> {
    let s = app.snapshot.as_ref()?;
    if body.get("expected_revision").is_none() && body.get("expected_stream_revision").is_none() {
        return None;
    }
    let parts = path.split('/').collect::<Vec<_>>();
    match parts.get(2).copied()? {
        "projects" => {
            let id = parts
                .get(3)?
                .parse::<ProjectId>()
                .ok()
                .or_else(|| serde_json::from_value(body["project_id"].clone()).ok())?;
            match parts.get(4).copied() {
                Some("scheduler") => {
                    let p = s.scheduler_policies.iter().find(|p| p.project_id == id)?;
                    Some((p.revision.0, json!(p)))
                }
                Some("token-budget") => {
                    let p = s.token_budgets.iter().find(|p| p.project_id == id)?;
                    Some((p.revision.0, json!(p)))
                }
                Some("supervisor") => None,
                _ => {
                    let p = s.projects.iter().find(|p| p.id == id)?;
                    Some((p.revision.0, json!(p)))
                }
            }
        }
        "tickets" => {
            let id = parts.get(3)?.parse::<TicketId>().ok()?;
            let t = s.tickets.iter().find(|t| t.id == id)?;
            Some((t.revision.0, json!(t)))
        }
        "streams" => {
            let id = parts.get(3)?.parse::<StreamId>().ok()?;
            let w = s.streams.iter().find(|w| w.id == id)?;
            Some((w.revision.0, json!(w)))
        }
        "commands" => {
            let id = parts.get(3)?.parse::<CommandId>().ok()?;
            let c = s.commands.iter().find(|c| c.id == id)?;
            let w = s.streams.iter().find(|w| w.id == c.stream_id)?;
            Some((w.revision.0, json!(w)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn yolo720_question_payload_uses_the_original_option_without_recoding_answers() {
        let fixture:Value=serde_json::from_str(include_str!(
            "../../../shared/question-answer-utf8.json")).unwrap();
        let question:Question=serde_json::from_value(fixture["question"].clone()).unwrap();
        let mut entry=QuestionAnswer::new(question.clone());
        // Reading existing history must never silently "repair" custom text.
        assert_eq!(entry.payload().unwrap().answer,question.answer.clone().unwrap());
        entry.values.insert("q0".into(),
            question.external.payload["fields"][0]["options"][0]["value"].clone());
        let body=entry.payload().unwrap();
        assert_eq!(body.answer,json!({"q0":"Standardlizenz bestätigen"}));
        let mut app=crate::tests::fixture();
        entry.send(&mut app,body);
        let pending=app.settings.pending.last().unwrap();
        assert_eq!(pending.path,format!("/v1/questions/{}/answer",question.id));
        assert_eq!(pending.body["answer"],json!({"q0":"Standardlizenz bestätigen"}));
        assert_eq!(question.answer.unwrap()["q0"],"Standardlizenz bestÃ¤tigen");
    }

    #[test]
    fn question_images_use_wrapping_preview_tiles_and_preserve_the_draft() {
        for width in [260.0, 900.0] {
            let mut app = crate::tests::fixture();
            let question = app.snapshot.as_ref().unwrap().questions[0].clone();
            let mut entry = QuestionAnswer::new(question);
            entry.values.insert("color".into(), json!("blue"));
            entry.images = (0..3).map(|i| PromptImage {
                name: format!("answer-{i}.png"), mime: "image/png".into(), data: format!("{i}A=="),
            }).collect();
            entry.save_draft(&mut app);
            let ctx = app.backend.context().clone();
            let texture = ctx.load_texture("question-image",
                egui::ColorImage::filled([640, 480], egui::Color32::BLUE), Default::default());
            let keys: Vec<_> = entry.images.iter().map(|image|
                format!("draft/{}", image_digest(std::slice::from_ref(image)))).collect();
            for key in &keys {
                app.previews.insert(key.clone(), Some(Ok(texture.clone())));
            }
            let frame = |entry: &mut QuestionAnswer, app: &mut App, events, blocked| {
                ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 500.0))),
                    events, ..Default::default()
                }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| entry.show_images(ui, app, blocked));
                })
            };
            let rect = |kind, name: &str| ctx.data(|d|
                d.get_temp::<egui::Rect>(egui::Id::new((kind, name)))).unwrap();
            for _ in 0..3 { let _ = frame(&mut entry, &mut app, vec![], None); }
            let tiles: Vec<_> = entry.images.iter().map(|image|
                rect("test-attachment-tile", &image.name)).collect();
            assert!(tiles.iter().all(|tile| tile.size() == design::ATTACHMENT_SIZE));
            assert_eq!(tiles[0].top(), tiles[1].top());
            if width < 400.0 { assert!(tiles[2].top() > tiles[0].bottom()); }
            else { assert_eq!(tiles[0].top(), tiles[2].top()); }

            let output = frame(&mut entry, &mut app, vec![], None);
            let mut text = vec![];
            for shape in output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
            assert!(!text.iter().any(|line| line.contains("answer-")),
                "Attachment names belong in the tooltip, not beside the preview");
            let thumb = rect("test-image-surface", &keys[0]);
            let _ = frame(&mut entry, &mut app, crate::tests::click_events(thumb.center()), None);
            assert!(app.image_preview.is_some(), "The thumbnail opens the shared image preview");
            assert_eq!(entry.images.len(), 3);
            app.image_preview = None;

            let remove = rect("test-attachment-remove", &entry.images[0].name);
            let _ = frame(&mut entry, &mut app, crate::tests::click_events(remove.center()),
                Some("pending"));
            assert_eq!(entry.images.len(), 3, "Pending answers cannot lose attachments");
            let _ = frame(&mut entry, &mut app, vec![], None);
            let _ = frame(&mut entry, &mut app, crate::tests::click_events(remove.center()), None);
            assert_eq!(entry.images.len(), 2);
            assert_eq!(entry.images[0].name, "answer-1.png");
            assert!(app.image_preview.is_none(), "Removing must not open the image preview");
            let draft = &app.settings.question_drafts[0];
            assert_eq!(draft.images, entry.images);
            assert_eq!(draft.values["color"], "blue");
            assert!(app.settings.pending.is_empty(), "Previewing/removing must not submit an answer");
        }
    }

    #[test]
    fn session_footer_shows_exactly_one_complete_tooltip() {
        for width in [360.0, 900.0, 2400.0] {
            for (interrupt_hint, with_status) in [(false, true), (false, false), (true, false)] {
                let ctx = egui::Context::default();
                let details = "Model / Provider · Runner with a long descriptive name";
                let expected = if with_status { format!("Ready · {details}") } else { details.into() };
                let mut footer = SessionPromptFooter {
                    interrupt_hint,
                    details: details.into(),
                    status: with_status.then(|| ("Ready".into(), crate::app::GREEN)),
                    ..Default::default()
                };
                let mut draw = |events| ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 200.0))),
                    events, ..Default::default()
                }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| { footer.row(ui, None); });
                });
                let mut output = draw(vec![]);
                for _ in 0..3 { output = draw(vec![]); }
                let target = output.shapes.iter().find_map(|shape| {
                    if let egui::Shape::Text(text) = &shape.shape {
                        if text.galley.text() == expected {
                            return Some(text.pos + text.galley.size() * 0.5);
                        }
                    }
                    None
                }).expect("Footer details must be rendered");
                let text = crate::tests::hover_frame_text(&ctx, target, &mut draw);
                // One label in the row, one complete copy in the tooltip, even when elided.
                assert_eq!(text.iter().filter(|line| **line == expected).count(), 2,
                    "width={width}, interrupt={interrupt_hint}, status={with_status}: {text:?}");
            }
        }
    }

    #[test]
    fn session_footer_separates_attachments_from_the_joined_send_button() {
        for width in [360.0, 900.0] {
            for offer_delivery in [false, true] {
                let ctx = egui::Context::default();
                let mut footer = SessionPromptFooter {
                    offer_delivery, offer_attachments: true, ..Default::default()
                };
                let _ = ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 200.0))),
                    ..Default::default()
                }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let send = footer.row(ui, Some(("Senden", None))).unwrap();
                        let attachments: egui::Rect = ui.data(|d|
                            d.get_temp(egui::Id::new("test-session-attachments"))).unwrap();
                        assert!(send.rect.left() - attachments.right() >= SessionPromptFooter::ACTION_GAP - 0.1);
                        if offer_delivery {
                            let menu: egui::Rect = ui.data(|d|
                                d.get_temp(egui::Id::new("test-session-delivery-menu"))).unwrap();
                            assert!((menu.left() - send.rect.right()).abs() < 0.1);
                        }
                    });
                });
            }
        }
    }

    #[test]
    fn double_escape_cancels_local_prompt_preparation_before_a_late_mcp_response() {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let root = CommandId::new();
        let direct = serde_json::from_value(json!({
            "id":root,"project_id":project,"state":"open","created_unix_ms":1,
            "root_command_id":null,"current_command_id":null,"selection":null,
            "stream_id":null,"preparation_failed":false
        })).unwrap();
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).directs.push(direct);
        app.open_direct(&app.snapshot.as_ref().unwrap().directs.last().unwrap().clone());
        let mut composer = TaskDialog::session(&app,project,root);
        composer.draft.prompt = "Keep this draft, never send it automatically".into();
        composer.mcp_prompt_check = Some((98766,format!("/v1/directs/{root}/prompt"),json!({
            "request_id":composer.id,"prompt":composer.draft.prompt,
            "selection":{"runner_id":RunnerId::new(),"optional_mcps":[]}
        })));
        app.session_prompts.insert(root,composer);
        let ctx = egui::Context::default();
        let presses = crate::native::enter_key_events(sdl3::keyboard::Keycode::Escape,sdl3::keyboard::Mod::NOMOD,false);
        let _ = ctx.run(egui::RawInput {time:Some(1.0),events:[presses.clone(),presses].concat(),
            ..Default::default()},|ctx| {
                let id = egui::Id::new("preparing-chat-editor");
                crate::session_interrupt::register_editor(ctx,root,id,egui::LayerId::background(),ctx.content_rect());
                ctx.memory_mut(|m|m.request_focus(id));
                crate::session_interrupt::input(ctx,&mut app);
            });
        app.responses.insert(98766,Ok(json!({"revision":3,"required":[],"optional":[]})));
        let mut composer = app.session_prompts.remove(&root).unwrap();
        assert!(composer.poll_mcp_prompt(&mut app).is_none());
        assert!(app.settings.pending.is_empty());
        assert_eq!(composer.draft.prompt,"Keep this draft, never send it automatically");
    }

    #[test]
    fn initial_chat_prompt_rechecks_remote_grants_without_changing_the_prompt() {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let root = CommandId::new();
        let mut composer = TaskDialog::session(&app, project, root);
        composer.mcp_prompt_check = Some((98766, format!("/v1/directs/{root}/prompt"), json!({
            "request_id":RequestId::new(),"prompt":"Local chat draft",
            "selection":{"runner_id":RunnerId::new(),"optional_mcps":["revoked","remote"]}
        })));
        app.responses.insert(98766, Ok(json!({"revision":3,"required":[],"optional":["remote"]})));
        let id = composer.poll_mcp_prompt(&mut app).unwrap();
        let sent = app.settings.pending.iter().find(|r| r.id == id).unwrap();
        assert_eq!(sent.body["selection"]["optional_mcps"], json!(["remote"]));
        assert_eq!(sent.body["prompt"], "Local chat draft");
        assert!(composer.mcp_prompt_check.is_none());
    }

    #[test]
    fn task_submission_reloads_grants_before_sending_an_explicit_mcp_selection() {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let mut dialog = Dialog::task(app.server.clone(), project, None);
        let Dialog::Task(task) = &mut dialog else { unreachable!() };
        task.draft.prompt = "Keep this local prompt".into();
        task.draft.local_mcps = Some(vec!["revoked".into(), "promoted".into(), "remote".into()]);
        task.submit(&mut app, TaskSubmitAction::SaveDraft);
        let (read, _) = task.mcp_check.expect("Read grants before preparing a write");
        assert!(task.request.is_none());
        assert!(app.settings.pending.is_empty());
        app.responses.insert(read, Ok(json!({
            "revision":7,"required":["promoted"],"optional":["remote"]
        })));
        let ctx = app.backend.context().clone();
        let _ = ctx.run(egui::RawInput::default(), |ctx| { dialog.show(ctx, &mut app); });
        let request = app.settings.pending.iter().find(|r| r.path == "/v1/tasks/submit-with-model").unwrap();
        assert_eq!(request.body["local_mcps"], json!(["remote"]));
        assert_eq!(request.body["submission"]["task"]["prompt"], "Keep this local prompt");
    }

    #[test]
    fn follow_up_submission_tracks_the_link_only_after_explicit_confirmation() {
        for action in [TaskSubmitAction::Queue, TaskSubmitAction::QueueAndNew,
            TaskSubmitAction::SaveDraft, TaskSubmitAction::SaveDraftAndNew] {
            let mut app = crate::tests::fixture();
            let project = app.settings.project.unwrap();
            let direct = CommandId::new();
            let key = (app.server.clone(), direct, "answer".to_owned());
            let mut dialog = Dialog::task(app.server.clone(), project, None);
            let Dialog::Task(task) = &mut dialog else { unreachable!() };
            task.direct_conversion = Some((direct, None, false));
            task.direct_action = Some(key.clone());
            task.submit_checked(&mut app, action, true);
            assert!(app.settings.pending_direct_actions.is_empty(), "Validation failure must not consume the link");
            task.draft.prompt = "Confirmed follow-up".into();
            task.submit_checked(&mut app, action, true);
            let request = task.request.expect("explicit submission");
            assert_eq!(app.settings.pending_direct_actions.get(&request), Some(&key));
            assert!(!app.settings.executed_direct_actions.contains(&key));
            let stored: crate::persistence::Settings =
                serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
            assert_eq!(stored.pending_direct_actions.get(&request), Some(&key));
        }
    }

    #[test]
    fn prompt_delivery_shortcuts_are_one_shot_and_shift_remains_a_newline() {
        for (modifiers,repeat,expected) in [
            (egui::Modifiers::CTRL,false,Some(factory_protocol::PromptDelivery::Steer)),
            (egui::Modifiers::CTRL|egui::Modifiers::ALT,false,Some(factory_protocol::PromptDelivery::Interrupt)),
            (egui::Modifiers::CTRL,true,None),
            (egui::Modifiers::SHIFT,false,None),
            (egui::Modifiers::NONE,false,None),
        ] {
            let context=egui::Context::default();
            let _=context.run(egui::RawInput::default(),|ctx|{
                egui::CentralPanel::default().show(ctx,|ui|{
                    ui.input_mut(|input|input.events=vec![egui::Event::Key {
                        key:egui::Key::Enter,physical_key:None,pressed:true,repeat,modifiers,
                    }]);
                    assert_eq!(super::session_delivery_shortcut(ui),expected);
                    assert_eq!(super::session_delivery_shortcut(ui),None,"Consumed shortcuts cannot submit twice");
                });
            });
        }
        assert_eq!(factory_protocol::PromptDelivery::default(),factory_protocol::PromptDelivery::Queue);
    }
    use super::*;

    #[test]
    fn project_usage_errors_show_the_cause_and_never_the_empty_state() {
        let ctx=egui::Context::default();
        let error=serde_json::from_value::<ProjectUsage>(json!({"groups":[]})).unwrap_err();
        let message=crate::tr!("Verbrauch konnte nicht ausgewertet werden: {}",error);
        let output=ctx.run(egui::RawInput::default(),|ctx| {
            egui::CentralPanel::default().show(ctx,|ui|usage_load_failed(ui,&message));
        });
        let mut text=Vec::new();
        for shape in &output.shapes {crate::tests::shape_text(&shape.shape,&mut text);}
        assert!(text.iter().any(|text|text.contains("project_id")),"{text:?}");
        assert!(!text.iter().any(|text|text.contains("Keine Verbrauchsdaten")||text.contains("Noch kein")));
    }

    #[test]
    fn project_usage_dialog_distinguishes_loading_http_and_decode_errors() {
        let project=ProjectId::new();
        let request=789;
        let mut app=crate::tests::fixture();
        for (response,expected) in [
            (None,crate::tr!("Verbrauch wird geladen …").to_string()),
            (Some(Err(crate::backend::Failure {message:"HTTP 500: invalid column type for tokens_input".into(),
                uncertain:false})),"invalid column type for tokens_input".into()),
            (Some(Ok(json!({"groups":[]}))),"project_id".into()),
        ] {
            app.responses.remove(&request);
            if let Some(response)=response {app.responses.insert(request,response);}
            let ctx=egui::Context::default();
            let mut dialog=Dialog::read("Verbrauch".into(),request,format!("/v1/projects/{project}/usage"));
            let mut text=Vec::new();
            for _ in 0..2 {
                let output=ctx.run(egui::RawInput::default(),|ctx| {dialog.show(ctx,&mut app);});
                text.clear();
                for shape in &output.shapes {crate::tests::shape_text(&shape.shape,&mut text);}
            }
            assert!(text.iter().any(|text|text.contains(&expected)),"{text:?}");
            assert!(!text.iter().any(|text|text.contains("Keine Verbrauchsdaten")||text.contains("Noch kein")));
        }
    }

    #[test]
    fn project_usage_empty_and_missing_tokens_are_not_recorded_zero() {
        let ctx=egui::Context::default();
        let today=chrono::Local::now().date_naive();
        for groups in [vec![],vec![UsageGroup {assistant_messages:1,messages_missing_tokens:1,..Default::default()}],
            vec![UsageGroup {assistant_messages:1,..Default::default()}]] {
            let recorded=groups.iter().any(|g|g.assistant_messages>g.messages_missing_tokens);
            let report=ProjectUsage {project_id:ProjectId::new(),groups,first_observed_unix_ms:None,
                token_budget:None,source:String::new()};
            let output=ctx.run(egui::RawInput::default(),|ctx| {
                egui::CentralPanel::default().show(ctx,|ui|project_usage_summary(ui,&report,None,today));
            });
            let mut text=Vec::new();
            for shape in &output.shapes {crate::tests::shape_text(&shape.shape,&mut text);}
            assert_eq!(text.contains(&crate::tr!("Noch kein Tokenverbrauch erfasst.").to_string()),!recorded,"{text:?}");
            if recorded {assert!(text.contains(&"0".to_string()),"{text:?}");}
        }
    }

    #[test]
    fn project_usage_counts_input_and_output_across_all_days_since_first_sample() {
        let start = chrono::DateTime::from_timestamp_millis(1_750_000_000_000).unwrap()
            .with_timezone(&chrono::Local).date_naive();
        let report = ProjectUsage {
            project_id: ProjectId::new(),
            groups: vec![UsageGroup {
                assistant_messages: 1,
                tokens: TokenUsage {
                    input: 2400, output: 600, reasoning: 700,
                    cache: CacheUsage { read: 1100, write: 500 },
                },
                ..Default::default()
            }],
            first_observed_unix_ms: Some(1_750_000_000_000),
            token_budget: None,
            source: String::new(),
        };
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                project_usage_summary(ui, &report, None, start + chrono::Days::new(2));
            });
        });
        let mut text = Vec::new();
        for shape in &output.shapes {
            crate::tests::shape_text(&shape.shape, &mut text);
        }
        assert!(text.contains(&"3.000".into()), "{text:?}");
        assert!(text.contains(&start.format("%d.%m.%Y").to_string()), "{text:?}");
        assert!(text.contains(&"1.000 Tokens".into()), "{text:?}");
        let without_observation = ProjectUsage { first_observed_unix_ms: None, ..report };
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                project_usage_summary(ui, &without_observation, Some(1_750_000_000_000), start + chrono::Days::new(2));
            });
        });
        text.clear();
        for shape in &output.shapes {
            crate::tests::shape_text(&shape.shape, &mut text);
        }
        assert!(text.contains(&"Berechnet seit Projektanlage".into()), "{text:?}");
        assert!(text.contains(&start.format("%d.%m.%Y").to_string()), "{text:?}");
        assert!(text.contains(&"1.000 Tokens".into()), "{text:?}");
    }

    #[test]
    fn project_editor_creates_managed_projects_even_with_legacy_drafts() {
        let mut app = crate::tests::fixture();
        app.project_editor(None);
        let Some(Dialog::Form(mut form)) = app.dialog.take() else { panic!("expected project form") };
        form.body["name"] = json!(" Neues Projekt ");
        form.body["key"] = json!(" woai ");
        let managed = form.project_request(&app).unwrap();
        assert_eq!(managed["repository"], "factory:managed");
        assert_eq!(managed["base_branch"], "main");
        assert!(managed.get("_repository_kind").is_none());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        let git = |args: &[&str]| {
            let output = std::process::Command::new("git")
                .arg("-C").arg(path).args(args).output().unwrap();
            assert!(output.status.success(), "{output:?}");
        };
        git(&["init", "-b", "develop"]);
        git(&["-c", "user.name=Factory Test", "-c", "user.email=test@example.invalid",
            "commit", "--allow-empty", "-m", "Initial"]);
        form.body["repository"] = json!(path);
        form.body["_repository_kind"] = json!("local");
        let request = form.project_request(&app).unwrap();
        assert_eq!(request["name"], "Neues Projekt");
        assert_eq!(request["key"], "WOAI");
        assert_eq!(request["repository"], "factory:managed");
        assert_eq!(request["base_branch"], "main");
        assert!(request.get("setup").is_none());
        assert!(request.get("runner_id").is_none());
        assert!(request.get("runner_mapping").is_none());
        form.body["_repository_kind"] = json!("runner");
        form.body["repository"] = json!("/srv/projects/example");
        form.body["base_branch"] = json!("release");
        let request = form.project_request(&app).unwrap();
        assert_eq!(request["repository"], "factory:managed");
        assert_eq!(request["base_branch"], "main");
        form.body["_repository_kind"] = json!("git");
        form.body["repository"] = json!("git@example.test:team/project.git");
        form.body["base_branch"] = json!("develop");
        let request = form.project_request(&app).unwrap();
        assert_eq!(request["repository"], "factory:managed");
        assert_eq!(request["base_branch"], "main");
        let runner = app.snapshot.as_ref().unwrap().runners[0].id;
        form.body["runner_mapping"] = json!(ProjectRunnerMapping::Runner(runner));
        let request = form.project_request(&app).unwrap();
        assert!(request.get("runner_mapping").is_none());
        let nested = dir.path().join("unterordner");
        assert_eq!(local_project_branch(nested.to_str().unwrap()).unwrap(), "main");
        assert!(!nested.exists());
        std::fs::create_dir(&nested).unwrap();
        assert_eq!(local_project_branch(nested.to_str().unwrap()).unwrap(), "main");
        assert!(!nested.join(".git").exists(), "Only the runner may initialize Git");
        std::fs::write(nested.join("keep.txt"), "preserve").unwrap();
        assert!(local_project_branch(nested.to_str().unwrap()).is_err());
        assert!(local_project_branch("relative").is_err());
    }

    #[test]
    fn editing_project_details_does_not_reconfigure_an_existing_repository() {
        let mut app = crate::tests::fixture();
        let project = &mut std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).projects[0];
        project.key = "OLD".into();
        project.repository = "git@example.test:repo".into();
        project.base_branch = "develop".into();
        let project = project.clone();
        app.project_editor(Some(&project));
        let Some(Dialog::Form(mut form)) = app.dialog.take() else { panic!("expected project form") };
        assert_eq!(form.body["repository"], "git@example.test:repo");
        form.body["name"] = json!("Umbenannt");
        form.body["key"] = json!("new");
        let runner = app.snapshot.as_ref().unwrap().runners[0].id;
        form.body["runner_mapping"] = json!(ProjectRunnerMapping::Runner(runner));
        let request = form.project_request(&app).unwrap();
        assert_eq!(request["name"], "Umbenannt");
        assert_eq!(request["key"], "NEW");
        assert!(request["repository"].is_null());
        assert!(request["base_branch"].is_null());
        assert!(request.get("profile").is_none());
        assert!(request.get("runner_mapping").is_none());
        form.persist(&mut app);
        app.project_editor(Some(&project));
        assert!(matches!(&app.dialog, Some(Dialog::Form(form)) if form.body["name"] == "Umbenannt"));
    }

    #[test]
    fn retired_runner_mapping_only_form_cannot_be_submitted() {
        let app = crate::tests::fixture();
        let project = app.project().unwrap();
        let runner = app.snapshot.as_ref().unwrap().runners[0].id;
        let Dialog::Form(form) = Dialog::form(
            "Runner-Zuordnung",
            "",
            "PATCH",
            format!("/v1/projects/{}", project.id),
            json!({
                "request_id": RequestId::new(),
                "expected_revision": project.revision,
                "runner_mapping": ProjectRunnerMapping::Runner(runner),
            }),
        ) else { unreachable!() };
        assert!(form.project_request(&app).is_err());
    }

    #[test]
    fn answers_validate_choices_unicode_and_limits() {
        assert!(validate_field(
            &json!({"type":"string","required":true,"minLength":2}),
            &json!("界界")
        )
        .is_ok());
        assert!(validate_field(&json!({"type":"string","required":true}), &json!("")).is_err());
        assert!(validate_field(&json!({"type":"integer","minimum":1}), &json!(0)).is_err());
        assert!(validate_field(
            &json!({"type":"multiselect","minItems":1,"options":[{"value":"a"}]}),
            &json!(["b"])
        )
        .is_err());
        assert!(!field_enabled(
            &json!({"when":[{"key":"x","op":"eq","value":true}]}),
            &BTreeMap::new()
        ));
    }
    #[test]
    fn long_text_pages_reconstruct_every_unicode_byte() {
        let text = "Grüße 界 🦀\n".repeat(10000);
        let reconstructed = (0..text.len().div_ceil(16 * 1024))
            .map(|p| text_page(&text, p))
            .collect::<String>();
        assert_eq!(reconstructed, text);
    }

    #[test]
    fn new_local_copy_validation_does_not_modify_existing_content() {
        let directory = tempfile::tempdir().unwrap();
        let empty = directory.path().join("empty");
        std::fs::create_dir(&empty).unwrap();
        assert!(validate_new_copy_path(empty.to_str().unwrap()).is_ok());
        assert!(!empty.join(".git").exists());
        let new = directory.path().join("new");
        assert!(validate_new_copy_path(new.to_str().unwrap()).is_ok());
        assert!(!new.exists());
        std::fs::write(empty.join("keep.txt"), b"user content").unwrap();
        assert!(validate_new_copy_path(empty.to_str().unwrap()).is_err());
        assert_eq!(std::fs::read(empty.join("keep.txt")).unwrap(), b"user content");
        assert!(validate_new_copy_path("relative").is_err());
    }
}
