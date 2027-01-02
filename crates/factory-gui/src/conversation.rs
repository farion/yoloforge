//! A native CLI-style transcript, not an archive-card inspector or terminal emulator.
mod file_menu;
mod markdown_table;
use file_menu::FileAction;
mod factory_prompt;
mod markdown_prepare;
mod native_blocks;
mod navigation;
mod orchestrator_title;
mod subagent_results;
#[cfg(test)]
#[path = "../tests/unit/conversation/subagent_results.rs"]
mod subagent_results_tests;
pub(crate) use navigation::{
    native_status, navigation_controls, navigation_key, NavigationAction, NavigationControls,
};
#[cfg(test)]
#[path = "../tests/unit/conversation/shell_lifetimes.rs"]
mod shell_lifetimes;
use crate::{
    app::{App, AMBER, BLUE, GREEN, MUTED, PETROL, PURPLE, RED},
    design,
    model::timestamp,
    patch_view,
};

use egui::{self, Color32, FontFamily, FontId, RichText};
use egui_commonmark::CommonMarkCache;
use factory_core::*;
use serde_json::Value;
use std::ops::Range;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

// A transcript has one scrollable document. Dialog text sections must not
// silently turn each long native message into a separate 16-KiB paged view.
fn read_text(ui: &mut egui::Ui, text: &str, monospace: bool) {
    let text = if monospace {
        RichText::new(text).monospace()
    } else {
        RichText::new(text)
    };
    ui.add(egui::Label::new(text).wrap().selectable(true));
}

fn json_read(ui: &mut egui::Ui, value: &Value) {
    read_text(
        ui,
        &serde_json::to_string_pretty(value).unwrap_or_default(),
        true,
    );
}

pub const TEXT: Color32 = Color32::from_rgb(223, 225, 229);
pub const EMPHASIS: Color32 = Color32::from_rgb(245, 173, 70);
pub const CLI_FONT_SIZE: f32 = 14.0;
pub(crate) const SURFACE_INSET: egui::Margin = egui::Margin::symmetric(10, 8);
const TRANSCRIPT_TEXT_INSET: egui::Margin = egui::Margin::symmetric(22, 0);
const TOOL_BACKGROUND: Color32 = Color32::from_rgb(33, 36, 42);
const FACTORY_FAILURE_BACKGROUND: Color32 = Color32::from_rgb(29, 24, 29);
const TOOL_CALL: Color32 = Color32::from_rgb(183, 188, 197);
const TOOL_OUTPUT: Color32 = Color32::from_rgb(145, 151, 161);
const USER_BACKGROUND: Color32 = Color32::from_rgb(30, 35, 43);
const USER_MARKER_WIDTH: f32 = 6.0;
const FACTORY_BACKGROUND: Color32 = Color32::from_rgb(20, 42, 46);

pub(crate) fn transcript_text<R>(
    ui: &mut egui::Ui,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Frame::new()
        .inner_margin(TRANSCRIPT_TEXT_INSET)
        .show(ui, content)
}

pub(crate) fn session_surface(
    ui: &mut egui::Ui,
    height: f32,
    contents: impl FnOnce(&mut egui::Ui),
) {
    let (_, bounds) = ui.allocate_space(egui::vec2(ui.available_width(), height.max(0.0)));
    let mut session = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("session-body")
            .max_rect(bounds),
    );
    session.shrink_clip_rect(bounds);
    session.painter().rect_filled(bounds, 0, Color32::BLACK);
    contents(&mut session);
}

pub(crate) fn loading_spinner(ui: &egui::Ui, viewport: egui::Rect) {
    let visible = viewport.intersect(ui.clip_rect());
    if !visible.is_positive() || !visible.is_finite() {
        return;
    }
    let size = 32.0_f32.min(visible.width()).min(visible.height());
    if size <= 4.0 {
        return;
    }
    let rect = egui::Rect::from_center_size(visible.center(), egui::Vec2::splat(size));
    ui.interact(
        rect,
        ui.id().with("transcript-loading"),
        egui::Sense::hover(),
    )
    .widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::ProgressIndicator,
            ui.is_enabled(),
            crate::tr!("Wird geladen …"),
        )
    });
    crate::skeleton::paint(ui, visible.shrink(16.0), crate::skeleton::Kind::History);
    #[cfg(test)]
    ui.data_mut(|d| d.insert_temp(egui::Id::new("test-transcript-spinner"), (visible, rect)));
}

