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



#[derive(Default)]
pub(crate) struct SessionPromptFooter {
    pub(crate) navigation_root: Option<CommandId>,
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

// Keep predefined selections and the custom draft independent, even when the
// custom text is identical to one of the option values.

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/dialogs/support/impl_FormDialog.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/dialogs/support/local_project_branch.rs"));

#[cfg(test)]
#[path = "../tests/unit/dialogs/tests.rs"]
mod tests;

#[path = "dialogs/onboarding.rs"]
mod onboarding;
#[path = "dialogs/presentation.rs"]
mod presentation;
#[path = "dialogs/project_usage.rs"]
mod project_usage;
#[path = "dialogs/session_prompt.rs"]
mod session_prompt;
#[path = "dialogs/task_history.rs"]
mod task_history;
#[path = "dialogs/task_editor.rs"]
mod task_editor;
#[path = "dialogs/task_submission.rs"]
mod task_submission;
#[path = "dialogs/question_answers.rs"]
mod question_answers;
#[path = "dialogs/prompt_bar.rs"]
mod prompt_bar;
#[path = "dialogs/session_questions.rs"]
mod session_questions;
#[path = "dialogs/project_forms.rs"]
mod project_forms;
#[path = "dialogs/form_submission.rs"]
mod form_submission;
#[path = "dialogs/readers.rs"]
mod readers;
#[path = "dialogs/question_fields.rs"]
mod question_fields;
#[path = "dialogs/management.rs"]
mod management;
use onboarding::factory_dialog_header;
use onboarding::onboarding_tile;
use onboarding::show_about;
use project_usage::show_local_copy;
use project_usage::is_project_usage;
use project_usage::usage_load_failed;
use project_usage::project_usage_summary;
use project_usage::history_line;
pub(crate) use question_answers::answer_text;
pub(crate) use question_answers::question_answer_text;
use prompt_bar::session_delivery_shortcut;
pub(crate) use prompt_bar::waiting_session_prompt;
pub(crate) use prompt_bar::session_prompt_bar;
use prompt_bar::session_prompt_bar_with_action;
pub(crate) use session_questions::session_question_fields;
pub(crate) use session_questions::session_question_controls;
pub(crate) use session_questions::session_question_prompt;
pub(crate) use session_questions::inline_question_answer;
pub(crate) use readers::is_project_update;
use readers::validate_new_copy_path;
use readers::validate_import_path;
pub(crate) use readers::same_form_body;
pub use readers::json_read;
pub use readers::read_text;
use question_fields::text_page;
use question_fields::field_enabled;
use question_fields::permission_options;
use question_fields::question_option;
use question_fields::single_choice_options;
use question_fields::question_option_label;
use question_fields::single_choice_selection;
use question_fields::single_choice_radios;
use question_fields::single_choice_text;
use question_fields::single_choice_edit_blocker;
use question_fields::save_custom_choice;
use question_fields::question_field_heading;
use question_fields::question_field;
pub use question_fields::validate_field;
use management::structured_editor;
use management::management_editor;
pub(crate) use management::read_content;
use management::current_revision;

pub(crate) use prompt_bar::prompt_delivery_choices;

pub(crate) use management::devices;
