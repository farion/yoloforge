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
use std::time::Duration;

pub(crate) const ABOUT_GITHUB: &str = "https://github.com/farion/yoloforge";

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
    RemoveLocalRunner {
        id: RunnerId,
        name: String,
    },
    RestartLocalRunner {
        id: RunnerId,
        name: String,
    },
    RestartOfflineIntent {
        ticket: TicketId,
        revision: Revision,
        summary: String,
    },
    RunnerDetails(Box<RunnerEditor>),
    RemoveOfflineTask(RequestId),
    Task(Box<TaskDialog>),
    TaskQueue(Box<TaskDialog>),
    IntentHistory {
        task: Box<TaskDialog>,
    },
    TaskEditing {
        id: TicketId,
        request: u64,
        enqueue: bool,
    },
    Form(FormDialog),
    SessionOptions(crate::directs::OptionsDialog),
    ProjectSettings(Box<crate::project_settings::ProjectSettings>),
    LocalCopy {
        project: ProjectId,
        confirm_remove: bool,
    },
    FactorySettings,
    ModelSetupRequired,
    ModelDefaultsConfigured {
        model: String,
    },
    Read {
        title: String,
        request: u64,
        path: String,
    },
}

pub(crate) struct ImagePreview {
    name: String,
    source: crate::image_viewer::Source,
    viewer: crate::image_viewer::ImageViewer,
}

impl ImagePreview {
    pub(crate) fn new(image: PromptImage) -> Self {
        Self {
            name: image.name.clone(),
            source: crate::image_viewer::Source::Attachment(image),
            viewer: Default::default(),
        }
    }