pub(crate) fn factory_order_block<R>(
    ui: &mut egui::Ui,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    factory_block(ui, false, content)
}

pub(crate) fn factory_handoff_block<R>(
    ui: &mut egui::Ui,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    factory_block(ui, true, content)
}

fn factory_block<R>(
    ui: &mut egui::Ui,
    right: bool,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let width = ui.available_width();
    let background = ui.painter().add(egui::epaint::Shape::Noop);
    let block = egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(12, 4))
        .show(ui, |ui| {
            ui.set_min_width((width - 24.0).max(1.0));
            content(ui)
        });
    paint_factory_background(ui, background, block.response.rect, right);
    block
}
fn paint_factory_background(
    ui: &egui::Ui,
    background: egui::layers::ShapeIdx,
    rect: egui::Rect,
    right: bool,
) {
    let marker = if right {
        egui::Rect::from_min_max(
            egui::pos2(
                (rect.right() - USER_MARKER_WIDTH).max(rect.left()),
                rect.top(),
            ),
            rect.right_bottom(),
        )
    } else {
        egui::Rect::from_min_size(
            rect.left_top(),
            egui::vec2(USER_MARKER_WIDTH.min(rect.width()), rect.height()),
        )
    };
    ui.painter().set(
        background,
        egui::Shape::Vec(vec![
            egui::Shape::rect_filled(rect, 0, FACTORY_BACKGROUND),
            egui::Shape::rect_filled(marker, 0, PETROL),
        ]),
    );
}
pub(crate) const PENDING_PROMPT_MARKER: Color32 = Color32::from_gray(128);
/// Factory activity is not a prompt: no provenance panel or timestamp heading.
pub(crate) fn factory_action(ui: &mut egui::Ui, message: &str, log: Option<&str>) {
    factory_action_colored(ui, message, log, PETROL);
}

pub(crate) fn factory_action_colored(
    ui: &mut egui::Ui,
    message: &str,
    log: Option<&str>,
    color: Color32,
) {
    factory_event_row(ui, message, log, color, None);
}

pub(crate) fn factory_event_row(
    ui: &mut egui::Ui,
    message: &str,
    log: Option<&str>,
    color: Color32,
    link: Option<&str>,
) -> bool {
    ui.horizontal_top(|ui| {
        let (icon, hint) = if color == PURPLE {
            (
                egui_phosphor::regular::USER,
                crate::tr!("Nutzeraktion erforderlich"),
            )
        } else {
            (egui_phosphor::regular::FACTORY, "Factory")
        };
        ui.colored_label(color, icon).on_hover_text(hint);
        ui.vertical(|ui| {
            let title = RichText::new(message).monospace().color(color);
            let clicked = if let Some(hint) = link {
                ui.link(title).on_hover_text(hint).clicked()
            } else {
                ui.add(egui::Label::new(title).wrap().selectable(true));
                false
            };
            if let Some(log) = log {
                ui.add(
                    egui::Label::new(RichText::new(log).monospace().color(color))
                        .wrap()
                        .selectable(true),
                );
            }
            clicked
        })
        .inner
    })
    .inner
}
const QUESTION_BACKGROUND: Color32 = Color32::from_rgb(17, 20, 25);
const QUESTION_MARKER: Color32 = Color32::from_gray(47);
const QUESTION_MARKER_WIDTH: f32 = 3.0;

#[derive(Clone)]
pub(crate) struct SubmittedPrompt {
    text: String,
    attachments: Vec<String>,
    images: Arc<Vec<PromptImage>>,
    image_namespace: egui::Id,
    pub native_message_id: Option<String>,
    pub steering: Option<(CommandId, RequestId)>,
    /// Provenance for ordering provisional input with its own result receipt.
    pub execution: Option<CommandId>,
    pub transferring: bool,
}

fn paint_marked_background(
    ui: &egui::Ui,
    background: egui::layers::ShapeIdx,
    rect: egui::Rect,
    fill: Color32,
    marker: Color32,
    marker_width: f32,
) {
    ui.painter().set(
        background,
        egui::epaint::Shape::Vec(vec![
            egui::epaint::Shape::rect_filled(rect, 0, fill),
            egui::epaint::Shape::rect_filled(
                egui::Rect::from_min_size(
                    rect.left_top(),
                    egui::vec2(marker_width.min(rect.width()), rect.height()),
                ),
                0,
                marker,
            ),
        ]),
    );
}

#[derive(Clone)]
pub(crate) enum TranscriptRow {
    Message(CommandId, std::sync::Arc<ArchivedMessage>),
    Question(Question),
    Factory(crate::project_merger_view::TimelineStep),
}

/// Cache presentation work, not painted widgets. Source Arcs are immutable:
/// comparing their identity avoids scanning/copying potentially huge tool output
/// on every animation frame. Keep the snapshot weak so inactive tabs do not
/// retain obsolete application snapshots.
#[derive(Clone, Default)]
pub(crate) struct TranscriptCache {
    snapshot: Option<std::sync::Weak<factory_protocol::Snapshot>>,
    sources: Vec<(CommandId, Arc<ArchivedMessage>)>,
    positions: BTreeMap<String, u64>,
    questions: BTreeMap<QuestionId, Question>,
    context: Option<(CommandId, Option<CommandId>, Option<TicketId>, bool)>,
    rows: Arc<Vec<TranscriptRow>>,
    projection: Option<Arc<Projection>>,
    append_base: Option<Arc<Projection>>,
    last_layout_revision: Option<u64>,
}

// Keep borrowed tool JSON and activity groups tied to their immutable source
// without cloning tool outputs or extending any references by hand.
#[derive(yoke::Yokeable)]
struct Projected<'a>(Vec<DisplayRow<'a>>);

pub(crate) struct Projection {
    display: yoke::Yoke<Projected<'static>, Arc<Vec<TranscriptRow>>>,
    pub revision: u64,
}

impl Projection {
    pub fn display(&self) -> &[DisplayRow<'_>] {
        &self.display.get().0
    }

    pub fn live_tail<'a>(&self, rows: &'a Arc<Vec<TranscriptRow>>) -> Option<DisplayRow<'a>> {
        // Only update_tail can retain a projection while replacing its source.
        (!Arc::ptr_eq(self.display.backing_cart(), rows))
            .then(|| DisplayRow::Original(rows.last().unwrap()))
    }
}

pub(crate) enum DisplayRow<'a> {
    Original(&'a TranscriptRow),
    MessageSlice(CommandId, &'a Arc<ArchivedMessage>, Range<usize>, bool),
    Activity(Vec<Activity<'a>>),
    Reasoning(&'a Arc<ArchivedMessage>, &'a str),
}

pub struct Activity<'a> {
    command: CommandId,
    entry: &'a ArchivedMessage,
    part: Option<usize>,
    value: &'a Value,
    kind: ActivityKind,
    turn_complete: bool,
    background_running: bool,
    background_result: Option<&'a Value>,
    merged: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActivityKind {
    Read,
    Command,
    Edit,
    Tool,
    Instruction,
}

// A step ending in tool-calls is not a turn ending. Idle markers (including
// presentation-folded ones) also cover failures and interrupted turns.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TaskStatus {
    Running,
    Waiting,
    Succeeded,
    Failed,
}

const ACTIVITY_RING: [(f32, f32); 6] = [
    (0.0, 0.0),
    (1.0, 0.0),
    (1.0, 1.0),
    (1.0, 2.0),
    (0.0, 2.0),
    (0.0, 1.0),
];
const ACTIVITY_TICK_MS: u64 = 100;

pub(crate) struct WorkingIndicator(egui::Painter, egui::Response, bool);

// Draw after interaction with the composer and transcript, so an answer can
// start the wave in the same frame even when its button is in the transcript.

pub(crate) struct ExecutionOutcome {
    label: &'static str,
    color: Color32,
    fallback: Option<String>,
    pub(crate) factory_failure: bool,
    hide_label: bool,
}

#[derive(Debug, PartialEq)]
pub enum Part<'a> {
    Text(&'a str),
    Reasoning(&'a str),
    HiddenReasoning,
    Tool(&'a Value),
    Other(&'a Value),
}

const LOG_INSET: i8 = 22;

#[derive(Clone, Copy)]
pub(crate) struct TranscriptSelection {
    anchor: f32,
    end: f32,
}

// The button overlays the block, so hovering neither reflows text nor changes
// the measured height of a virtual row.

const MAX_MARKDOWN_BYTES: usize = 64 * 1024;

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/conversation/support/is_prompt_markdown.rs"
));

const MAX_HIGHLIGHT_BYTES: usize = 16 * 1024;

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/conversation/support/markdown_needs_plain_wrap.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/conversation/support/message.rs"
));