    pub(crate) fn workspace(name: String, command: CommandId, target: String, app: &App) -> Self {
        Self {
            name,
            source: app.backend.workspace_image_source(command, target),
            viewer: Default::default(),
        }
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, app: &mut App) -> bool {
        let frame = egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING);
        let size = design::dialog_content_size(ctx.content_rect().size());
        let modal = egui::Modal::new(egui::Id::new("factory-image-preview")).frame(frame);
        let response = modal.show(ctx, |ui| {
            ui.set_width(size.x);
            let top = ui.cursor().top();
            let close = design::dialog_header(ui, &self.name);
            let mut close_button_clicked = false;
            ui.horizontal_wrapped(|ui| {
                if crate::backend::workspace_file::media_extension(&self.name).is_some()
                    && ui.button(crate::tr!("Extern öffnen")).clicked()
                {
                    app.backend.open_external(self.source.clone());
                }
                if ui
                    .link(crate::tr!("Originaldatei herunterladen …"))
                    .clicked()
                {
                    match &self.source {
                        crate::image_viewer::Source::Attachment(image) => app
                            .backend
                            .save_input_file(image.name.clone(), image.data.clone()),
                        crate::image_viewer::Source::Workspace {
                            command, target, ..
                        } => app.backend.save_workspace_file(*command, target.clone()),
                    }
                }
                let close_button = ui.button(crate::tr!("Schließen"));
                #[cfg(test)]
                ctx.data_mut(|d| {
                    d.insert_temp(egui::Id::new("test-image-preview-close"), close_button.rect)
                });
                close_button_clicked = close_button.clicked();
            });
            if let Some(error) = self.viewer.prepare(ui, &self.source) {
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height((size.y - (ui.cursor().top() - top)).max(1.0))
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(error).color(crate::app::RED))
                                .wrap(),
                        );
                    });
                return close.clicked() || close_button_clicked;
            }
            ui.small(crate::tr!(
                "Ziehen/Scrollen: verschieben · Strg/Cmd+Mausrad: Zoom"
            ));
            ui.separator();
            // Measure actual controls, including wrapped rows. Only the image
            // consumes the remainder; actions never grow beyond the viewport.
            let height = (size.y - (ui.cursor().top() - top)).max(1.0);
            self.viewer.show(ui, egui::vec2(size.x, height));
            close.clicked() || close_button_clicked
        });
        #[cfg(test)]
        ctx.data_mut(|d| {
            d.insert_temp(
                egui::Id::new("test-image-preview-bounds"),
                response.response.rect,
            )
        });
        response.inner || response.should_close()
    }
}
mod dependencies;
pub struct TaskDialog {
    choices: crate::model_settings::Load<Vec<IntentDependency>>,
    dependency_search: String,
    pub(crate) direct_action: Option<(String, CommandId, String)>,
    pub(crate) direct_conversion: Option<(CommandId, Option<CommandId>, bool)>,
    pub(crate) advanced: bool,
    pub(crate) local_task: Option<RequestId>,
    local_done: bool,
    session_prompt: bool,
    pub read_only: bool,
    pub payloads_complete: bool,
    pub id: RequestId,
    image_keys: Vec<String>,
    pub(crate) preparing_attachments: BTreeMap<RequestId, String>,
    focused: bool,
    pub draft: TaskDraft,
    pub(crate) restoring_draft: bool,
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
    clipboard_images: Vec<crate::persistence::ClipboardImageAlternative>,
}
pub struct FormDialog {
    pub(crate) follow_up_archive: Option<(String, CommandId)>,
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

#[derive(Default)]
pub(crate) struct SessionPromptFooter {
    pub(crate) runner_offline: bool,
    pub(crate) navigation_root: Option<CommandId>,
    pub(crate) interrupt_hint: bool,
    offer_delivery: bool,
    intent_delivery: bool,
    delivery: Option<PromptDelivery>,
    pub(crate) details: String,
    pub(crate) status: Option<(std::borrow::Cow<'static, str>, egui::Color32)>,
    pub(crate) sync_status: Option<(String, egui::Color32)>,
    pub(crate) discussion: Option<(CommandId, Option<&'static str>)>,
    pub(crate) discussion_action: Option<DiscussionAction>,
    offer_attachments: bool,
    question_images: bool,
    question_images_blocked: Option<&'static str>,
    pick_attachments: bool,
    indicator: Option<crate::conversation::WorkingIndicator>,
}

// Keep predefined selections and the custom draft independent, even when the
// custom text is identical to one of the option values.

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/dialogs/support/impl_FormDialog.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/dialogs/support/local_project_branch.rs"
));

#[cfg(test)]
#[path = "../tests/unit/dialogs/tests.rs"]
mod tests;

mod constructors;
#[path = "dialogs/form_submission.rs"]
mod form_submission;
#[path = "dialogs/management.rs"]
mod management;
#[path = "dialogs/onboarding.rs"]
mod onboarding;
#[path = "dialogs/presentation.rs"]
mod presentation;
mod project_delete;
#[path = "dialogs/project_forms.rs"]
mod project_forms;
#[path = "dialogs/project_usage.rs"]
mod project_usage;
#[path = "dialogs/prompt_bar.rs"]
mod prompt_bar;
#[path = "dialogs/question_answers.rs"]
mod question_answers;
#[path = "dialogs/question_fields.rs"]
mod question_fields;
#[path = "dialogs/readers.rs"]
mod readers;
#[path = "dialogs/session_prompt.rs"]
mod session_prompt;
#[path = "dialogs/session_questions.rs"]
mod session_questions;
#[path = "dialogs/task_editor.rs"]
mod task_editor;
#[path = "dialogs/task_history.rs"]
mod task_history;
#[path = "dialogs/task_submission.rs"]
mod task_submission;
use management::current_revision;
use management::management_editor;
pub(crate) use management::read_content;
use management::structured_editor;
use onboarding::factory_dialog_header;
use onboarding::onboarding_tile;
use onboarding::show_about;
use project_usage::history_line;
use project_usage::is_project_usage;
use project_usage::project_usage_summary;
use project_usage::show_local_copy;
use project_usage::usage_load_failed;
use prompt_bar::session_delivery_shortcut;
#[cfg(test)]
pub(crate) use prompt_bar::session_prompt_bar;
use prompt_bar::session_prompt_bar_with_action;
pub(crate) use prompt_bar::waiting_session_prompt;
pub(crate) use question_answers::answer_text;
pub(crate) use question_answers::question_answer_text;
use question_fields::field_enabled;
use question_fields::permission_options;
use question_fields::question_field;
use question_fields::question_field_heading;
use question_fields::question_option;
use question_fields::question_option_label;
use question_fields::save_custom_choice;
use question_fields::single_choice_edit_blocker;
use question_fields::single_choice_options;
use question_fields::single_choice_radios;
use question_fields::single_choice_selection;
use question_fields::single_choice_text;
use question_fields::text_page;
pub use question_fields::validate_field;
pub(crate) use readers::is_project_update;
pub use readers::json_read;
pub use readers::read_text;
pub(crate) use readers::same_form_body;
use readers::validate_import_path;
use readers::validate_new_copy_path;
pub(crate) use session_questions::inline_question_answer;
pub(crate) use session_questions::session_question_controls;
pub(crate) use session_questions::session_question_fields;
pub(crate) use session_questions::session_question_prompt;