/// Project painted transcript text instead of maintaining a second set of
/// Markdown, tool, and message formatting rules for the Overview.
#[derive(Clone, Debug)]
pub(crate) struct PreviewLine {
    pub job: egui::text::LayoutJob,
    pub active: bool,
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/conversation/support/archived_tool_row.rs"
));

struct ToolPreview {
    remaining: Option<(usize, usize)>,
    cut: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct ToolSelection {
    command: CommandId,
    message: Option<String>,
    sequence: Option<u64>,
    index: Option<usize>,
    call_id: Option<String>,
}

#[derive(Clone, Default)]
struct ToolDetailAnchor {
    section: String,
    y: f32,
}

#[derive(Clone, Default)]
struct ToolDetailLayout {
    prior: Option<ToolDetailAnchor>,
    next: Option<ToolDetailAnchor>,
    delta: f32,
}

pub(crate) type FilePreviewResult =
    std::sync::Arc<std::sync::Mutex<Option<Result<factory_protocol::file_preview::Preview, ()>>>>;

#[derive(Clone)]
struct FilePreviewDialog {
    target: String,
    command: CommandId,
    request: RequestId,
    generation: u64,
    result: FilePreviewResult,
}

#[derive(Clone, Copy)]
struct AttachmentSource<'a>(&'a Arc<ArchivedMessage>);

struct PreparedArchiveAttachments {
    // Retaining the immutable source also prevents reuse of its cache-key address.
    _source: Arc<ArchivedMessage>,
    files: Vec<ArchiveFile>,
    images: Vec<Option<PromptImage>>,
}

#[derive(Default)]
struct AttachmentComputer;

type AttachmentCache = egui::cache::FrameCache<Arc<PreparedArchiveAttachments>, AttachmentComputer>;

#[cfg(test)]
#[path = "../tests/unit/conversation/tests.rs"]
mod tests;

#[path = "conversation/execution_metadata.rs"]
mod execution_metadata;
#[cfg(test)]
#[path = "../tests/unit/conversation/render_cache.rs"]
mod render_cache;
#[cfg(test)]
#[path = "../tests/unit/conversation/snapshot_memory.rs"]
mod snapshot_memory;

#[path = "conversation/activity_groups.rs"]
mod activity_groups;
#[path = "conversation/attachments.rs"]
mod attachments;
#[path = "conversation/factory_steps.rs"]
mod factory_steps;
#[path = "conversation/history.rs"]
mod history;
#[path = "conversation/markdown_rendering.rs"]
mod markdown_rendering;
#[path = "conversation/message_content.rs"]
mod message_content;
#[path = "conversation/native_messages.rs"]
mod native_messages;
#[path = "conversation/ordering.rs"]
mod ordering;
#[path = "conversation/outcomes.rs"]
mod outcomes;
#[path = "conversation/previews.rs"]
mod previews;
#[path = "conversation/questions.rs"]
mod questions;
#[path = "conversation/selection.rs"]
mod selection;
#[path = "conversation/submitted_prompts.rs"]
mod submitted_prompts;
#[path = "conversation/tool_details.rs"]
mod tool_details;
#[path = "conversation/tools.rs"]
mod tools;
pub use activity_groups::activity_group;
pub(crate) use activity_groups::task_body;
pub(crate) use activity_groups::task_header;
pub(crate) use activity_groups::task_status_header;
use attachments::attachments;
#[cfg(test)]
use attachments::open_file_preview;
#[cfg(test)]
use attachments::prepared_archive_attachments;
pub(crate) use attachments::show_file_preview;
use factory_steps::activity_block;
pub(crate) use factory_steps::factory_step;
pub(crate) use factory_steps::factory_step_log;
pub(crate) use factory_steps::intent_log_step;
use factory_steps::native_activity;
use factory_steps::native_activity_with_execution;
pub(crate) use factory_steps::open_factory_log_dialog;
use factory_steps::open_transcript_dialog;
pub(crate) use factory_steps::show_transcript_dialog;
use factory_steps::transcript_block;
pub(crate) use history::archived_tool;
pub(crate) use history::automation_message_time;
pub(crate) use history::interleave_factory_steps;
pub(crate) use history::project_script_command;
pub(crate) use history::project_script_steps;
#[cfg(test)]
pub use history::transcript_rows;
pub(crate) use history::transcript_rows_for_sources;
pub(crate) use history::transcript_rows_with_history;
use markdown_rendering::code_block;
use markdown_rendering::has_markdown_formatting;
use markdown_rendering::is_json_document;
pub(crate) use markdown_rendering::markdown;
use markdown_rendering::markdown_code_blocks;
use markdown_rendering::markdown_without_images;
use markdown_rendering::prompt_text;
use markdown_rendering::prompt_text_with_links;
use markdown_rendering::read_activity_output;
use markdown_rendering::read_code_with_limit;
#[cfg(test)]
use markdown_rendering::render_markdown;
use markdown_rendering::render_markdown_links;
use message_content::background_shell_result;
use message_content::design_error_line;
use message_content::message_content;
#[cfg(test)]
use message_content::publication_notice;
pub(crate) use native_messages::command_completion_footer;
#[cfg(test)]
pub(crate) use native_messages::direct_action;
pub(crate) use native_messages::fold_publication_into_footer;
pub(crate) use native_messages::fold_turn_outcomes;
use native_messages::latest_action_message;
use native_messages::nonblank_string;
pub use native_messages::parts;
pub(crate) use native_messages::reply_actions;
use native_messages::response_footer;
pub use native_messages::tool_input;
pub use native_messages::tool_name;
pub use native_messages::tool_output;
pub(crate) use native_messages::tool_running;
pub use native_messages::tool_status;
use ordering::activity_summary;
use ordering::activity_turn_complete;
use ordering::background_shell_attribute;
use ordering::background_shell_started;
use ordering::background_shell_task_id;
pub use ordering::display_rows;
pub use ordering::display_rows_with_execution;
pub(crate) use ordering::display_rows_with_execution_boundaries;
use ordering::message_identity;
pub use ordering::ordered_messages;
pub(crate) use ordering::restore_manual_prompt_history;
pub(crate) use outcomes::activity_glyph_width;
pub(crate) use outcomes::activity_prefix;
#[cfg(test)]
use outcomes::activity_trail_age;
pub use outcomes::current_turn_ended;
use outcomes::empty_user;
use outcomes::error_message;
pub(crate) use outcomes::execution_outcome;
pub(crate) use outcomes::factory_error;
pub use outcomes::line_height;
pub(crate) use outcomes::paint_activity_spinner;
pub(crate) use previews::history_row_anchor;
pub(crate) use previews::older_history_control;
use previews::preview_activity_id;
pub(crate) use previews::preview_lines;
pub(crate) use previews::restore_history_anchor;
use previews::reviewer_decision;
pub use previews::show_display_row;
use previews::show_reviewer_decision;
use questions::payload_fields;
pub use questions::question;
pub(crate) use questions::question_with_composer;
use selection::copy_block;
use selection::log_line;
pub(crate) use selection::settle_transcript_end;
pub use selection::transcript_style;
pub(crate) use selection::{transcript_scroll_area, transcript_surface};
pub(crate) use tool_details::show_tool_dialog;
use tool_details::tool_detail_section;
use tool_details::tool_details_link;
use tool_details::tool_dialog_id;
use tools::compact_activity_row;
use tools::pretty_json_text;
#[cfg(test)]
use tools::render_tool_row;
use tools::render_tool_row_active;
use tools::tool_heading;
pub(crate) use tools::tool_row;
