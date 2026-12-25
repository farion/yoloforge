//! A native CLI-style transcript, not an archive-card inspector or terminal emulator.
mod markdown_table;
mod markdown_prepare;
mod native_blocks;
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
use std::{borrow::Cow, collections::{BTreeMap, BTreeSet}, sync::Arc};
use std::ops::Range;

// A transcript has one scrollable document. Dialog text sections must not
// silently turn each long native message into a separate 16-KiB paged view.
fn read_text(ui: &mut egui::Ui,text: &str,monospace: bool) {
    let text=if monospace {RichText::new(text).monospace()} else {RichText::new(text)};
    ui.add(egui::Label::new(text).wrap().selectable(true));
}

fn json_read(ui: &mut egui::Ui,value: &Value) {
    read_text(ui,&serde_json::to_string_pretty(value).unwrap_or_default(),true);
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

pub(crate) fn transcript_text<R>(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    egui::Frame::new().inner_margin(TRANSCRIPT_TEXT_INSET).show(ui, content)
}

pub(crate) fn session_surface(ui: &mut egui::Ui, height: f32, contents: impl FnOnce(&mut egui::Ui)) {
    let (_, bounds) = ui.allocate_space(egui::vec2(ui.available_width(), height.max(0.0)));
    let mut session = ui.new_child(egui::UiBuilder::new().id_salt("session-body").max_rect(bounds));
    session.shrink_clip_rect(bounds);
    session.painter().rect_filled(bounds, 0, Color32::BLACK);
    contents(&mut session);
}

pub(crate) fn loading_spinner(ui: &egui::Ui, viewport: egui::Rect) {
    let visible = viewport.intersect(ui.clip_rect());
    if !visible.is_positive() || !visible.is_finite() { return; }
    let size = 32.0_f32.min(visible.width()).min(visible.height());
    if size <= 4.0 { return; }
    let rect = egui::Rect::from_center_size(visible.center(), egui::Vec2::splat(size));
    ui.interact(rect, ui.id().with("transcript-loading"), egui::Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ProgressIndicator, ui.is_enabled(), crate::tr!("Wird geladen …")));
    crate::skeleton::paint(ui, visible.shrink(16.0), crate::skeleton::Kind::History);
    #[cfg(test)]
    ui.data_mut(|d| d.insert_temp(egui::Id::new("test-transcript-spinner"), (visible, rect)));
}

pub(crate) fn factory_order_block<R>(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    factory_block(ui, false, content)
}

pub(crate) fn factory_handoff_block<R>(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    factory_block(ui, true, content)
}

fn factory_block<R>(ui: &mut egui::Ui, right: bool, content: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    let width = ui.available_width();
    let background = ui.painter().add(egui::epaint::Shape::Noop);
    let block = egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 4)).show(ui, |ui| {
        ui.set_min_width((width - 24.0).max(1.0));
        content(ui)
    });
    paint_factory_background(ui, background, block.response.rect, right);
    block
}
fn paint_factory_background(ui: &egui::Ui, background: egui::layers::ShapeIdx, rect: egui::Rect, right: bool) {
    let marker = if right {
        egui::Rect::from_min_max(egui::pos2((rect.right() - USER_MARKER_WIDTH).max(rect.left()), rect.top()), rect.right_bottom())
    } else {
        egui::Rect::from_min_size(rect.left_top(), egui::vec2(USER_MARKER_WIDTH.min(rect.width()), rect.height()))
    };
    ui.painter().set(background, egui::Shape::Vec(vec![
        egui::Shape::rect_filled(rect, 0, FACTORY_BACKGROUND),
        egui::Shape::rect_filled(marker, 0, PETROL),
    ]));
}
pub(crate) const PENDING_PROMPT_MARKER: Color32 = Color32::from_gray(128);
/// Factory activity is not a prompt: no provenance panel or timestamp heading.
pub(crate) fn factory_action(ui:&mut egui::Ui,message:&str,log:Option<&str>) {
    ui.horizontal_top(|ui|{
        ui.colored_label(MUTED,egui_phosphor::regular::FACTORY).on_hover_text("Factory");
        ui.vertical(|ui|{
            ui.add(egui::Label::new(RichText::new(message).monospace().color(MUTED)).wrap().selectable(true));
            if let Some(log)=log {
                ui.add(egui::Label::new(RichText::new(log).monospace().color(MUTED)).wrap().selectable(true));
            }
        });
    });
}
const QUESTION_BACKGROUND: Color32 = Color32::from_rgb(17, 20, 25);
const QUESTION_MARKER: Color32 = Color32::from_gray(47);
const QUESTION_MARKER_WIDTH: f32 = 3.0;

#[derive(Clone)]
pub(crate) struct SubmittedPrompt {
    text: String,
    attachments: Vec<String>,
    images: Arc<Vec<PromptImage>>,
    pub native_message_id: Option<String>,
    pub steering: Option<(CommandId, RequestId)>,
    /// Provenance for ordering provisional input with its own result receipt.
    pub execution: Option<CommandId>,
}

impl SubmittedPrompt {
    pub(crate) fn new<'a>(text: &str, names: impl Iterator<Item = &'a str>) -> Self {
        Self { text: text.into(), attachments: names.map(str::to_owned).collect(), images: Arc::default(), native_message_id: None, steering: None, execution: None }
    }

    pub(crate) fn from_inputs(text: &str, images: &[PromptImage], files: &[PromptFile]) -> Self {
        let mut prompt = Self::new(text, files.iter().map(|file| file.name.as_str()));
        for image in images {
            if image.data.is_empty() {
                prompt.attachments.push(image.name.clone());
            } else {
                Arc::make_mut(&mut prompt.images).push(image.clone());
            }
        }
        prompt
    }

    pub(crate) fn from_agent(spec: &AgentSpec) -> Self {
        Self::from_inputs(spec.user_prompt.as_ref().filter(|text| !text.trim().is_empty()).unwrap_or(&spec.prompt),
            &spec.images, &spec.files)
    }

    pub(crate) fn from_intent_input(input: &factory_protocol::intent_history::Input) -> Self {
        let mut prompt = Self::from_inputs(&input.prompt, &input.images, &[]);
        prompt.attachments.extend(input.attachments.iter().cloned());
        prompt
    }

    pub(crate) fn from_request(body: &Value) -> Option<Self> {
        let mut prompt = Self::new(body["prompt"].as_str()?, body["files"].as_array().into_iter().flatten()
            .filter_map(|file| file["name"].as_str()));
        for file in body["images"].as_array().into_iter().flatten() {
            if let (Some(name), Some(mime), Some(data)) = (file["name"].as_str(), file["mime"].as_str(), file["data"].as_str()) {
                if !data.is_empty() {
                    Arc::make_mut(&mut prompt.images).push(PromptImage { name: name.into(), mime: mime.into(), data: data.into() });
                    continue;
                }
            }
            if let Some(name) = file["name"].as_str() { prompt.attachments.push(name.into()); }
        }
        Some(prompt)
    }

    pub(crate) fn show(&self, ui: &mut egui::Ui, app: &mut App, marker: Color32) -> egui::Response {
        if self.text.trim().is_empty() && self.attachments.is_empty() && self.images.is_empty() {
            return ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover());
        }
        let width = ui.available_width();
        let background = ui.painter().add(egui::epaint::Shape::Noop);
        let frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(22, 0)).show(ui, |ui| {
            ui.set_min_width((width - 44.0).max(1.0));
            let height = line_height(ui);
            ui.add_space(height);
            if !self.text.is_empty() { prompt_text(ui, &mut app.markdown_cache, &self.text); }
            if marker == RED {
                ui.label(RichText::new(crate::tr!("Factory konnte den eingereihten Prompt nicht zustellen.")).monospace().color(MUTED));
            }
            for image in self.images.iter() {
                let key = format!("submitted/{:016x}", egui::util::hash((&image.mime, &image.data)));
                transcript_thumbnail(ui, app, key, image);
            }
            for name in &self.attachments {
                ui.colored_label(MUTED, crate::tr!("Anhang: {}", name));
            }
            if let Some(state)=self.steering.and_then(|(command,prompt)|app.snapshot.as_ref()?.prompt_deliveries.iter()
                .find(|s|s.command_id==command && s.prompt_request_id==prompt)).cloned() {
                if matches!(state.actual.as_str(),"preparing"|"queue"|"steer"|"interrupting") {
                    // Bound the row height: with_layout alone centers the controls
                    // in the entire remaining transcript viewport.
                    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(),20.0),
                        egui::Layout::right_to_left(egui::Align::Center),|ui|{
                        let label=match state.actual.as_str() {
                            "interrupting"=>crate::tr!("Unterbrechung angefordert"),
                            "steer"=>crate::tr!("Beim nächsten Schritt"),
                             "preparing" if state.requested == factory_protocol::PromptDelivery::Steer =>
                                 crate::tr!("Beim nächsten Schritt"),
                             _=>crate::tr!("Nach Abschluss"),
                        };
                        ui.label(RichText::new(label).small().color(MUTED));
                        // Always keyboard reachable; pointer hover also highlights
                        // the same native actions instead of text links.
                        for (mode,icon,label) in [
                            (factory_protocol::PromptDelivery::Cancel,egui_phosphor::regular::TRASH,crate::tr!("Prompt zurückziehen")),
                            (factory_protocol::PromptDelivery::Interrupt,egui_phosphor::regular::STOP,crate::tr!("Unterbrechen und senden")),
                            (factory_protocol::PromptDelivery::Steer,egui_phosphor::regular::ARROW_BEND_UP_RIGHT,crate::tr!("Beim nächsten Schritt senden")),
                            (factory_protocol::PromptDelivery::Queue,egui_phosphor::regular::CLOCK,crate::tr!("Nach Abschluss senden")),
                         ] {
                             if mode == factory_protocol::PromptDelivery::Queue && app.snapshot.as_ref().is_some_and(|s|
                                 s.commands.iter().find(|c|c.id==state.command_id).is_some_and(implementer_needs_review_snapshot)) {
                                 continue;
                             }
                            if (mode==factory_protocol::PromptDelivery::Queue && matches!(state.actual.as_str(),"queue"|"preparing"))
                                || (mode==factory_protocol::PromptDelivery::Steer && matches!(state.actual.as_str(),"steer"|"interrupting")) {continue;}
                            let id=ui.make_persistent_id((state.prompt_request_id,mode as u8,"prompt-action"));
                            let (_,rect)=ui.allocate_space(egui::vec2(24.0,20.0));
                            let response=ui.interact(rect,id,if !state.can_change() {egui::Sense::hover()}else{egui::Sense::click()});
                            response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,state.can_change(),label));
                            let focused=ui.memory(|m|m.focused()).is_some_and(|id|
                                (0..4).any(|mode|id==ui.make_persistent_id((state.prompt_request_id,mode as u8,"prompt-action"))));
                            if ui.rect_contains_pointer(ui.min_rect().expand(22.0)) || focused || response.has_focus() {
                                if response.hovered()||response.has_focus() {ui.painter().rect_filled(rect,3.0,design::HOVER_FILL);}
                                ui.painter().text(rect.center(),egui::Align2::CENTER_CENTER,icon,FontId::proportional(15.0),MUTED);
                            }
                            if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(label).clicked() && state.can_change() {
                                let root=app.snapshot.as_ref().and_then(|s|s.commands.iter().find(|c|c.id==state.command_id))
                                    .map(|c|c.session_root());
                                if let Some(root)=root {
                                    app.write(label,"POST",format!("/v1/commands/{root}/prompt-delivery"),
                                        serde_json::json!(factory_protocol::ChangePromptDelivery {
                                            request_id:RequestId::new(),command_id:state.command_id,
                                            prompt_request_id:state.prompt_request_id,delivery:mode}));
                                }
                            }
                        }
                    });
                }
                if let Some(error)=state.error {ui.colored_label(RED,error);}
            }
            ui.add_space(height);
        });
        paint_marked_background(ui, background, frame.response.rect, USER_BACKGROUND, marker, USER_MARKER_WIDTH);
        if !self.text.is_empty() {
            copy_block(ui, &frame.response, || self.text.clone());
        }
        if marker == PENDING_PROMPT_MARKER {
            frame.response.on_hover_text(crate::tr!("Warte, bis der Prompt im OpenCode-Verlauf erscheint."))
        } else { frame.response }
    }
}

fn paint_marked_background(ui: &egui::Ui, background: egui::layers::ShapeIdx, rect: egui::Rect, fill: Color32, marker: Color32, marker_width: f32) {
    ui.painter().set(background, egui::epaint::Shape::Vec(vec![
        egui::epaint::Shape::rect_filled(rect, 0, fill),
        egui::epaint::Shape::rect_filled(
            egui::Rect::from_min_size(rect.left_top(), egui::vec2(marker_width.min(rect.width()), rect.height())),
            0, marker,
        ),
    ]));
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
}

impl TranscriptCache {
    pub(crate) fn prepare(
        &mut self,
        snapshot: Option<&Arc<factory_protocol::Snapshot>>,
        sources: Vec<(CommandId, Arc<ArchivedMessage>)>,
        positions: &BTreeMap<String, u64>,
        questions: &BTreeMap<QuestionId, Question>,
        context: (CommandId, Option<CommandId>, Option<TicketId>, bool),
        build: impl FnOnce() -> Vec<TranscriptRow>,
    ) -> Arc<Vec<TranscriptRow>> {
        let same_snapshot = match (&self.snapshot, snapshot) {
            (None, None) => true,
            (Some(previous), Some(current)) => previous.ptr_eq(&Arc::downgrade(current)),
            _ => false,
        };
        let same_sources = self.sources.len() == sources.len()
            && self.sources.iter().zip(&sources).all(|((id, old), (next_id, next))|
                id == next_id && Arc::ptr_eq(old, next));
        if self.context != Some(context) || !same_snapshot || !same_sources
            || self.positions != *positions || self.questions != *questions
        {
            self.rows = Arc::new(build());
            self.snapshot = snapshot.map(Arc::downgrade);
            self.sources = sources;
            self.positions = positions.clone();
            self.questions = questions.clone();
            self.context = Some(context);
        }
        self.rows.clone()
    }
}

pub(crate) enum DisplayRow<'a> {
    Original(&'a TranscriptRow),
    MessageSlice(CommandId, &'a Arc<ArchivedMessage>, Range<usize>, bool),
    Activity(Vec<Activity<'a>>),
}

fn message_identity(entry: &ArchivedMessage) -> (Option<&str>,u64) {
    let id=entry.message["id"].as_str().filter(|id|!id.is_empty());
    (id,if id.is_none(){entry.sequence}else{0})
}

impl DisplayRow<'_> {
    /// Original native row containing this projected slice/group. External
    /// document facts can separate groups without resetting turn processing.
    pub(crate) fn source_key(&self) -> egui::Id {
        match self {
            Self::Original(_) => self.anchor_key(false),
            Self::MessageSlice(_, entry, _, _) => egui::Id::new(("message",message_identity(entry))),
            Self::Activity(items) => egui::Id::new(("message",message_identity(items[0].entry))),
        }
    }
    pub(crate) fn contains_anchor(&self, key: egui::Id, versions: bool) -> bool {
        self.anchor_key(versions) == key || matches!(self, Self::Activity(items) if items.iter().any(|item|
            item.expansion_key() == key || egui::Id::new(("activity", message_identity(item.entry), item.part)) == key))
    }

    pub fn anchor_key(&self, versions: bool) -> egui::Id {
        match self {
            Self::Original(TranscriptRow::Message(_, entry)) if versions => egui::Id::new(("revision", entry.sequence)),
            Self::Original(TranscriptRow::Message(_, entry)) => egui::Id::new(("message", message_identity(entry))),
            Self::Original(TranscriptRow::Question(q)) => egui::Id::new(("question", q.id)),
            Self::Original(TranscriptRow::Factory(step)) => egui::Id::new(("factory", step.key())),
            Self::MessageSlice(_, entry, range, _) => egui::Id::new(("slice", message_identity(entry), range.start)),
            Self::Activity(items) => {
                // Prepending can extend a group at its beginning, not its end.
                let last = items.last().unwrap();
                egui::Id::new(("activity", message_identity(last.entry), last.part))
            }
        }
    }

    pub(crate) fn expanded_anchor_rect(&self, ui:&egui::Ui, key:egui::Id)->Option<egui::Rect> {
        if matches!(self,Self::Activity(items) if items.iter().any(|item|item.expansion_key()==key)) {
            ui.data(|data|data.get_temp::<egui::Rect>(key.with("rect")))
        } else {None}
    }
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

impl Activity<'_> {
    fn expansion_key(&self) -> egui::Id {
        egui::Id::new(("session-activity", self.command, message_identity(self.entry), self.part))
    }

    fn running(&self) -> bool {
        if self.background_result.is_some() { return false; }
        self.background_running || (!self.turn_complete
            && (self.part.is_some() || self.value["type"].as_str().or(self.value["role"].as_str()) == Some("shell"))
            && tool_running(self.value))
    }
}

/// Use the latest revision of each message, in conversation rather than update order.
pub fn ordered_messages(
    entries: impl Iterator<Item = (CommandId, Arc<ArchivedMessage>)>,
    versions: bool,
    message_positions: Option<&BTreeMap<String, u64>>,
) -> Vec<(CommandId, Arc<ArchivedMessage>)> {
    let mut entries: Vec<_> = entries.collect();
    entries.sort_by_key(|(_, entry)| entry.sequence);
    if versions { return entries; }
    let mut latest = BTreeMap::new();
    let mut first_seen = BTreeMap::new();
    for (command, entry) in entries {
        let id=entry.message["id"].as_str().filter(|id|!id.is_empty());
        // Unknown native shapes without an ID are not revisions of one shared
        // empty ID. Keep every source row and provide the plain-text fallback.
        let key=(id.map(str::to_owned),if id.is_none(){entry.sequence}else{0});
        first_seen.entry(key.clone()).or_insert_with(|| {
            id.and_then(|id|message_positions.and_then(|positions|positions.get(id)))
                .copied().unwrap_or(entry.sequence)
        });
        latest.insert(key, (command, entry));
    }
    let mut ordered: Vec<_> = latest.into_iter().map(|(key, entry)| (first_seen[&key], entry)).collect();
    ordered.sort_by_key(|(sequence, _)| *sequence);
    // Keep archive order by default. Not every native row has a reliable clock.
    ordered.into_iter().map(|(_, entry)| entry).collect()
}

/// A durable manual request must not disappear when its turn settles before
/// the archive page arrives, or when an unsent failure has an empty archive.
/// Native message identity, not text equality, replaces these fallback rows.
pub(crate) fn restore_manual_prompt_history(
    entries: &mut Vec<(CommandId, Arc<ArchivedMessage>)>,
    snapshot: &factory_protocol::Snapshot,
    root: CommandId,
) {
    let mut present: BTreeSet<_> = entries.iter()
        .filter_map(|(_, entry)| entry.message["id"].as_str().map(str::to_owned)).collect();
    for command in snapshot.commands.iter().filter(|command| command.session_root() == root
        && matches!(command.state, CommandState::Succeeded | CommandState::Failed)) {
        let Some(spec) = command.agent_spec.as_ref().filter(|spec| spec.manual_turn) else { continue; };
        if spec.prompt.trim().is_empty() && spec.user_prompt.as_deref().is_none_or(|text| text.trim().is_empty())
            && spec.images.is_empty() && spec.files.is_empty() { continue; }
        let id = agent_message_id(command.id);
        if !present.insert(id.clone()) { continue; }
        let attachments: Vec<_> = spec.images.iter().map(|file| file.name.as_str())
            .chain(spec.files.iter().map(|file| file.name.as_str()))
            .map(|name| serde_json::json!({"type":"file","name":name})).collect();
        let fallback=(command.id, Arc::new(ArchivedMessage {
            sequence: 0, sample_revision: 0, captured_unix_ms: command.created_unix_ms,
            message: serde_json::json!({
                "id":id, "type":"user",
                "text":spec.user_prompt.as_ref().filter(|text| !text.trim().is_empty()).unwrap_or(&spec.prompt),
                "parts":attachments,
                "factory_prompt_fallback":true,
                "factory_prompt_state":command.state,
                "time":{"created":command.created_unix_ms},
            }),
        }));
        // Insert only the missing request; do not sort native rows by clocks.
        let position=entries.iter().position(|(_,entry)|
            entry.message["time"]["created"].as_u64().unwrap_or(entry.captured_unix_ms)>command.created_unix_ms)
            .unwrap_or(entries.len());
        entries.insert(position,fallback);
    }
}

#[derive(Clone, Copy)]
enum ActivityKind {
    Read,
    Command,
    Edit,
    Tool,
    Instruction,
}

impl ActivityKind {
    fn tool(tool: &Value) -> Self {
        match tool_name(tool) {
            "read" | "glob" | "grep" | "list" => Self::Read,
            "bash" | "shell" => Self::Command,
            "apply_patch" | "patch" | "edit" | "multiedit" | "write" => Self::Edit,
            _ => Self::Tool,
        }
    }

    fn count(self, count: usize) -> String {
        match (self, count) {
            (Self::Read, 1) => crate::tr!("1 Lesezugriff").into(),
            (Self::Read, _) => crate::tr!("{} Lesezugriffe", count),
            (Self::Command, 1) => crate::tr!("1 Befehl").into(),
            (Self::Command, _) => crate::tr!("{} Befehle", count),
            (Self::Edit, 1) => crate::tr!("1 Änderung").into(),
            (Self::Edit, _) => crate::tr!("{} Änderungen", count),
            (Self::Tool, 1) => crate::tr!("1 Tool").into(),
            (Self::Tool, _) => crate::tr!("{} Tools", count),
            (Self::Instruction, 1) => crate::tr!("1 Anweisung").into(),
            (Self::Instruction, _) => crate::tr!("{} Anweisungen", count),
        }
    }
}

/// Coalesce consecutive activity even across native messages, without moving it
/// across prose, answers, or execution boundaries.
pub fn display_rows(rows: &[TranscriptRow], versions: bool) -> Vec<DisplayRow<'_>> {
    display_rows_at_boundaries(rows,versions,&BTreeSet::new())
}

fn display_rows_at_boundaries<'a>(rows: &'a [TranscriptRow], versions: bool, boundaries: &BTreeSet<usize>) -> Vec<DisplayRow<'a>> {
    let completed = completed_activity_turns(rows);
    let mut display = Vec::new();
    let projected_scripts=rows.iter().filter_map(|row| match row {
        TranscriptRow::Factory(crate::project_merger_view::TimelineStep::NativeScript(entry,index,_))=>
            Some((message_identity(entry),*index)),
        _=>None,
    }).collect::<BTreeSet<_>>();
    let mut pending: Vec<Activity<'_>> = Vec::new();
    fn flush<'a>(display: &mut Vec<DisplayRow<'a>>, pending: &mut Vec<Activity<'a>>) {
        if !pending.is_empty() {
            display.push(DisplayRow::Activity(std::mem::take(pending)));
        }
    }
    for (row_index, row) in rows.iter().enumerate() {
        if boundaries.contains(&row_index) { flush(&mut display,&mut pending); }
        if let TranscriptRow::Message(command, entry) = row {
            let message = &entry.message;
            if !versions {
                if pending.last().is_some_and(|activity| activity.command != *command) {
                    flush(&mut display, &mut pending);
                }
                let kind = match message["type"].as_str().or(message["role"].as_str()) {
                    Some("system" | "skill") => Some(ActivityKind::Instruction),
                    Some("synthetic") if background_shell_result(message).is_some() => {
                        Some(ActivityKind::Command)
                    }
                    // OpenCode injects instructions discovered during tool calls as synthetic
                    // messages. Unrecognized synthetic entries stay visible as text.
                    Some("synthetic")
                        if message["metadata"]["instruction"].is_object()
                            || message["text"]
                                .as_str()
                                .is_some_and(|text| text.starts_with("Instructions from: ")) =>
                    {
                        Some(ActivityKind::Instruction)
                    }
                    Some("shell") => Some(ActivityKind::Command),
                    _ => None,
                };
                if let Some(kind) = kind {
                    pending.push(Activity { command: *command, entry, part: None, value: message, kind,
                        turn_complete: completed[row_index], background_running: false, background_result: None, merged: false });
                    continue;
                }
            }
            if versions {
                if message["type"].as_str().or(message["role"].as_str()) == Some("assistant") {
                    let parts = parts(message);
                    if encrypted_reasoning_only(&parts) && !has_response_tail(message, &parts) {
                        continue;
                    }
                }
            } else {
                if message["type"].as_str().or(message["role"].as_str()) == Some("assistant") {
                    let parts = parts(message);
                    let has_tail = has_response_tail(message, &parts);
                    if parts.iter().any(|part| matches!(part, Part::Tool(_))) {
                        let mut start = None;
                        for (index, part) in parts.iter().enumerate() {
                            if let Part::Tool(tool) = part {
                                if let Some(start) = start.take() {
                                    flush(&mut display, &mut pending);
                                    display.push(DisplayRow::MessageSlice(*command, entry, start..index, false));
                                }
                                if projected_scripts.contains(&(message_identity(entry),index)) {
                                    flush(&mut display,&mut pending);
                                } else if matches!(tool_name(tool),"question" | "form" | "permission") {
                                    // A native question and its result belong in the
                                    // transcript, not inside a collapsed generic tool group.
                                    flush(&mut display,&mut pending);
                                    display.push(DisplayRow::MessageSlice(*command,entry,index..index+1,false));
                                } else {
                                    pending.push(Activity {
                                        command: *command, entry, part: Some(index), value: tool,
                                        kind: ActivityKind::tool(tool),
                                        turn_complete: completed[row_index],
                                        background_running: false,
                                        background_result: None, merged: false,
                                    });
                                }
                            } else if !matches!(part, Part::EncryptedReasoning) {
                                start.get_or_insert(index);
                            }
                        }
                        if start.is_some() || has_tail {
                            flush(&mut display, &mut pending);
                            display.push(DisplayRow::MessageSlice(*command, entry, start.unwrap_or(parts.len())..parts.len(), true));
                        }
                    } else if has_tail || !encrypted_reasoning_only(&parts) {
                        flush(&mut display, &mut pending);
                        display.push(DisplayRow::Original(row));
                    }
                    continue;
                }
            }
        }
        flush(&mut display, &mut pending);
        display.push(DisplayRow::Original(row));
    }
    flush(&mut display, &mut pending);
    project_background_shells(&mut display);
    for row in &mut display {
        if let DisplayRow::Activity(items) = row { items.retain(|item| !item.merged); }
    }
    display.retain(|row| !matches!(row, DisplayRow::Activity(items) if items.is_empty()));
    display
}

/// A completed tool invocation can have handed off a still-running process.
/// Match its later harness result in execution order; never alter native data.
fn project_background_shells(display: &mut [DisplayRow<'_>]) {
    let mut items: Vec<_> = display.iter_mut().filter_map(|row| match row {
        DisplayRow::Activity(items) => Some(items.iter_mut()),
        _ => None,
    }).flatten().collect();
    let mut pending: BTreeMap<(CommandId, String), std::collections::VecDeque<usize>> = BTreeMap::new();
    for index in 0..items.len() {
        let item = &items[index];
        if item.part.is_some() && background_shell_started(item.value) {
            if let Some(command) = tool_input(item.value)["command"].as_str() {
                let key = (item.command, command.to_owned());
                pending.entry(key).or_default().push_back(index);
                items[index].background_running = true;
            }
        } else if let Some((command, _)) = background_shell_result(item.value) {
            let key = (item.command, command.to_owned());
            let id = background_shell_attribute(item.value, "id");
            let launch = pending.get_mut(&key).and_then(|queue| {
                if let Some(id) = id {
                    let position = queue.iter().position(|index| background_shell_task_id(items[*index].value).as_deref() == Some(id))?;
                    queue.remove(position)
                } else { queue.pop_front() }
            });
            if let Some(launch) = launch {
                items[launch].background_running = false;
                items[launch].background_result = Some(items[index].value);
                items[index].merged = true;
            }
        }
    }
}

fn background_shell_started(part: &Value) -> bool {
    background_shell_task_id(part).is_some()
}

fn background_shell_task_id(part: &Value) -> Option<String> {
    if !matches!(tool_name(part), "shell" | "bash") { return None; }
    let output = tool_output(part);
    output.trim_start().strip_prefix("Command moved to the background (shell ID: ")?
        .split_once(')').map(|(id, _)| id.to_owned())
}

fn background_shell_attribute<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    let text = parts(value).into_iter().find_map(|part| match part { Part::Text(text) => Some(text), _ => None })?;
    let header = text.split("command=").next()?;
    let (_, attribute) = header.split_once(&format!(" {name}="))?;
    let quote = attribute.chars().next().filter(|quote| matches!(quote, '\'' | '"'))?;
    attribute[1..].split_once(quote).map(|(value, _)| value)
}

/// Use execution records as the authority when native history has no idle or
/// final-response marker. This changes presentation only, never native data.
pub fn display_rows_with_execution<'a>(
    rows: &'a [TranscriptRow], versions: bool, snapshot: Option<&factory_protocol::Snapshot>,
) -> Vec<DisplayRow<'a>> {
    display_rows_with_execution_boundaries(rows,versions,snapshot,&BTreeSet::new())
}

pub(crate) fn display_rows_with_execution_boundaries<'a>(
    rows: &'a [TranscriptRow], versions: bool, snapshot: Option<&factory_protocol::Snapshot>, boundaries: &BTreeSet<usize>,
) -> Vec<DisplayRow<'a>> {
    let mut display = display_rows_at_boundaries(rows, versions, boundaries);
    let finished: BTreeSet<_> = snapshot.into_iter().flat_map(|snapshot| &snapshot.commands)
        .filter(|command| agent_execution_finished(command)).map(|command| command.id).collect();
    for row in &mut display {
        if let DisplayRow::Activity(items) = row {
            for item in items {
                item.turn_complete |= finished.contains(&item.command);
                if finished.contains(&item.command) { item.background_running = false; }
            }
        }
    }
    display
}

// A step ending in tool-calls is not a turn ending. Idle markers (including
// presentation-folded ones) also cover failures and interrupted turns.
fn activity_turn_complete(message: &Value) -> bool {
    let role = message["type"].as_str().or(message["role"].as_str());
    (role == Some("idle") && matches!(message["outcome"].as_str(), Some("succeeded" | "failed" | "interrupted")))
        || (role == Some("assistant") && (
            activity_turn_complete(&message["_factory_turn_marker"])
                || response_footer(message, &parts(message)).is_some()
                || (message["time"]["completed"].is_number()
                    && matches!(message["finish"].as_str(), Some("stop" | "length" | "content-filter" | "error")))))
}

fn completed_activity_turns(rows: &[TranscriptRow]) -> Vec<bool> {
    let mut completed = vec![false; rows.len()];
    let mut turns: BTreeMap<CommandId, Vec<usize>> = BTreeMap::new();
    for (index, row) in rows.iter().enumerate() {
        let TranscriptRow::Message(command, entry) = row else { continue; };
        let turn = turns.entry(*command).or_default();
        if entry.message["type"].as_str().or(entry.message["role"].as_str()) == Some("user") {
            // A later prompt is an execution boundary even if the previous
            // turn's idle marker was not archived.
            for index in turn.drain(..) { completed[index] = true; }
        }
        turn.push(index);
        if activity_turn_complete(&entry.message) {
            for index in turn.drain(..) { completed[index] = true; }
        }
    }
    completed
}

fn encrypted_reasoning_only(parts: &[Part<'_>]) -> bool {
    !parts.is_empty() && parts.iter().all(|part| matches!(part, Part::EncryptedReasoning))
}

fn has_response_tail(message: &Value, parts: &[Part<'_>]) -> bool {
    response_footer(message, parts).is_some()
        || !message["error"].is_null() || !message["retry"].is_null()
        || !message["_factory_turn_marker"]["error"].is_null()
        || message[ARCHIVE_FILES_KEY].as_array().is_some_and(|files| !files.is_empty())
        || has_archive_inline_files(message)
}

fn activity_summary(items: &[Activity<'_>]) -> String {
    let kinds = [ActivityKind::Read, ActivityKind::Command, ActivityKind::Edit, ActivityKind::Tool, ActivityKind::Instruction];
    let mut counts = [0; 5];
    for item in items {
        counts[item.kind as usize] += 1;
    }
    kinds.into_iter().zip(counts)
        .filter(|(_, count)| *count != 0)
        .map(|(kind, count)| kind.count(count))
        .collect::<Vec<_>>().join(", ")
}

/// Compact transcript disclosure, with no navigation chrome or status controls.
pub(crate) fn task_header(ui: &mut egui::Ui, title: &str, status: &str, color: Color32, open: bool) -> egui::Response {
    task_status_header(ui,title,status,color,open,None)
}

/// Align expanded content with the header text, after its result and disclosure.
pub(crate) fn task_body<R>(ui:&mut egui::Ui, result:bool, body:impl FnOnce(&mut egui::Ui)->R) -> egui::InnerResponse<R> {
    let glyph=activity_glyph_width(ui,&FontId::monospace(CLI_FONT_SIZE));
    let left=(f32::from(LOG_INSET)+if result {24.0} else {0.0}+2.0*glyph).round() as i8;
    egui::Frame::new().inner_margin(egui::Margin {left,right:0,top:0,bottom:0}).show(ui,body)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TaskStatus { Running, Waiting, Succeeded, Failed }

pub(crate) fn task_status_header(ui: &mut egui::Ui, title: &str, status: &str, color: Color32, open: bool, result: Option<TaskStatus>) -> egui::Response {
    let font = FontId::monospace(CLI_FONT_SIZE);
    let height = line_height(ui) + 8.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::click());
    let heading = format!("{} {title}", if open { "-" } else { "+" });
    let suffix = if status.is_empty() {String::new()} else {format!(" · {status}")};
    let text = format!("{heading}{suffix}");
    let prefix=if result.is_some() {24.0} else {0.0};
    let width = (rect.width() - 2.0 * f32::from(LOG_INSET) - prefix).max(1.0);
    let layout = |text:String, color, max_width| {
        let mut job = egui::text::LayoutJob::simple_singleline(text, font.clone(), color);
        job.wrap.max_width = max_width;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let suffix = layout(suffix,color,width * 0.6);
    let title_color = if response.hovered() || response.has_focus() {Color32::WHITE} else {MUTED};
    let heading = layout(heading,title_color,(width - suffix.size().x).max(1.0));
    let mut start = rect.left_top() + egui::vec2(f32::from(LOG_INSET), (height - heading.size().y) / 2.0);
    if let Some(result)=result {
        match result {
            TaskStatus::Running=>paint_activity_spinner(ui,ui.painter(),start,18.0,heading.size().y),
            state=>{ui.painter().text(start,egui::Align2::LEFT_TOP,
                match state {
                    TaskStatus::Waiting=>egui_phosphor::regular::CLOCK,
                    TaskStatus::Succeeded=>egui_phosphor::regular::CHECK,
                    _=>egui_phosphor::regular::X,
                },
                FontId::proportional(CLI_FONT_SIZE),color);}
        }
        start.x+=prefix;
    }
    let suffix_start = start + egui::vec2(heading.size().x,0.0);
    ui.painter().galley(start, heading, title_color);
    ui.painter().galley(suffix_start, suffix, color);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &text));
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(text)
}

pub fn activity_group(ui: &mut egui::Ui, items: &[Activity<'_>]) -> egui::Response {
    let id = items[0].expansion_key();
    // Either end can grow: live events append tools and older history can prepend them.
    let open = ui.data(|data| items.iter().any(|item| {
        data.get_temp::<bool>(item.expansion_key()).unwrap_or_default()
    }));
    let marker = if open { "-" } else { "+" };
    let summary = activity_summary(items);
    let action = if open {
        crate::tr!("Aktivität einklappen")
    } else {
        crate::tr!("Aktivität aufklappen")
    };
    let width = ui.available_width();
    let inset = f32::from(LOG_INSET);
    let active = items.iter().any(Activity::running);
    let font = FontId::monospace(CLI_FONT_SIZE);
    let glyph_width = activity_glyph_width(ui, &font);
    let prefix = 2.0 * glyph_width;
    let galley = ui.painter().layout(
        format!("{marker} {summary}"),
        font,
        Color32::PLACEHOLDER,
        (width - 2.0 * inset).max(1.0),
    );
    let height = line_height(ui).max(galley.size().y) + 8.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            ui.is_enabled(),
            format!("{action}: {summary}"),
        )
    });
    let color = if response.hovered() || response.has_focus() { Color32::WHITE } else { MUTED };
    let start = rect.left_top() + egui::vec2(inset, (height - galley.size().y) / 2.0);
    if active {
        let line = line_height(ui);
        paint_activity_spinner(ui, ui.painter(), start - egui::vec2(prefix, 0.0), glyph_width, line);
    }
    ui.painter().galley(
        start,
        galley,
        color,
    );
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(action);
    let reveal_end = id.with("reveal-end");
    if response.clicked() {
        ui.data_mut(|data| {
            for item in items {
                let key = item.expansion_key();
                if open {
                    data.remove::<bool>(key);
                } else {
                    data.insert_temp(key, true);
                }
            }
            // A live update must not trigger the scroll used for an explicit click.
            data.insert_temp(reveal_end, !open);
        });
        ui.ctx().request_repaint();
    }
    if open {
        // Carry the chosen state onto appended/prepended calls, independently of status.
        if !response.clicked() {
            ui.data_mut(|data| {
                for item in items { data.insert_temp(item.expansion_key(), true); }
            });
        }
        ui.push_id(id, |ui| {
            let mut index = 0;
            while index < items.len() {
                let skipped = reserve_offscreen_activity_run(ui, &items[index..]);
                if skipped > 0 {
                    index += skipped;
                    continue;
                }
                let item = &items[index];
                let rect = ui.push_id((item.entry.message["id"].as_str(), item.part, index), |ui| {
                    if item.part.is_some() {
                        let source = ToolSelection::new(item.command, item.entry, item.part, item.value, false);
                        if background_shell_started(item.value) {
                            compact_activity_row(ui, tool_name(item.value), tool_input(item.value)["command"].as_str().unwrap_or(""),
                                item.background_result.map_or(tool_status(item.value), tool_status), source, item.running(), true);
                        } else {
                            render_tool_row_active(ui, item.value, Some(source), TOOL_BACKGROUND, item.running());
                        }
                    } else {
                        let source = Some(ToolSelection::new(item.command, item.entry, None, item.value, false));
                        native_activity_with_execution(ui, item.value, source, TOOL_BACKGROUND, item.running());
                    }
                }).response.rect;
                ui.data_mut(|data| data.insert_temp(item.expansion_key().with("rect"), rect));
                index += 1;
            }
        });
        // Wait for the expanded layout; invisible history measurements must not consume the jump.
        if ui.is_visible() && ui.data_mut(|data| data.remove_temp::<bool>(reveal_end)).unwrap_or_default() {
            let overflow = ui.next_widget_position().y - ui.clip_rect().bottom();
            if overflow > 0.0 {
                ui.scroll_with_delta_animation(egui::vec2(0.0, -overflow), egui::style::ScrollAnimation::none());
            }
        }
    }
    response
}

fn reserve_offscreen_activity_run(ui: &mut egui::Ui, items: &[Activity<'_>]) -> usize {
    let height = line_height(ui) + 8.0;
    let spacing = ui.spacing().item_spacing.y;
    let top = ui.next_widget_position();
    let width = ui.available_width();
    let rect = |index: usize| egui::Rect::from_min_size(
        top + egui::vec2(0.0, index as f32 * (height + spacing)), egui::vec2(width, height));
    let count = items.iter().enumerate().take_while(|(index, item)|
        item.part.is_some() && !matches!(tool_name(item.value), "question" | "form" | "permission")
            && !ui.is_rect_visible(rect(*index))).count();
    if count > 0 {
        // Keep exact positions for scroll anchors, but don't create hundreds of
        // offscreen widgets or inspect their inputs/output during a live frame.
        ui.allocate_exact_size(egui::vec2(width, count as f32 * (height + spacing) - spacing),
            egui::Sense::hover());
        ui.data_mut(|data| {
            for (index, item) in items[..count].iter().enumerate() {
                data.insert_temp(item.expansion_key().with("rect"), rect(index));
            }
        });
    }
    count
}

impl TranscriptRow {
    pub fn key(&self) -> String {
        match self {
            Self::Message(_, entry) => format!("message/{:?}/{}/{}", message_identity(entry), entry.sequence, entry.sample_revision),
            Self::Question(q) => format!("question/{}/{}", q.id, q.update_seq.0),
            Self::Factory(step) => format!("factory/{:?}", step.key()),
        }
    }
}

pub(crate) fn automation_message_time(entry:&ArchivedMessage)->u64 {
    entry.message["time"]["created"].as_u64()
        .or_else(||entry.message["info"]["time"]["created"].as_u64())
        .unwrap_or(entry.captured_unix_ms)
}

pub(crate) fn project_script_steps(entries:&[(CommandId,Arc<ArchivedMessage>)]) -> Vec<crate::project_merger_view::TimelineStep> {
    let mut steps=Vec::new();
    for (_,entry) in entries {
        if entry.message["type"].as_str().or(entry.message["role"].as_str())!=Some("assistant") {continue;}
        for (index,part) in parts(&entry.message).into_iter().enumerate() {
            let Part::Tool(tool)=part else {continue;};
            if project_script_command(tool).is_some() {
                steps.push(crate::project_merger_view::TimelineStep::NativeScript(entry.clone(),index,
                    tool["state"]["time"]["start"].as_u64().unwrap_or_else(||automation_message_time(entry))));
            }
        }
    }
    steps
}

pub(crate) fn project_script_command(tool:&Value)->Option<&str> {
    if !matches!(tool_name(tool),"shell"|"bash") {return None;}
    if tool_status(tool)=="pending" && tool["state"]["time"]["start"].as_u64().is_none() {return None;}
    let input=tool_input(tool);
    input["command"].as_str().or(input.as_str()).filter(|command|command.split([';','|','&','\n']).any(|segment| {
        let mut words=segment.split_whitespace().map(|word|word.trim_matches(['\'', '"']));
        let mut executable=words.next();
        if matches!(executable,Some("bash"|"sh"|"/bin/bash"|"/bin/sh")) {
            executable=words.find(|word|!word.starts_with('-'));
        }
        matches!(executable,Some(".factory/validate.sh"|"./.factory/validate.sh"|".factory/release.sh"|"./.factory/release.sh"))
    }))
}

pub(crate) fn archived_tool(entry:&ArchivedMessage,index:usize)->Option<&Value> {
    match parts(&entry.message).into_iter().nth(index)? {Part::Tool(tool)=>Some(tool),_=>None}
}

/// Preserve native conversation order and anchored questions; only Factory steps use clocks.
pub(crate) fn interleave_factory_steps(rows: Vec<TranscriptRow>, mut steps: Vec<crate::project_merger_view::TimelineStep>) -> Vec<TranscriptRow> {
    steps.sort_by_cached_key(|step| (step.order(),step.key()));
    let mut steps=steps.into_iter().peekable();
    let mut merged=Vec::with_capacity(rows.len()+steps.len());
    for row in rows {
        if let TranscriptRow::Message(_, message)=&row {
            let time=automation_message_time(message);
            while steps.peek().is_some_and(|step|step.order().0<time) {
                merged.push(TranscriptRow::Factory(steps.next().unwrap()));
            }
        }
        merged.push(row);
    }
    merged.extend(steps.map(TranscriptRow::Factory));
    merged
}

/// Questions come from the durable snapshot, not optional native tool output.
/// Keep them with their execution, even offline or before any archive arrives.
pub fn transcript_rows(
    entries: Vec<(CommandId, std::sync::Arc<ArchivedMessage>)>,
    snapshot: Option<&factory_protocol::Snapshot>,
    root: CommandId,
    selected: Option<CommandId>,
) -> Vec<TranscriptRow> {
    transcript_rows_with_history(entries,snapshot,root,selected,&BTreeMap::new())
}

pub(crate) fn transcript_rows_with_history(
    entries: Vec<(CommandId, Arc<ArchivedMessage>)>,
    snapshot: Option<&factory_protocol::Snapshot>,
    root: CommandId,
    selected: Option<CommandId>,
    history: &BTreeMap<QuestionId,Question>,
) -> Vec<TranscriptRow> {
    transcript_rows_for_sources(entries, snapshot, root, selected, history, None)
}

pub(crate) fn transcript_rows_for_sources(
    entries: Vec<(CommandId, Arc<ArchivedMessage>)>, snapshot: Option<&factory_protocol::Snapshot>,
    root: CommandId, selected: Option<CommandId>, history: &BTreeMap<QuestionId, Question>,
    sources: Option<&std::collections::BTreeSet<CommandId>>,
) -> Vec<TranscriptRow> {
    // A compact live snapshot intentionally omits answered questions. It is not
    // a replacement for the selected session's already loaded history.
    let mut retained=history.clone();
    if let Some(snapshot)=snapshot {
        for question in &snapshot.questions {
            if retained.get(&question.id).is_some_and(|old|old.update_seq.0>question.update_seq.0
                || old.update_seq==question.update_seq && !crate::model::question_metadata_only(old)
                    && crate::model::question_metadata_only(question)) {continue;}
            let mut question=question.clone();
            question.observed_unix_ms=question.observed_unix_ms.or_else(||retained.get(&question.id)?.observed_unix_ms);
            retained.insert(question.id,question);
        }
    }
    let mut questions = snapshot.map(|s| retained.values().filter(|q| {
        if let Some(sources) = sources { return sources.contains(&q.command_id); }
        q.session_id == agent_session_id(root)
            && selected.is_none_or(|id| q.command_id == id)
            && s.commands.iter().any(|c| c.id == q.command_id && c.session_root() == root)
    }).cloned().collect::<Vec<_>>()).unwrap_or_default();
    questions.sort_by_key(|q| q.observed_unix_ms.unwrap_or(u64::MAX));
    let last_entries: std::collections::BTreeMap<_, _> = entries.iter().enumerate()
        .filter(|(_, (_, entry))| entry.message["type"] != PUBLICATION_ARCHIVE_TYPE)
        .map(|(index, (command, _))| (*command, index)).collect();
    let mut anchors: BTreeMap<_, _> = questions.iter().filter_map(|q| {
        let payload = &q.external.payload;
        let source = &payload["source"];
        let tool = &payload["metadata"]["tool"];
        let message_ids = [source.get("messageID").filter(|_| source["type"] == "tool"), tool.get("messageID")];
        let call_ids = [source.get("id").filter(|_| source["type"] == "tool"), tool.get("id")];
        let mut by_message = None;
        let mut by_prompt = None;
        let mut by_header = None;
        // Continuation archives contain earlier session messages too. Deduplication
        // may assign those messages to the later command. Search the whole session.
        for (index, (_, entry)) in entries.iter().enumerate() {
            let message = &entry.message;
            let source_message = matches_native_id(&message["id"], &message_ids);
            if source_message {
                by_message = Some(index);
            }
            for part in parts(message) {
                let Part::Tool(tool) = part else { continue };
                let id = q.external.external_id.as_str();
                if matches_native_id(&tool["id"], &call_ids) || matches_native_id(&tool["callID"], &call_ids)
                    || !id.is_empty() && (tool["id"] == id || tool["callID"] == id || tool_input(tool)["id"] == id
                        || tool["state"]["metadata"]["formID"] == id)
                {
                    return Some((q.id, (index, Some(native_question_output(tool)))));
                }
                if q.external.kind == QuestionKind::Form && !search_provider_form(q) {
                    let prompts = tool_input(tool);
                    let candidate = (index, Some(native_question_output(tool)));
                    if matching_question_prompts(payload, prompts) {
                        if source_message { return Some((q.id, candidate)); }
                        unique_anchor(&mut by_prompt, candidate);
                    } else if tool_name(tool) == "question" && matching_question_header(payload, prompts) {
                        unique_anchor(&mut by_header, candidate);
                    }
                }
            }
        }
        // The native provider-selection form has no message/call ID. Its
        // explicit kind identifies the search it gates, not a trailing reply.
        // Only use this fallback when there is exactly one matching source.
        let provider_anchor=if search_provider_form(q) {
            let mut candidates=entries.iter().enumerate().filter(|(_, (command,entry))|
                *command==q.command_id && parts(&entry.message).iter().any(|part|
                    matches!(part,Part::Tool(tool) if tool_name(tool)=="websearch")));
            let first=candidates.next().map(|(index,_)|index);
            if candidates.next().is_none() {first} else {None}
        } else {None};
        let matched = by_prompt.flatten().or_else(|| if by_prompt.is_none() { by_header.flatten() } else { None });
        by_message.map(|index| matched.filter(|(i, _)| *i == index).unwrap_or((index, None)))
            .or(matched).or(provider_anchor.map(|index| (index, None))).map(|anchor| (q.id, anchor))
    }).collect();
    // Archive ownership can change when a continuation contains old messages.
    // Anchor the receipt to its native turn, never to the archive's moving end.
    for q in questions.iter().filter(|q| q.is_factory_handoff()) {
        if let Some(&(start, _)) = anchors.get(&q.id) {
            let owner = entries[start].0;
            let end = entries.iter().enumerate().skip(start + 1)
                .take_while(|(_, (command, entry))| *command == owner
                    && entry.message["type"] != "user"
                    && entry.message["type"] != PUBLICATION_ARCHIVE_TYPE)
                .map(|(index, _)| index).last().unwrap_or(start);
            anchors.insert(q.id, (end, None));
        } else if let Some(index) = last_entries.get(&q.command_id) {
            anchors.insert(q.id, (*index, None));
        }
    }
    questions.retain(|question| question.is_factory_handoff() || !(question.state==QuestionState::Answered
        && anchors.get(&question.id).is_some_and(|(_, answered)| *answered == Some(true))));
    // Forms are fetched separately from native messages. If no source is in
    // the loaded archive, place the receipt before the first later message;
    // never use these clocks to change the order of native messages.
    let before_receipt: BTreeMap<_, _> = questions.iter().filter(|q| !q.is_factory_handoff() && !anchors.contains_key(&q.id))
        .filter_map(|q| {
            let observed = q.observed_unix_ms?;
            let index = entries.iter().position(|(_, entry)| {
                entry.message["time"]["created"].as_u64().is_some_and(|created| created > observed)
            })?;
            Some((q.id, index))
        }).collect();
    // The complete native question/result is already rendered at its source
    // position. Factory details only fill a gap, never duplicate that exchange.
    let mut rows = Vec::new();
    for (index, (command, entry)) in entries.iter().enumerate() {
        let (before,remaining): (Vec<_>,Vec<_>)=questions.into_iter().partition(|q|
            before_receipt.get(&q.id) == Some(&index)
                || search_provider_form(q) && anchors.get(&q.id).is_some_and(|(anchor, _)| *anchor == index));
        rows.extend(before.into_iter().map(TranscriptRow::Question));
        questions=remaining;
        rows.push(TranscriptRow::Message(*command, entry.clone()));
        let last = last_entries.get(command) == Some(&index);
        let mut remaining = Vec::new();
        for q in questions {
            if !before_receipt.contains_key(&q.id)
                && anchors.get(&q.id).map_or(q.command_id == *command && last, |(anchor, _)| *anchor == index) {
                rows.push(TranscriptRow::Question(q));
            } else {
                remaining.push(q);
            }
        }
        questions = remaining;
    }
    rows.extend(questions.into_iter().map(TranscriptRow::Question));
    rows
}

fn matches_native_id(value: &Value, ids: &[Option<&Value>]) -> bool {
    value.as_str().is_some_and(|id| !id.is_empty() && ids.iter().flatten().any(|candidate| candidate.as_str() == Some(id)))
}

fn unique_anchor<T: Copy>(slot: &mut Option<Option<T>>, candidate: T) {
    *slot = Some(if slot.is_none() { Some(candidate) } else { None });
}

fn native_question_output(tool: &Value) -> bool {
    matches!(tool_name(tool), "question" | "form" | "permission")
        && matches!(tool_status(tool), "completed" | "success") && !tool_output(tool).is_empty()
}

fn matching_question_prompts(form: &Value, input: &Value) -> bool {
    let fields = form["fields"].as_array().or_else(|| form["questions"].as_array());
    let Some((fields, prompts)) = fields.zip(input["questions"].as_array()) else { return false };
    !fields.is_empty() && fields.len() == prompts.len() && fields.iter().zip(prompts).all(|(field, prompt)| {
        field["description"].as_str().or_else(|| field["question"].as_str())
            .filter(|text| !text.trim().is_empty())
            .is_some_and(|text| prompt["question"].as_str() == Some(text))
    })
}

fn search_provider_form(q: &Question) -> bool {
    q.external.kind==QuestionKind::Form
        && q.external.payload["metadata"]["kind"]=="websearch.provider"
}

fn matching_question_header(form: &Value, input: &Value) -> bool {
    input["questions"].as_array().is_some_and(|items| items.iter().any(|item| {
        let Some(header) = item["header"].as_str().filter(|title| !title.trim().is_empty()
            && !crate::model::generic_question_title(title)) else { return false };
        form["title"] == header || form["fields"].as_array().is_some_and(|fields|
            fields.iter().any(|field| field["title"] == header))
    }))
}

pub fn question(ui: &mut egui::Ui, question: &Question, app: Option<&mut App>) {
    question_with_composer(ui, question, app, None);
}

fn payload_fields(text: &mut String, label: &str, value: &Value, depth: usize, decode_body: bool) {
    if decode_body && matches!(label, "body" | "responseBody") {
        if let Some(body) = value.as_str().and_then(|body| serde_json::from_str::<Value>(body).ok())
            .filter(|body| body.is_object() || body.is_array())
        {
            payload_fields(text, label, &body, depth, decode_body);
            return;
        }
    }
    use std::fmt::Write as _;
    if !text.is_empty() {
        text.push('\n');
    }
    let _ = write!(text, "{:width$}{label}", "", width = 2 * depth);
    match value {
        Value::Object(fields) if !fields.is_empty() => {
            text.push(':');
            for (key, value) in fields {
                payload_fields(text, key, value, depth + 1, decode_body);
            }
        }
        Value::Array(values) if !values.is_empty() => {
            text.push(':');
            for (index, value) in values.iter().enumerate() {
                payload_fields(text, &(index + 1).to_string(), value, depth + 1, decode_body);
            }
        }
        Value::String(value) => { let _ = write!(text, ": {value}"); }
        Value::Object(_) | Value::Array(_) => text.push_str(": —"),
        _ => { let _ = write!(text, ": {value}"); }
    }
}

pub(crate) fn question_with_composer(ui: &mut egui::Ui, question: &Question, app: Option<&mut App>, composer: Option<(CommandId, Option<&'static str>)>) {
    if crate::model::question_metadata_only(question) {
        if let Some(app)=app {
            let cached=app.tabs.iter().find_map(|tab|tab.question_details.get(&question.id))
                .filter(|q|q.update_seq==question.update_seq && q.state==question.state).cloned();
            if let Some(full)=cached {
                question_with_composer(ui,&full,Some(app),composer);
                return;
            }
            app.load_question_details(question,false);
            let failed=app.tabs.iter().any(|tab|tab.question_details_failed
                && app.snapshot.as_ref().is_some_and(|s|s.commands.iter().any(|c|
                    c.id==question.command_id && c.session_root()==tab.root)));
            if failed {
                if ui.button(crate::tr!("Erneut versuchen")).clicked() {
                    app.load_question_details(question,true);
                }
            } else {
                ui.horizontal(|ui|{ui.spinner();ui.label(crate::tr!("Frage wird geladen …"));});
            }
        } else {
            ui.horizontal(|ui|{ui.spinner();ui.label(crate::tr!("Frage wird geladen …"));});
        }
        return;
    }
    if question.is_factory_handoff() {
        transcript_style(ui);
        let snapshot = app.as_ref().and_then(|app| app.snapshot.as_ref());
        let command = snapshot
            .and_then(|snapshot| snapshot.commands.iter().find(|c| c.id == question.command_id));
        // A successful turn alone does not mean the scheduler handed it on:
        // snapshot recovery can still be running. Use the actual successor.
        let transferred = snapshot.is_some_and(|snapshot| snapshot.commands.iter().any(|next|
            next.agent_spec.as_ref().is_some_and(|spec| spec.role == "reviewer" && spec.review_source == Some(question.command_id))));
        let status = crate::model::factory_handoff_receipt(question, command, transferred);
        let completed = transferred && command.is_some_and(|c| c.state == CommandState::Succeeded);
        let active = command.is_none_or(|c| matches!(c.state,CommandState::Pending | CommandState::Accepted))
            && matches!(question.state, QuestionState::Pending | QuestionState::AnswerQueued | QuestionState::Rejected)
            && !question.answer.as_ref().is_some_and(|answer| answer["decision"] == "reject");
        let width = ui.available_width();
        let background = ui.painter().add(egui::Shape::Noop);
        let block = transcript_text(ui, |ui| {
            ui.set_min_width((width - TRANSCRIPT_TEXT_INSET.sum().x).max(1.0));
            let line = line_height(ui);
            ui.add_space(line);
            activity_prefix(ui, active, |ui| {
                ui.add(egui::Label::new(RichText::new(&status).monospace().strong().color(PETROL)).wrap());
            });
            if !completed && !question.orchestration_note.is_empty() {
                read_text(ui, &question.orchestration_note, true);
            }
            ui.add_space(line);
        }).response;
        paint_factory_background(ui, background, block.rect, true);
        copy_block(ui, &block, || [status.as_str(), if completed { "" } else { &question.orchestration_note }]
            .into_iter().filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n"));
        return;
    }
    let editing = app.is_some() && crate::model::needs_answer(question);
    let background = (!editing).then(|| ui.painter().add(egui::Shape::Noop));
    let width = ui.available_width();
    let margin = egui::Margin {
        top: if editing { design::QUESTION_START_PADDING } else { 0 },
        ..egui::Margin::symmetric(22, 0)
    };
    let response = egui::Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_min_width((width - 44.0).max(1.0));
        transcript_style(ui);
        let line = line_height(ui);
        if !editing {
            ui.visuals_mut().override_text_color = Some(MUTED);
            ui.add_space(line);
        }
        let payload = &question.external.payload;
        let permission = question.external.kind == QuestionKind::Permission;
        let title = payload["title"].as_str().filter(|title| !title.trim().is_empty()
            && !crate::model::generic_question_title(title));
        let description = crate::model::question_description(payload).filter(|text| Some(*text) != title);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
            let (icon, label) = if permission {
                (egui_phosphor::regular::SHIELD_CHECK, crate::tr!("Berechtigung"))
            } else {
                (egui_phosphor::regular::CHAT_CIRCLE_TEXT, crate::tr!("Frage"))
            };
            if editing {
                ui.label(RichText::new(icon).size(15.0).color(MUTED));
            }
            ui.label(RichText::new(label).monospace().color(MUTED));
            // The history reflects what was saved, not an active delivery warning.
            let status = match question.state {
                QuestionState::Unknown if crate::model::has_saved_answer(question) => crate::tr!("Antwort gespeichert"),
                QuestionState::Unknown => crate::tr!("Nicht mehr offen"),
                state => crate::model::question_status(state),
            };
            let color = match question.state {
                QuestionState::Answered | QuestionState::Unknown => MUTED,
                QuestionState::AnswerQueued => BLUE,
                QuestionState::Pending => PURPLE,
                QuestionState::Rejected => RED,
            };
            ui.label(RichText::new(status).monospace().color(color));
        });
        if !editing {
            ui.add_space(line);
        } else if title.is_some() || description.is_some() || permission {
            ui.add_space(design::QUESTION_SECTION_GAP);
        }
        if let Some(title) = title {
            let text = RichText::new(title).monospace();
            let text = if editing { text.strong() } else { text.color(MUTED) };
            ui.add(egui::Label::new(text).wrap().selectable(true));
            if editing && description.is_some() { ui.add_space(design::QUESTION_HEADING_GAP); }
        }
        if let Some(description) = description {
            ui.push_id("question-description", |ui| read_text(ui, description, true));
        }
        if permission {
            for (key, label) in [
                ("action", crate::tr!("Aktion")), ("permission", crate::tr!("Berechtigung")),
                ("resource", crate::tr!("Ziel")), ("resources", crate::tr!("Ziel")),
                ("patterns", crate::tr!("Geltungsbereich")),
                ("command", crate::tr!("Befehl")),
            ] {
                if let Some(value) = payload.get(key).filter(|v| !v.is_null()) {
                    ui.push_id(key, |ui| read_text(ui, &format!("{label}: {}", crate::dialogs::answer_text(value, None)), true));
                }
            }
            if let Some(command) = payload["metadata"]["command"].as_str().filter(|command| payload["command"].as_str() != Some(*command)) {
                ui.push_id("metadata-command", |ui| read_text(ui, &crate::tr!("Befehl: {command}", command = command), true));
            }
        }
        if let Some(app) = app.filter(|_| editing) {
            ui.add_space(design::QUESTION_SECTION_GAP);
            if let Some((root, blocked)) = composer.filter(|_| crate::dialogs::session_question_fields(question).is_some()) {
                crate::dialogs::session_question_controls(ui, app, root, question, blocked);
            } else {
                crate::dialogs::inline_question_answer(ui, app, question);
            }
            return;
        }
        let fields = payload["fields"].as_array().map_or(&[][..], Vec::as_slice);
        if fields.is_empty() {
            question_answer(ui, question, None);
        }
        for (index, field) in fields.iter().filter(|field| field["hidden"] != true).enumerate() {
            ui.push_id(("question-field", index), |ui| {
                let label = field["title"].as_str().filter(|text| !text.trim().is_empty() && Some(*text) != title);
                let detail = field["description"].as_str().filter(|text| !text.trim().is_empty()
                    && Some(*text) != description && Some(*text) != label);
                if index > 0 || ((title.is_some() || description.is_some()) && (label.is_some() || detail.is_some())) {
                    ui.add_space(line);
                }
                if let Some(label) = label {
                    read_text(ui, label, true);
                }
                if let Some(detail) = detail {
                    ui.push_id("field-description", |ui| read_text(ui, detail, true));
                }
                question_answer(ui, question, Some(field));
            });
        }
        ui.add_space(line);
    }).response;
    if let Some(background) = background {
        paint_marked_background(ui, background, response.rect, QUESTION_BACKGROUND, QUESTION_MARKER, QUESTION_MARKER_WIDTH);
    }
}

fn question_answer(ui: &mut egui::Ui, question: &Question, field: Option<&Value>) {
    ui.push_id("question-answer", |ui| {
        if question.state == QuestionState::Unknown && !crate::model::has_saved_answer(question) {
            read_text(ui, crate::tr!("Keine Antwort gespeichert."), true);
        } else {
            ui.visuals_mut().override_text_color = Some(Color32::WHITE);
            read_text(ui, &crate::dialogs::question_answer_text(question, field), true);
        }
    });
}

pub fn line_height(ui: &mut egui::Ui) -> f32 {
    ui.fonts_mut(|fonts| fonts.row_height(&FontId::monospace(CLI_FONT_SIZE)))
}

const ACTIVITY_RING: [(f32, f32); 6] = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (1.0, 2.0), (0.0, 2.0), (0.0, 1.0)];
const ACTIVITY_TICK_MS: u64 = 100;

pub(crate) fn activity_glyph_width(ui: &egui::Ui, font: &FontId) -> f32 {
    ui.fonts_mut(|fonts| fonts.glyph_width(font, ' '))
}

fn activity_trail_age(head: usize, index: usize) -> usize {
    (head + ACTIVITY_RING.len() - index) % ACTIVITY_RING.len()
}

pub(crate) fn paint_activity_spinner(ui: &egui::Ui, painter: &egui::Painter, top: egui::Pos2, width: f32, height: f32) {
    let cell = egui::Rect::from_min_size(top, egui::vec2(width, height));
    if !ui.is_rect_visible(cell) { return; }
    // The Overview projects logical text lines offscreen and animates them only when painted.
    if ui.data_mut(|data| {
        let Some(mut rows) = data.get_temp::<Vec<f32>>(preview_activity_id()) else { return false; };
        rows.push(top.y);
        data.insert_temp(preview_activity_id(), rows);
        true
    }) { return; }
    let tick = ACTIVITY_TICK_MS as f64 / 1000.0;
    let frame = ui.input(|input| input.time) / tick;
    let head = frame.floor() as usize % ACTIVITY_RING.len();
    // Slot widths differ between group, tool and task headers. They control
    // placement, not icon size: always use the compact monospace-cell format.
    let glyph_width = activity_glyph_width(ui, &FontId::monospace(CLI_FONT_SIZE));
    let step = (width.min(glyph_width) / 2.0).min(height / 3.0);
    for (index, (x, y)) in ACTIVITY_RING.into_iter().enumerate() {
        let center = cell.center() + egui::vec2((x - 0.5) * step, (y - 1.0) * step);
        painter.rect_filled(egui::Rect::from_center_size(center, egui::Vec2::splat(step * 0.72)), 0,
            design::WORK_INDICATOR_COLORS[activity_trail_age(head, index)]);
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((1.0 - frame.fract()) * tick));
}

pub(crate) fn activity_prefix<T>(ui: &mut egui::Ui, active: bool, content: impl FnOnce(&mut egui::Ui) -> T) -> T {
    if !active { return content(ui); }
    ui.horizontal_top(|ui| {
        let width = activity_glyph_width(ui, &FontId::monospace(CLI_FONT_SIZE));
        let height = line_height(ui);
        ui.spacing_mut().item_spacing.x = width;
        let (cell, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, crate::tr!("OpenCode arbeitet")));
        paint_activity_spinner(ui, ui.painter(), cell.min, width, height);
        content(ui)
    }).inner
}

pub(crate) struct WorkingIndicator(egui::Painter, egui::Response);

impl WorkingIndicator {
    const COUNT: usize = 8;

    pub(crate) fn reserve(ui: &mut egui::Ui) -> Self {
        let height = line_height(ui);
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(Self::COUNT as f32 * 10.0, height), egui::Sense::hover(),
        );
        Self(ui.painter().with_clip_rect(rect), response)
    }

    // Draw after interaction with the composer and transcript, so an answer can
    // start the wave in the same frame even when its button is in the transcript.
    pub(crate) fn paint(self, active: bool) {
        let Self(painter, response) = self;
        let rect = response.rect;
        let ctx = &response.ctx;
        let now = ctx.input(|input| input.time);
        let id = response.id.with("working-since");
        let time = ctx.data_mut(|data| {
            if active { now - *data.get_temp_mut_or_insert_with(id, || now) }
            else { data.remove::<f64>(id); 0.0 }
        });
        let count = Self::COUNT;
        // The whole wave leaves the row before the next pass starts
        // in the opposite direction. Inactive positions are small dots.
        let trail = crate::design::WORK_INDICATOR_COLORS;
        let width = trail.len();
        let pass = (count + width - 1) as f64 * 0.05;
        let right_pause = 0.22;
        let left_pause = 0.45;
        let turn = pass + right_pause;
        let phase = time.rem_euclid(turn + pass + left_pause);
        let moving_right = phase < turn;
        let (elapsed, pause) = if moving_right { (phase, right_pause) } else { (phase - turn, left_pause) };
        let head = (elapsed / 0.05).floor() as usize;
        let idle = ((elapsed - pass) / pause).clamp(0.0, 1.0) as f32;
        let dot = crate::design::WORK_INDICATOR_DOT.gamma_multiply(1.0 - idle * 0.35);
        for index in 0..count {
            let position = if moving_right { index } else { count - 1 - index };
            let color = active.then(|| head.checked_sub(position).and_then(|age| trail.get(age)).copied()).flatten();
            painter.rect_filled(
                egui::Rect::from_center_size(
                    egui::pos2(rect.left() + 5.0 + index as f32 * 10.0, rect.center().y),
                    egui::Vec2::splat(if color.is_some() { 8.0 } else { 3.0 }),
                ),
                0,
                color.unwrap_or(dot),
            );
        }
        if active {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Label, true, crate::tr!("OpenCode arbeitet"))
            });
        }
        #[cfg(test)]
        ctx.data_mut(|data| data.insert_temp(egui::Id::new("test-opencode-working"), (rect, active)));
    }
}

pub fn current_turn_ended(entries: &[std::sync::Arc<ArchivedMessage>],positions:Option<&BTreeMap<String,u64>>) -> bool {
    current_turn_outcome(entries,positions).is_some()
}

pub(crate) fn current_turn_outcome<'a>(entries: &'a [std::sync::Arc<ArchivedMessage>],positions:Option<&BTreeMap<String,u64>>) -> Option<&'a str> {
    // An archive can include older turns from the same OpenCode session.
    // Only a terminal event after the latest user prompt ends this turn.
    entries
        .iter()
        .filter_map(|entry| {
            let message = &entry.message;
            let position=message["id"].as_str().and_then(|id|positions.and_then(|p|p.get(id))).copied().unwrap_or(entry.sequence);
            match message["type"].as_str().or(message["role"].as_str()) {
                Some("user") => Some((position, None)),
                Some("idle")
                    if matches!(
                        message["outcome"].as_str(),
                        Some("error" | "failed" | "succeeded" | "interrupted")
                    ) =>
                {
                    Some((position, message["outcome"].as_str()))
                }
                _ => None,
            }
        })
        .max_by_key(|(sequence, _)| *sequence)
        .and_then(|(_, outcome)| outcome)
}

pub(crate) struct ExecutionOutcome {
    label: &'static str,
    color: Color32,
    fallback: Option<String>,
    pub(crate) factory_failure: bool,
    hide_label: bool,
}

impl ExecutionOutcome {
    pub(crate) fn show(self, ui: &mut egui::Ui, app: &mut App) {
        if self.factory_failure {
            transcript_block(ui, FACTORY_FAILURE_BACKGROUND, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(egui_phosphor::regular::WARNING_CIRCLE).color(self.color));
                        ui.label(RichText::new(format!("Factory · {}", self.label)).monospace().color(self.color));
                    });
                    if let Some(reason) = self.fallback {
                        ui.add(egui::Label::new(RichText::new(reason).monospace()).wrap().selectable(true));
                    }
            });
            return;
        }
        transcript_text(ui, |ui| {
            if let Some(summary) = self.fallback {
                markdown(ui, app, &summary);
                let height = line_height(ui);
                ui.add_space(height);
            }
            if !self.hide_label {
                ui.label(RichText::new(self.label).monospace().color(self.color));
            }
        });
    }
}

pub(crate) fn factory_error(ui: &mut egui::Ui, detail: &str) {
    transcript_block(ui, FACTORY_FAILURE_BACKGROUND, |ui| {
        ui.add(egui::Label::new(RichText::new(detail).monospace().color(RED)).wrap().selectable(true));
    });
}

pub(crate) fn execution_outcome(
    command: &RunnerCommand,
    entries: &[std::sync::Arc<ArchivedMessage>],
    published: bool,
) -> Option<ExecutionOutcome> {
    let progress = match &command.result {
        Some(CommandOutput::Agent { agent }) => Some(agent),
        _ => command.agent_progress.as_ref(),
    };
    let (label, color) = match command.state {
        CommandState::Pending | CommandState::Accepted => return None,
        CommandState::Succeeded if published => (crate::tr!("Abgeschlossen"), GREEN),
        _ if command_publication_blocked(command) => (crate::tr!("Übernahme blockiert"), RED),
        _ if progress.is_some_and(|p| p.phase == AgentPhase::Interrupted) => (crate::tr!("Unterbrochen"), AMBER),
        _ if progress.is_some_and(|p| p.phase == AgentPhase::Failed) => (crate::tr!("Fehlgeschlagen"), RED),
        CommandState::Failed => (crate::tr!("Fehlgeschlagen"), RED),
        CommandState::Succeeded => (crate::tr!("Abgeschlossen"), GREEN),
    };
    // The result and the transcript arrive separately. Use the confirmed answer
    // until the same assistant text is available in the archive. The command
    // result already confirms success; a delayed native finish projection must
    // not cause the exact same answer to be painted a second time.
    let failure = command_publication_blocked(command) || command.state == CommandState::Failed || progress.is_some_and(|p|
        matches!(p.phase, AgentPhase::Failed | AgentPhase::Interrupted));
    let fallback = progress.filter(|p| failure || (command.state == CommandState::Succeeded && p.phase == AgentPhase::Succeeded))
        .map(|p| {
            let summary = p.summary.trim();
            let factory_executor = command.runner_id.to_string() == FACTORY_EXECUTOR_ID;
            let reviewed_submission = direct_merge_source(command).is_some()
                || command.agent_spec.as_ref().is_some_and(|s| s.role == APPROVED_PUBLICATION_ROLE);
            if !failure && ((factory_executor || reviewed_submission) && summary == INTEGRATION_WAITING_NOTE
                || factory_executor && summary == MERGER_HANDOFF_SUMMARY) {
                // This is a Factory receipt, not an assistant reply. The project
                // timeline shows the actual handoff and subsequent integration.
                std::borrow::Cow::Borrowed("")
            } else if command_publication_blocked(command) {
                summary.lines().skip_while(|line| line.starts_with("[yoloforge:")).collect::<Vec<_>>().join("\n").into()
            } else if summary.starts_with(PUBLICATION_PREPARED_PREFIX) {
                std::borrow::Cow::Borrowed(summary.split_once("\n\nAgentenergebnis:\n").map_or("", |(_, answer)| answer.trim()))
            } else {
                std::borrow::Cow::Borrowed(summary)
            }
        })
        .filter(|summary| !summary.is_empty() && !entries.iter().any(|entry| {
            let message = &entry.message;
            if failure {
                return !message["error"].is_null() && (error_message(&message["error"]) == summary.as_ref()
                    || message["error"]["message"].as_str() == Some(summary.as_ref()));
            }
            if message["type"].as_str().or(message["role"].as_str()) != Some("assistant")
                || !message["error"].is_null()
            {
                return false;
            }
            let text = parts(message).into_iter().filter_map(|part| match part {
                Part::Text(text) => Some(text),
                _ => None,
            }).collect::<Vec<_>>().join("\n");
            let text = text.trim();
            !text.is_empty() && (summary.contains(text) || text.starts_with(summary.as_ref()))
        }))
        .map(|summary| match summary.as_ref() {
            WORKSPACE_SCRATCH_WRITE_FAILURE => crate::tr!(
                "Git konnte bei der Workspace-Prüfung nicht schreiben: Speicherplatz oder Schreiblimit erschöpft. Der Prompt wurde nicht an OpenCode gesendet."
            ).into(),
            WORKSPACE_IDENTITY_FAILURE => crate::tr!(
                "Der Runner konnte den Worktree dieser Session nicht verifizieren. Der Prompt wurde nicht an OpenCode gesendet."
            ).into(),
            _ if summary.starts_with(SESSION_STOPPED_PREFIX) =>
                summary.lines().skip(1).collect::<Vec<_>>().join("\n"),
            _ => summary.into_owned(),
        });
    // The assistant footer already reports whether the worktree was integrated.
    let hide_label = label == crate::tr!("Abgeschlossen") || command_publication_unconfirmed(command);
    if hide_label && fallback.is_none() { return None; }
    Some(ExecutionOutcome { label, color, factory_failure: failure && fallback.is_some(), fallback, hide_label })
}

fn empty_user(message: &Value) -> bool {
    message["type"].as_str().or(message["role"].as_str()) == Some("user")
        && message["error"].is_null()
        && message[ARCHIVE_FILES_KEY].as_array().is_none_or(Vec::is_empty)
        && !has_archive_inline_files(message)
        && parts(message).iter().all(|part| matches!(part,
            Part::Text(text) | Part::Reasoning(text) if text.trim().is_empty()))
}

fn error_message(error: &Value) -> &str {
    let message = error["message"]
        .as_str()
        .or_else(|| error["data"]["message"].as_str())
        .or_else(|| error.as_str())
        .filter(|msg| !msg.is_empty());
    match message {
        // An older Factory reported HTTP 200 as a rejection when the body
        // didn't have the expected streaming content type.
        Some("Model provider rejected the request (HTTP 200)") => {
            crate::tr!("ChatGPT hat keinen Modell-Stream geliefert.")
        }
        Some(message) => message,
        None => crate::tr!("OpenCode hat die Ausführung mit einem Fehler beendet."),
    }
}

#[derive(Debug, PartialEq)]
pub enum Part<'a> {
    Text(&'a str),
    Reasoning(&'a str),
    EncryptedReasoning,
    Tool(&'a Value),
    Other(&'a Value),
}

/// OpenCode V2 uses content[].name/state for tools, not parts[].tool.
pub fn parts(message: &Value) -> Vec<Part<'_>> {
    let mut out = Vec::new();
    if let Some(text) = message["text"].as_str().filter(|t| !t.is_empty()) {
        out.push(Part::Text(text));
    }
    if let Some(content) = message["content"].as_str().filter(|t| !t.is_empty()) {
        if message["text"].as_str() != Some(content) {
            out.push(Part::Text(content));
        }
    }
    let content=message["content"].as_array();
    let legacy=message["parts"].as_array().filter(|parts|Some(*parts)!=content);
    for content in content.into_iter().chain(legacy) {
        for part in content {
            match part["type"].as_str() {
                Some("text") => {
                    if let Some(text) = part["text"].as_str() {
                        if !text.is_empty() && message["text"].as_str() != Some(text) {
                            out.push(Part::Text(text));
                        } else if text.is_empty() && part.as_object().is_some_and(|object| object.len() > 2) {
                            out.push(Part::Other(part));
                        }
                    } else {out.push(Part::Other(part));}
                }
                Some("reasoning") => {
                    match part["text"].as_str() {
                        Some("") | None if part["native"]["reasoningEncryptedContent"].as_str()
                            .is_some_and(|encrypted| !encrypted.is_empty()) =>
                        {
                            // Keep the index for slicing and avoid the raw-message fallback.
                            out.push(Part::EncryptedReasoning);
                        }
                        Some("") => {}
                        Some(text) => out.push(Part::Reasoning(text)),
                        None => out.push(Part::Other(part)),
                    }
                }
                Some("tool" | "tool-call" | "tool_call" | "tool-result" | "tool_result") => {
                    out.push(Part::Tool(part))
                }
                _ => out.push(Part::Other(part)),
            }
        }
    }
    out
}

pub(crate) fn direct_action(message: &Value) -> Option<(usize, crate::directs::Action, &str)> {
    if message["type"].as_str().or(message["role"].as_str()) != Some("assistant")
        || !message["error"].is_null()
        || !(message["finish"] == "stop" || message["finish"].is_null() && message["time"]["completed"].is_number())
    { return None; }
    let (index, text) = parts(message).into_iter().enumerate().rev().find_map(|(i, part)| match part {
        Part::Text(text) if !text.trim().is_empty() => Some((i, text)),
        _ => None,
    })?;
    let (action, brief) = crate::directs::suggestion(text)?;
    Some((index, action, brief))
}

/// Ignore transport/status rows, but never offer an action from an older turn
/// or from an assistant message followed by more assistant output.
fn latest_action_message<'a>(messages: impl DoubleEndedIterator<Item = &'a Value>) -> Option<&'a Value> {
    messages.rev().find(|message| matches!(
        message["type"].as_str().or(message["role"].as_str()), Some("user" | "assistant")))
        .filter(|message| direct_action(message).is_some())
}

pub fn tool_name(part: &Value) -> &str {
    [&part["name"], &part["tool"]].into_iter().find_map(nonblank_string).unwrap_or("")
}
pub fn tool_status(part: &Value) -> &str {
    if part["type"].as_str().or(part["role"].as_str()) == Some("synthetic")
        && background_shell_result(part).is_some() {
        return if matches!(background_shell_attribute(part, "state"), Some("failed" | "error" | "cancelled" | "interrupted")) {
            "failed"
        } else { "completed" };
    }
    [&part["state"]["status"], &part["status"]].into_iter().find_map(nonblank_string).unwrap_or("")
}
fn nonblank_string(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.trim().is_empty())
}
pub(crate) fn tool_running(part: &Value) -> bool {
    matches!(tool_status(part), "running" | "streaming")
}
pub fn tool_input(part: &Value) -> &Value {
    part.get("state")
        .and_then(|s| s.get("input"))
        .or_else(|| part.get("input"))
        .unwrap_or(&Value::Null)
}
pub fn tool_output(part: &Value) -> Cow<'_, str> {
    let content = part["state"].get("content").or_else(|| part["state"].get("output"))
        .or_else(|| part.get("output"));
    match content {
        Some(Value::String(text)) => Cow::Borrowed(text),
        Some(Value::Array(values)) if values.iter().any(|value| value["text"].is_string()) => Cow::Owned(values
            .iter()
            .map(|v| v["text"].as_str().map(str::to_owned)
                .unwrap_or_else(||serde_json::to_string_pretty(v).unwrap_or_default()))
            .collect::<Vec<_>>()
            .join("\n")),
        Some(value) => Cow::Owned(serde_json::to_string_pretty(value).unwrap_or_default()),
        None => Cow::Borrowed(""),
    }
}

fn response_footer(message: &Value, content: &[Part<'_>]) -> Option<String> {
    if message["type"].as_str().or(message["role"].as_str()) != Some("assistant")
        || !message["error"].is_null()
        || matches!(message["finish"].as_str(), Some("tool-calls" | "error"))
        || !content.iter().any(|part| matches!(part, Part::Text(text) if !text.trim().is_empty()))
    {
        return None;
    }
    let time = &message["time"];
    let created = time["created"].as_f64()?;
    let completed = time["completed"].as_f64()?;
    if completed < created {
        return None;
    }
    let model = &message["model"];
    let mut fields = Vec::new();
    if let Some(name) = model["name"].as_str().filter(|name| !name.is_empty())
        .or_else(|| model["id"].as_str().filter(|id| !id.is_empty()))
    {
        fields.push(name.to_owned());
    }
    fields.push(format!("{:.1}s", (completed - created) / 1_000.0));
    if let Some(tokens) = message["tokens"]["output"].as_f64() {
        // Earlier V2 archives only have the step start, not the first token.
        let first = time["firstToken"].as_f64().unwrap_or(created);
        let end = time["streamed"].as_f64().unwrap_or(completed);
        if created <= first && first < end && end <= completed && tokens > 0.0 {
            let rate = tokens / ((end - first) / 1_000.0);
            if rate.is_finite() {
                fields.push(format!("{rate:.1} tok/s"));
            }
        }
    }
    Some(fields.join(" · "))
}

pub(crate) fn fold_turn_outcomes(entries: &mut Vec<(CommandId,Arc<ArchivedMessage>)>) {
    native_blocks::fold_recovered_notices(entries);
    let mut footer=None;
    let mut folded=BTreeSet::new();
    for index in 0..entries.len() {
        let value=&entries[index].1.message;
        match value["type"].as_str().or(value["role"].as_str()) {
            Some("user")=>footer=None,
            Some("assistant") if response_footer(value,&parts(value)).is_some()=>footer=Some(index),
            Some("idle")=>{
                if native_blocks::turn_outcome(value).is_some() {
                    if let Some(target)=footer {
                        let marker=value.clone();
                        // Presentation copy only: original archive rows and the
                        // technical revision view retain the native idle entry.
                        Arc::make_mut(&mut entries[target].1).message["_factory_turn_marker"]=marker;
                        folded.insert(index);
                    }
                }
                footer=None;
            }
            _=>{}
        }
    }
    let mut index=0;
    entries.retain(|_|{let keep=!folded.contains(&index);index+=1;keep});
}

pub(crate) fn fold_publication_into_footer(
    entries: &mut Vec<(CommandId, std::sync::Arc<ArchivedMessage>)>,
    snapshot: Option<&factory_protocol::Snapshot>,
) {
    let mut footers = std::collections::BTreeMap::new();
    let mut integrated = std::collections::BTreeMap::new();
    for (index, (command, entry)) in entries.iter().enumerate() {
        let message = &entry.message;
        if response_footer(message, &parts(message)).is_some() {
            footers.insert(*command, index);
        }
        if message["type"] != PUBLICATION_ARCHIVE_TYPE || message["id"] != format!("factory_publication_{command}") {
            continue;
        }
        if let Ok(notice) = serde_json::from_value::<PublicationNotice>(message["publication"].clone()) {
            integrated.insert(*command, matches!(notice.outcome, PublicationOutcome::Local | PublicationOutcome::Managed));
        }
    }
    let mut folded = std::collections::BTreeSet::new();
    for (command, index) in footers {
        let published = snapshot.is_some_and(|s| s.commands.iter().any(|delivery|
            retired_worktree_after_publication(delivery) && crate::model::publication_session_source(s, delivery)
                .is_some_and(|source| source.id == command)));
        if let Some(status) = if published { Some(true) } else { integrated.get(&command).copied() } {
            std::sync::Arc::make_mut(&mut entries[index].1).message["_factory_footer_integrated"] = serde_json::json!(status);
            folded.insert(command);
        }
    }
    entries.retain(|(command, entry)| entry.message["type"] != PUBLICATION_ARCHIVE_TYPE
        || !folded.contains(command)
        || matches!(serde_json::from_value::<PublicationNotice>(entry.message["publication"].clone()),
            Ok(PublicationNotice { outcome: PublicationOutcome::Blocked, .. })));
}

const LOG_INSET: i8 = 22;

fn log_line(ui: &mut egui::Ui, inset: i8, contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(inset, 0)).show(ui, contents);
}

pub(crate) fn transcript_surface(ui: &mut egui::Ui, viewport: egui::Rect, retained: Option<egui::Rangef>, contents: impl FnOnce(&mut egui::Ui)) {
    // Keep egui's extra scroll clip margin from leaking text into the header.
    ui.shrink_clip_rect(viewport);
    egui::Frame::new().inner_margin(SURFACE_INSET).show(ui, |ui| {
        transcript_style(ui);
        selection_scope(ui, retained, contents);
    });
}

pub(crate) fn settle_transcript_end(
    ctx: &egui::Context,
    scroll: &egui::scroll_area::ScrollAreaOutput<f32>,
    following: bool,
    passive: bool,
) {
    let id = scroll.id.with("transcript-end-correction");
    let offset = scroll.state.offset.y;
    if !following || (offset - scroll.inner).abs() <= 0.5 {
        ctx.data_mut(|d| d.remove::<bool>(id));
        return;
    }
    let end = (scroll.content_size.y - scroll.inner_rect.height()).max(0.0);
    if !passive || ctx.current_pass_index() != 0 || (offset - end).abs() > 0.5 {
        return;
    }
    // egui updates the sticky offset after layout. Try one corrective pass so
    // a growing transcript doesn't briefly clip its tail (e.g. an open question).
    // Virtual rows can change the measured extent at the new offset. Do not retry
    // until the rendered and stored offsets agree, even across subsequent frames.
    let already_attempted = ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<bool>(id), true));
    if already_attempted {
        return;
    }
    if ctx.options(|o| o.max_passes.get() > 1) {
        ctx.request_discard("keep the OpenCode transcript pinned to the end");
    } else {
        ctx.request_repaint();
    }
}

/// Keep both selection endpoints laid out for egui's multi-label selection,
/// even if the virtual list would normally skip the off-screen endpoint.
/// Only the real viewport is painted.
fn selection_scope(ui: &mut egui::Ui, range: Option<egui::Rangef>, contents: impl FnOnce(&mut egui::Ui)) {
    let Some(range) = range else { return contents(ui) };
    let clip = ui.clip_rect();
    if clip.top() <= range.min && range.max <= clip.bottom() {
        return contents(ui);
    }
    let layer = ui.layer_id();
    let clip_id = layer.id.with("transcript-selection-clip");
    ui.data_mut(|d| d.insert_temp(clip_id, clip));
    let start = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx());
    ui.set_clip_rect(egui::Rect::from_min_max(
        egui::pos2(clip.left(), clip.top().min(range.min)),
        egui::pos2(clip.right(), clip.bottom().max(range.max)),
    ));
    contents(ui);
    ui.set_clip_rect(clip);
    ui.data_mut(|d| d.remove::<egui::Rect>(clip_id));
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for index in start.0..list.next_idx().0 {
            list.mutate_shape(egui::layers::ShapeIdx(index), |shape| {
                shape.clip_rect = shape.clip_rect.intersect(clip);
            });
        }
    });
}

#[derive(Clone, Copy)]
pub(crate) struct TranscriptSelection {
    anchor: f32,
    end: f32,
}

impl TranscriptSelection {
    pub(crate) fn load(ui: &egui::Ui, id: egui::Id) -> Option<Self> {
        if ui.input(|i| i.pointer.any_pressed() || i.key_pressed(egui::Key::Escape)) {
            return None;
        }
        ui.data(|d| d.get_temp::<Option<Self>>(id)).flatten().filter(|_| {
            ui.ctx().plugin::<egui::text_selection::LabelSelectionState>().lock().has_selection()
        })
    }

    pub(crate) fn update(selection: &mut Option<Self>, ui: &egui::Ui, viewport: egui::Rect, offset: f32)
        -> (Option<egui::Rangef>, f32)
    {
        let Some(selection) = selection else { return (None, 0.0) };
        let to_content = |y: f32| offset + y - viewport.top();
        let (position, down, released, dt) = ui.input(|i| {
            (i.pointer.interact_pos(), i.pointer.primary_down(), i.pointer.primary_released(), i.stable_dt)
        });
        let mut delta = 0.0;
        if let Some(pos) = position.filter(|_| down || released) {
            selection.end = to_content(pos.y).max(0.0);
            if down {
                let outside = pos.y - pos.y.clamp(viewport.top(), viewport.bottom());
                if outside != 0.0 {
                    delta = outside.signum() * (80.0 + 8.0 * outside.abs()).min(1000.0) * dt.min(0.05);
                }
            }
        }
        let to_screen = |y: f32| viewport.top() + y - offset;
        // Include the glyph row on either side of the cursor.
        let margin = 2.0 * CLI_FONT_SIZE;
        (Some(egui::Rangef::new(to_screen(selection.anchor.min(selection.end)) - margin,
            to_screen(selection.anchor.max(selection.end)) + margin)), delta)
    }

    pub(crate) fn start(ui: &egui::Ui, viewport: egui::Rect, offset: f32) -> Option<Self> {
        let pos = ui.input(|i| i.pointer.interact_pos().filter(|_| i.pointer.primary_pressed()))?;
        if !viewport.contains(pos) || ui.ctx().output(|o| o.cursor_icon) != egui::CursorIcon::Text
            || !ui.ctx().plugin::<egui::text_selection::LabelSelectionState>().lock().has_selection() {
            return None;
        }
        let anchor = offset + pos.y - viewport.top();
        Some(Self { anchor, end: anchor })
    }
}

// The button overlays the block, so hovering neither reflows text nor changes
// the measured height of a virtual row.
fn copy_block(ui: &mut egui::Ui, block: &egui::Response, text: impl FnOnce() -> String) {
    let label = crate::tr!("Block kopieren");
    let size = egui::vec2(24.0, 20.0);
    let id = block.id.with("copy-block");
    let clip = ui.data(|d| d.get_temp::<egui::Rect>(ui.layer_id().id.with("transcript-selection-clip")))
        .map_or_else(|| ui.clip_rect(), |clip| clip.intersect(ui.clip_rect()));
    let visible = block.rect.intersect(clip);
    if !visible.is_positive() || (!ui.rect_contains_pointer(visible)
        && !ui.ctx().memory(|m| m.has_focus(id))) {
        return;
    }
    let rect = egui::Rect::from_min_size(visible.right_top() + egui::vec2(-size.x - 3.0, 2.0), size);
    let response = ui.interact(rect.intersect(clip), id, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let fill = if response.hovered() || response.has_focus() { design::HOVER_FILL } else { TOOL_BACKGROUND };
    let painter = ui.painter().with_clip_rect(clip);
    painter.rect_filled(rect, 3.0, fill);
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, egui_phosphor::regular::COPY_SIMPLE,
        FontId::proportional(15.0), TOOL_CALL);
    if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(label).clicked() {
        let text = text();
        if !text.is_empty() { ui.ctx().copy_text(text); }
    }
}

pub fn transcript_style(ui: &mut egui::Ui) {
    let height = line_height(ui);
    let style = ui.style_mut();
    style.wrap_mode = Some(egui::TextWrapMode::Wrap);
    style.override_font_id = Some(FontId::monospace(CLI_FONT_SIZE));
    for (key, size) in [
        (egui::TextStyle::Body, CLI_FONT_SIZE),
        (egui::TextStyle::Button, CLI_FONT_SIZE),
        (egui::TextStyle::Small, 12.0),
        (egui::TextStyle::Heading, 16.0),
        (egui::TextStyle::Monospace, CLI_FONT_SIZE),
    ] {
        style
            .text_styles
            .insert(key, FontId::new(size, FontFamily::Monospace));
    }
    // CommonMark wraps inline widgets into rows. Vertical item spacing is added
    // between every such row, not just between paragraphs: CLI rows need none.
    style.spacing.item_spacing = egui::vec2(8.0, 0.0);
    style.spacing.interact_size.y = height;
    style.spacing.button_padding.y = 0.0;
    style.visuals.override_text_color = None;
    style.visuals.widgets.noninteractive.fg_stroke.color = TEXT;
    style.visuals.widgets.active.fg_stroke.color = EMPHASIS;
    style.visuals.hyperlink_color = BLUE;
    style.visuals.code_bg_color = Color32::from_rgb(22, 25, 31);
    style.url_in_tooltip = true;
}

const MAX_MARKDOWN_BYTES: usize = 64 * 1024;

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/conversation/support/is_prompt_markdown.rs"));

fn has_markdown_formatting(text: &str, reject_html: bool) -> bool {
    use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};

    let mut formatted = false;
    for event in Parser::new_ext(text, Options::ENABLE_TABLES) {
        match event {
            // Prompt text can contain literal XML or HTML-like delimiters.
            // The Markdown viewer doesn't display all HTML events.
            Event::Html(_) | Event::InlineHtml(_) if reject_html => return false,
            Event::Start(Tag::Heading { .. } | Tag::List(_) | Tag::BlockQuote(_)
                | Tag::CodeBlock(CodeBlockKind::Fenced(_)) | Tag::Table(_)
                | Tag::Strong | Tag::Emphasis | Tag::Link { .. }) | Event::Code(_) | Event::Rule => formatted = true,
            _ => {}
        }
    }
    formatted
}

fn prompt_text(ui: &mut egui::Ui, cache: &mut CommonMarkCache, text: &str) {
    prompt_text_with_links(ui, cache, text, &mut |_| {});
}

fn prompt_text_with_links(ui: &mut egui::Ui, cache: &mut CommonMarkCache, text: &str, local: &mut impl FnMut(&str)) {
    if markdown_prepare::is_prompt(ui.ctx(), text) {
        // The enclosing prompt already copies its exact source, not a rendered fragment.
        render_markdown_links(ui, cache, text, false, local);
    } else {
        read_text(ui, text, true);
    }
}

pub(crate) fn markdown(ui: &mut egui::Ui, app: &mut App, text: &str) {
    render_markdown(ui, &mut app.markdown_cache, text, true);
}

fn render_markdown(ui: &mut egui::Ui, cache: &mut CommonMarkCache, text: &str, copy: bool) {
    render_markdown_links(ui, cache, text, copy, &mut |_| {});
}

fn render_markdown_links(ui: &mut egui::Ui, cache: &mut CommonMarkCache, text: &str, copy: bool, local: &mut impl FnMut(&str)) {
    let literals = markdown_prepare::literals(ui.ctx(), text);
    if !literals.is_empty() {
        let mut start = 0;
        for range in literals.iter().cloned() {
            render_markdown_links(ui, cache, &text[start..range.start], copy, local);
            let source = &text[range.clone()];
            let block = ui.scope(|ui| read_text(ui, source, true));
            if copy { copy_block(ui, &block.response, || source.to_owned()); }
            start = range.end;
        }
        render_markdown_links(ui, cache, &text[start..], copy, local);
        return;
    }
    if text.len() > MAX_MARKDOWN_BYTES {
        // Expensive Markdown can fall back to plain text, never to hidden sections.
        let block = ui.scope(|ui| read_text(ui, text, true));
        if copy { copy_block(ui, &block.response, || text.to_owned()); }
    } else {
        // Never load images or local files during Markdown rendering. File link
        // clicks are handled separately by the workspace preview flow.
        let prepared = markdown_prepare::get(ui.ctx(), text);
        let safe = &prepared.safe;
        let viewer = |ui: &mut egui::Ui, cache: &mut CommonMarkCache, prose: &markdown_prepare::Prose, local: &mut dyn FnMut(&str)| {
            let text = &safe[prose.range.clone()];
            if !text.trim().is_empty() {
                // Preserve padded logs as wrapped plain text, but let CommonMark
                // wrap actual Markdown. Source tokens such as link destinations
                // may be much wider than the text actually displayed.
                let block = ui.scope(|ui| {
                    ui.set_min_width(ui.available_width());
                    if prose.needs_plain_wrap(ui) && !prose.formatted {
                        let text = text.trim_end();
                        // A fenced block inside a quote leaves its opening quote
                        // marker in the preceding source slice.
                        let text = text.strip_suffix("\n>").unwrap_or(text).trim_end();
                        read_text(ui, text, true);
                    } else {
                        for link in &prose.links { cache.add_link_hook(link.as_str()); }
                        egui_commonmark::CommonMarkViewer::new()
                            .explicit_image_uri_scheme(true)
                            .show(ui, cache, text);
                        for link in &prose.links {
                            if cache.remove_link_hook(link) == Some(true) && !link.starts_with("yoloforge:") { local(link); }
                        }
                    }
                });
                if copy { copy_block(ui, &block.response, || text.trim_end().to_owned()); }
            }
        };
        for (index, block) in prepared.blocks.iter().enumerate() {
            let prose = &prepared.prose[index];
            viewer(ui, cache, prose, local);
            ui.push_id(("transcript-block", index), |ui| {
                if let markdown_prepare::Content::Code(language, code) = &block.content {
                    // CommonMark uses a TextEdit here, which has its own text
                    // viewport. Code in the transcript should wrap like tool
                    // output and never scroll independently of the transcript.
                    let gap = line_height(ui) * 0.5;
                    if !safe[prose.range.clone()].trim().is_empty() {
                        ui.add_space(gap);
                    }
                    let code = code.strip_suffix('\n').unwrap_or(code);
                    let response = code_block_frame(ui, code, language.as_deref().or_else(|| inferred_code_language(code)));
                    if copy { copy_block(ui, &response, || code.to_owned()); }
                    if !safe[block.range.end..].trim().is_empty() {
                        ui.add_space(gap);
                    }
                } else if let markdown_prepare::Content::Table(table) = &block.content {
                    let text = &safe[block.range.clone()];
                    let block = ui.scope(|ui| table.show(ui, local));
                    if copy { copy_block(ui, &block.response, || text.to_owned()); }
                }
            });
        }
        viewer(ui, cache, prepared.prose.last().unwrap(), local);
    }
}

fn code_block(ui: &mut egui::Ui, code: &str, language: Option<&str>) {
    let response = code_block_frame(ui, code, language);
    copy_block(ui, &response, || code.to_owned());
}

fn code_block_frame(ui: &mut egui::Ui, code: &str, language: Option<&str>) -> egui::Response {
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            read_code(ui, code, language);
        }).response
}

fn is_json_document(text: &str) -> bool {
    text.trim_start().starts_with(['{', '[']) && serde_json::from_str::<Value>(text).is_ok()
}

fn inferred_code_language(code: &str) -> Option<&'static str> {
    // Be conservative with unlabelled blocks: logs and command output are
    // also rendered as code. These markers identify Rust snippets.
    (code.contains("embedded_prompt!(") || code.contains("format!(")
        || code.lines().any(|line| {
            // `rg -n` can interleave numbered matches with raw source from `sed`.
            let line = line.split_once(':')
                .filter(|(number, _)| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
                .map_or(line, |(_, source)| source)
                .trim_start();
            line.starts_with("use ") && line.ends_with(';') && line.contains("::")
                || (line.starts_with("fn ") || line.starts_with("pub fn ")) && line.contains('(')
        })).then_some("rs")
}

const MAX_HIGHLIGHT_BYTES: usize = 16 * 1024;

fn read_code(ui: &mut egui::Ui, code: &str, language: Option<&str>) {
    read_code_with_limit(ui,code,language,MAX_HIGHLIGHT_BYTES);
}

fn read_code_with_limit(ui: &mut egui::Ui,code: &str,language: Option<&str>,limit: usize) {
    if let Some(language) = language.filter(|_| code.len() <= limit) {
        use egui_extras::syntax_highlighting::{highlight, CodeTheme};

        let mut job = highlight(ui.ctx(), ui.style(), &CodeTheme::dark(CLI_FONT_SIZE), code, language);
        job.wrap.max_width = ui.available_width();
        job.wrap.break_anywhere = true;
        ui.add(egui::Label::new(job).wrap().selectable(true));
    } else {
        read_text(ui, code, true);
    }
}

fn read_activity_output(ui: &mut egui::Ui, output: &str, shell: bool) {
    let language = if shell && output.len() <= MAX_HIGHLIGHT_BYTES {
        inferred_code_language(output)
    } else {
        None
    };
    read_code(ui, output, language);
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/conversation/support/markdown_needs_plain_wrap.rs"));

fn markdown_code_blocks(text: &str) -> Vec<(Range<usize>, (Option<String>, String))> {
    use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

    let mut blocks = Vec::new();
    let mut code = None;
    for (event, range) in Parser::new_ext(text, Options::ENABLE_TABLES).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let language = match kind {
                    CodeBlockKind::Fenced(info) => info.split_whitespace().next()
                        .map(|name| match name.to_ascii_lowercase().as_str() {
                            "rust" => "rs".to_owned(),
                            other => other.to_owned(),
                        }),
                    CodeBlockKind::Indented => None,
                };
                code = Some((language, String::new()));
            }
            Event::Text(text) => {
                if let Some((_, code)) = &mut code {
                    code.push_str(&text);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(code) = code.take() {
                    blocks.push((range, code));
                }
            }
            _ => {}
        }
    }
    blocks
}

fn markdown_without_images(text: &str) -> std::borrow::Cow<'_, str> {
    let mut positions = pulldown_cmark::Parser::new_ext(text, pulldown_cmark::Options::ENABLE_TABLES)
        .into_offset_iter()
        .filter_map(|(event, range)| {
            matches!(
                event,
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::Image { .. })
            )
            .then_some(range.start)
        })
        .collect::<Vec<_>>();
    if positions.is_empty() {
        return std::borrow::Cow::Borrowed(text);
    }
    positions.sort_unstable();
    positions.dedup();
    let mut safe = String::with_capacity(text.len() + positions.len());
    let mut start = 0;
    for position in positions {
        safe.push_str(&text[start..position]);
        safe.push('\\');
        start = position;
    }
    safe.push_str(&text[start..]);
    std::borrow::Cow::Owned(safe)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/conversation/support/message.rs"));

pub(crate) fn older_history_control(ui: &mut egui::Ui, loading: bool, blocked: Option<&str>) -> bool {
    // Reserve the same row for the link and its ASCII animation.
    let height = line_height(ui) + 8.0;
    transcript_text(ui, |ui| ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), height),
        egui::Layout::left_to_right(egui::Align::Center), |ui| {
        if loading {
            if ui.is_rect_visible(ui.max_rect()) {
                let frame = (ui.input(|i| i.time) * 8.0) as usize % 4;
                let _spinner = ui.colored_label(MUTED, ["|", "/", "-", "\\"][frame])
                    .on_hover_text(crate::tr!("Ältere Einträge werden gerade geladen."));
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-opencode-older-spinner"), _spinner.rect));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(125));
            }
            return false;
        }
        let link = ui.add_enabled(blocked.is_none(), egui::Link::new(crate::tr!("Ältere Einträge laden...")))
            .on_disabled_hover_text(blocked.unwrap_or_default());
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("test-opencode-older-link"), link.rect));
        link.clicked()
    }).inner).inner
}

pub(crate) fn restore_history_anchor(ui: &mut egui::Ui, app: &mut App, rows: &[DisplayRow<'_>],
    show_versions: bool, visible_top: f32, (key, y): (egui::Id, f32),
) {
    let Some(index) = rows.iter().position(|row| row.contains_anchor(key, show_versions)) else { return; };
    // Measure to the same row at the current width, including any wrapped or
    // expanded content and the disappearing final link.
    let rows_top = ui.next_widget_position().y;
    let mut measure = ui.new_child(egui::UiBuilder::new().id_salt("measure-history-prefix"));
    measure.set_invisible();
    let start = measure.next_widget_position().y;
    for row in &rows[..index] {
        show_display_row(&mut measure, app, row, show_versions, false);
        let height = line_height(&mut measure);
        measure.add_space(height);
    }
    let mut target = rows_top + measure.next_widget_position().y - start;
    if matches!(&rows[index], DisplayRow::Activity(items) if items.iter().any(|item| item.expansion_key() == key)) {
        show_display_row(&mut measure, app, &rows[index], show_versions, false);
        if let Some(rect) = rows[index].expanded_anchor_rect(&measure,key) {
            target = rows_top + rect.top() - start;
        }
    }
    let delta = target - (visible_top + y);
    if delta.abs() > 0.5 {
        ui.scroll_with_delta_animation(egui::vec2(0.0, -delta), egui::style::ScrollAnimation::none());
        ui.ctx().request_discard("keep the OpenCode history anchor visible");
    }
}

pub(crate) fn history_row_anchor(ui: &egui::Ui, row: &DisplayRow<'_>, versions: bool, top: f32, visible: egui::Rect) -> (egui::Id, f32) {
    if let DisplayRow::Activity(items) = row {
        if !ui.data(|data| items.iter().any(|item| data.get_temp::<bool>(item.expansion_key()).unwrap_or_default())) {
            return (row.anchor_key(versions), top - visible.top());
        }
        for item in items {
            if let Some(rect) = ui.data(|data| data.get_temp::<egui::Rect>(item.expansion_key().with("rect"))) {
                if rect.top() <= visible.top() && rect.bottom() > visible.top() {
                    return (item.expansion_key(), rect.top() - visible.top());
                }
            }
        }
    }
    (row.anchor_key(versions), top - visible.top())
}

/// Draw the same transcript row in the session and in the passive text preview.
pub fn show_display_row(
    ui: &mut egui::Ui,
    app: &mut App,
    row: &DisplayRow<'_>,
    versions: bool,
    preview: bool,
) -> bool {
    match row {
        DisplayRow::Original(TranscriptRow::Message(command, entry)) => {
            let row_id = row.anchor_key(versions);
            return ui.push_id(row_id, |ui|
                message_content(ui, app, *command, entry, versions, None, true, preview).changed()).inner;
        }
        DisplayRow::Original(TranscriptRow::Question(q)) => {
            ui.push_id(("question", q.id), |ui| question(ui, q, (!preview).then_some(app)));
        }
        DisplayRow::Original(TranscriptRow::Factory(step)) => {
            let clicked=ui.push_id(step.key(),|ui|step.show(ui)).inner;
            if clicked && !preview {
                if let crate::project_merger_view::TimelineStep::Release(run)=step {
                    crate::releases::output_in_session(app,run.project,run.id);
                    return false;
                }
            }
            if !preview {
                if let crate::project_merger_view::TimelineStep::Handoff(event)=step {
                    if let Some(id)=event.release {
                        if let Some(tab)=app.active_tab.checked_sub(1).and_then(|i|app.tabs.get(i)) {
                            if ui.link(crate::tr!("Zugehöriges Release-Log öffnen")).clicked() {
                                crate::releases::output_in_session(app,tab.project,id);
                            }
                        }
                    }
                }
            }
            return clicked;
        },
        DisplayRow::MessageSlice(command, entry, range, tail) => {
            return ui.push_id(("slice", message_identity(entry), range.start), |ui|
                message_content(ui, app, *command, entry, false, Some(range.clone()), *tail, preview).changed()).inner;
        }
        DisplayRow::Activity(items) => return activity_group(ui, items).clicked(),
    }
    false
}

/// Project painted transcript text instead of maintaining a second set of
/// Markdown, tool, and message formatting rules for the Overview.
#[derive(Clone, Debug)]
pub(crate) struct PreviewLine {
    pub job: egui::text::LayoutJob,
    pub active: bool,
}

impl From<egui::text::LayoutJob> for PreviewLine {
    fn from(job: egui::text::LayoutJob) -> Self { Self { job, active: false } }
}

fn preview_activity_id() -> egui::Id { egui::Id::new("preview-activity-rows") }

pub(crate) fn preview_lines(app: &mut App, root: CommandId, mut entries: Vec<(CommandId, Arc<ArchivedMessage>)>, count: usize) -> Vec<PreviewLine> {
    fold_turn_outcomes(&mut entries);
    fold_publication_into_footer(&mut entries, app.snapshot.as_deref());
    let history = app.tabs.iter().filter(|tab| tab.root == root)
        .flat_map(|tab| tab.question_details.iter().map(|(id, question)| (*id, question.clone())))
        .collect();
    let mut rows = transcript_rows_with_history(entries, app.snapshot.as_deref(), root, None, &history);
    // The card is a passive projection of available transcript content, not a
    // question detail view. A metadata receipt has no text to render and no
    // detail-loading lifecycle here. Keep the original native message/tool rows;
    // render a Factory answer only when its actual details are already available.
    rows.retain(|row| !matches!(row, TranscriptRow::Question(q)
        if crate::model::question_blocks_prompt(q) || crate::model::question_metadata_only(q)));
    let rows = display_rows_with_execution(&rows, false, app.snapshot.as_deref());
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    let session_markdown_cache = std::mem::take(&mut app.markdown_cache);
    let mut lines = Vec::new();
    for row in rows.iter().rev() {
        let output = ctx.run(egui::RawInput {
            // Collect logical lines, not wraps at the width of the Overview card.
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(160_000.0, 80_000.0))),
            ..Default::default()
        }, |ctx| {
            ctx.data_mut(|data| data.insert_temp(preview_activity_id(), Vec::<f32>::new()));
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.disable();
                transcript_style(ui);
                show_display_row(ui, app, row, false, true);
            });
        });
        let active_rows = ctx.data(|data| data.get_temp::<Vec<f32>>(preview_activity_id())).unwrap_or_default();
        let mut fragments = Vec::new();
        for shape in output.shapes {
            if let egui::Shape::Text(text) = shape.shape {
                let mut offset = 0;
                for row in &text.galley.rows {
                    let content = row.text();
                    let end = offset + content.len();
                    if !content.trim().is_empty() && !content.chars().all(|c| ('\u{e000}'..='\u{f8ff}').contains(&c)) {
                        let source = &text.galley.job;
                        let mut job = egui::text::LayoutJob::default();
                        if source.text.get(offset..end) == Some(content.as_str()) {
                            for section in &source.sections {
                                let start = section.byte_range.start.max(offset);
                                let stop = section.byte_range.end.min(end);
                                if start >= stop { continue; }
                                let mut format = section.format.clone();
                                if format.color == Color32::PLACEHOLDER { format.color = text.fallback_color; }
                                job.append(&source.text[start..stop], 0.0, format);
                            }
                        } else {
                            job.append(&content, 0.0, egui::TextFormat::simple(FontId::monospace(CLI_FONT_SIZE), text.fallback_color));
                        }
                        fragments.push((row.rect().translate(text.pos.to_vec2()), job));
                    }
                    offset = end + usize::from(row.ends_with_newline);
                }
            }
        }
        fragments.sort_by(|(a, _), (b, _)| a.center().y.total_cmp(&b.center().y));
        let mut rendered: Vec<Vec<(egui::Rect, egui::text::LayoutJob)>> = Vec::new();
        for (rect, content) in fragments {
            if let Some(line) = rendered.last_mut().filter(|line| (rect.center().y - line[0].0.center().y).abs() <= 2.0) {
                line.push((rect, content));
            } else {
                rendered.push(vec![(rect, content)]);
            }
        }
        lines.extend(rendered.into_iter().rev().take(count - lines.len()).map(|mut parts| {
            let active = active_rows.iter().any(|top| (parts[0].0.top() - top).abs() <= 4.0);
            parts.sort_by(|(a, _), (b, _)| a.left().total_cmp(&b.left()));
            let mut line = egui::text::LayoutJob::default();
            let mut right = f32::INFINITY;
            for (rect, job) in parts {
                if rect.left() > right + 1.0 && !line.text.ends_with(char::is_whitespace) && !job.text.starts_with(char::is_whitespace) {
                    line.append(" ", 0.0, egui::TextFormat::simple(FontId::monospace(CLI_FONT_SIZE), TEXT));
                }
                for section in job.sections {
                    line.append(&job.text[section.byte_range], 0.0, section.format);
                }
                right = rect.right();
            }
            PreviewLine { job: line, active }
        }));
        if lines.len() == count { break; }
    }
    app.markdown_cache = session_markdown_cache;
    lines.reverse();
    lines
}

fn reviewer_decision(parts: &[Part<'_>]) -> Option<(usize, ReviewerDecision)> {
    let mut texts = parts.iter().enumerate().filter_map(|(index, part)| match part {
        Part::Text(text) => Some((index, *text)),
        _ => None,
    });
    let (first, text) = texts.next()?;
    let text = if let Some((_, next)) = texts.next() {
        // The Runner joins the assistant's text parts with newlines as well.
        let mut joined = format!("{text}\n{next}");
        for (_, text) in texts {
            joined.push('\n');
            joined.push_str(text);
        }
        std::borrow::Cow::Owned(joined)
    } else {
        std::borrow::Cow::Borrowed(text)
    };
    Some((first, serde_json::from_str(text.trim()).ok()?))
}

fn show_reviewer_decision(ui: &mut egui::Ui, decision: &ReviewerDecision) {
    use egui_phosphor::regular::{CHECK_CIRCLE, WARNING_CIRCLE};
    let (label, icon, color) = match decision {
        ReviewerDecision::Approve { .. } => (crate::tr!("Freigegeben"), CHECK_CIRCLE, GREEN),
        ReviewerDecision::ApproveDecision { .. } => (crate::tr!("Entscheidung freigegeben"), CHECK_CIRCLE, GREEN),
        ReviewerDecision::Rework { .. } => (crate::tr!("Nacharbeit erforderlich"), WARNING_CIRCLE, AMBER),
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(icon).size(15.0).color(color));
        ui.label(RichText::new(label).monospace().strong().color(color));
    });
    let nonblank = |text: &&str| !text.trim().is_empty();
    match decision {
        ReviewerDecision::Approve { no_change_reason } => {
            if let Some(reason) = no_change_reason.as_deref().filter(nonblank) {
                read_text(ui, reason, true);
            }
        }
        ReviewerDecision::ApproveDecision { no_change_reason } => {
            if !no_change_reason.trim().is_empty() {
                read_text(ui, no_change_reason, true);
            }
        }
        ReviewerDecision::Rework { problem, evidence, followup } => {
            if let Some(problem) = problem.as_deref().filter(nonblank) {
                ui.push_id("problem", |ui| read_text(ui, problem, true));
            }
            if let Some(evidence) = evidence.as_deref().filter(nonblank) {
                ui.push_id("evidence", |ui| read_text(ui, &crate::tr!("Beleg: {}", evidence), true));
            }
            if !followup.trim().is_empty() {
                ui.push_id("followup", |ui| read_text(ui, &crate::tr!("Gewünschte Änderung: {}", followup), true));
            }
        }
    }
}

fn message_content(
    ui: &mut egui::Ui,
    app: &mut App,
    command: CommandId,
    entry: &Arc<ArchivedMessage>,
    versions: bool,
    range: Option<Range<usize>>,
    tail: bool,
    preview: bool,
) -> egui::Response {
    let value = &entry.message;
    if empty_user(value) && value.as_object().is_some_and(|object|object.keys().all(|key|
        matches!(key.as_str(),"id"|"type"|"role"|"time"|"text"|"content"|"parts"|"error"))) {
        return ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover());
    }
    let role = value["type"]
        .as_str()
        .or(value["role"].as_str())
        .unwrap_or("unknown");
    let user = role == "user";
    let direct_suggestion = (!preview && !versions).then(|| {
        let action = direct_action(value)?;
        let index = app.active_tab.checked_sub(1)?;
        let tab = app.tabs.get(index)?;
        if !tab.archives.contains_key(&command) { return None; }
        if app.tab_prompt_pending(index) { return None; }
        let messages = ordered_messages(tab.archives.iter().flat_map(|(id, entries)|
            entries.iter().map(move |entry| (*id, entry.clone()))), false, Some(&tab.message_positions));
        if latest_action_message(messages.iter().map(|(_, entry)| &entry.message))
            .is_none_or(|latest| latest["id"].as_str().filter(|id| !id.is_empty())
                .map_or(latest != value, |id| value["id"] != id)) { return None; }
        let direct = app.snapshot.as_ref()?.directs.iter().find(|d| Some(d.id) == tab.direct_id)?;
        // The latest completed native answer is authoritative. Snapshot/result
        // processing can still report "working" after this answer is available.
        if !crate::directs::accepts_actions(direct) || direct.queue_wait.is_some()
        { return None; }
        Some((direct.clone(), action))
    }).flatten();
    let can_show_decision = !versions && role == "assistant" && value["error"].is_null()
        && value["finish"].as_str().is_none_or(|finish| finish == "stop");
    let mut snapshot = if user || can_show_decision { app.snapshot.clone() } else { None };
    if let Some(snapshot) = &mut snapshot {
        let snapshot = std::sync::Arc::make_mut(snapshot);
        for detail in app.tabs.iter().flat_map(|tab| tab.execution_details.values()) {
            if let Some(command) = snapshot.commands.iter_mut().find(|c| c.id == detail.id) {
                *command = detail.clone();
            }
        }
    }
    let owner=snapshot.as_ref().and_then(|s| {
        let archive=s.commands.iter().find(|c|c.id==command)?;
        s.commands.iter().find(|c|c.session_root()==archive.session_root()
            && value["id"].as_str()==Some(agent_message_id(c.id).as_str()))
    });
    let agent_spec=owner.or_else(||snapshot.as_ref().and_then(|s|s.commands.iter().find(|c|c.id==command)))
        .and_then(|c|c.agent_spec.as_ref());
    let factory_prompt = user && owner.is_some_and(|c| c.agent_spec.as_ref().is_some_and(|spec| {
        let user_input = if !spec.files.is_empty() || !spec.images.is_empty() {
            Some(true)
        } else {
            // Compact Merger entries omit nonempty user text; only a full
            // execution can treat an absent original as no user input.
            spec.user_prompt.as_ref().map(|text| !text.is_empty()).or_else(|| {
                (spec.role == MERGER_ROLE && app.tabs.iter().any(|tab| tab.execution_details.contains_key(&c.id)))
                    .then_some(false)
            })
        };
        is_factory_generated_prompt(&spec.role, spec.manual_turn, user_input)
    }));
    let review_reply = can_show_decision && agent_spec.is_some_and(|spec| spec.role == "reviewer");
    let orchestrator_reply = can_show_decision && agent_spec.is_some_and(|spec|
        !spec.manual_turn && matches!(spec.role.as_str(), "orchestrator" | "orchestrator-question" | "orchestrator-memory"));
    let width = ui.available_width();
    if role == PUBLICATION_ARCHIVE_TYPE {
        return publication_notice(ui, app, command, value);
    }
    if role == "idle" {
        return egui::Frame::new().inner_margin(egui::Margin::symmetric(LOG_INSET, 0)).show(ui, |ui| {
            if versions || !native_blocks::idle(ui,value) {json_read(ui,value);}
        }).response;
    }
    if role == "compaction" {
        return ui.scope(|ui| {
            transcript_style(ui);
            compaction(ui, app, value);
            if versions {
                revision_label(ui, entry);
            }
        }).response;
    }
    // Reserve the background layer before text; paint background and marker
    // from the very same rect afterwards, with no differing frame margins.
    let background = user.then(|| ui.painter().add(egui::epaint::Shape::Noop));
    let inset = if user { LOG_INSET } else { 0 };
    let frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(inset, 0));
    let content = parts(value);
    let mut target = None;
    let mut local = |link: &str| target = Some(link.to_owned());
    let mut resized = false;
    let mut response = frame
        .show(ui, |ui| {
            ui.set_min_width((width - 2.0 * inset as f32).max(1.0));
            transcript_style(ui);
            if user {
                let height = line_height(ui);
                ui.add_space(height);
            }
            if factory_prompt {
                ui.label(RichText::new(crate::tr!("Factory-Auftrag · Prompt")).monospace().color(PETROL));
            }
            if user {
                if let Some(text) = value["text"].as_str() {
                    resized |= native_blocks::prompt(ui,&mut app.markdown_cache,text,agent_spec,owner.is_some(),&mut local);
                }
            }
            let log_inset = if user { 0 } else { LOG_INSET };
            let retry = (role == "assistant").then(|| native_blocks::retry_info(value)).flatten();
            let turn_error = &value["_factory_turn_marker"]["error"];
            let literal_fallback = content.is_empty() && value["error"].is_null() && turn_error.is_null()
                && !has_archive_inline_files(value)
                && value[ARCHIVE_FILES_KEY].as_array().is_none_or(Vec::is_empty);
            if literal_fallback && retry.is_none() {
                log_line(ui, log_inset, |ui| {
                    if let Some(model) = (!versions).then(|| native_blocks::empty_assistant_model(value)).flatten() {
                        ui.colored_label(MUTED, crate::tr!("Modellantwort ohne Text · {}", model));
                    } else {
                        json_read(ui, value);
                    }
                });
            }
            let decision = review_reply.then(|| reviewer_decision(&content)).flatten();
            for index in range.unwrap_or(0..content.len()) {
                let part = &content[index];
                ui.push_id(("content", index), |ui| match part {
                    Part::Text(text) if !user || value["text"].as_str() != Some(text) => {
                        if user {
                            resized |= native_blocks::prompt(ui,&mut app.markdown_cache,text,agent_spec,owner.is_some(),&mut local);
                        } else if let Some((first, decision)) = &decision {
                            if index == *first {
                                log_line(ui, LOG_INSET, |ui| show_reviewer_decision(ui, decision));
                            }
                        } else {
                            log_line(ui, LOG_INSET, |ui| {
                                if orchestrator_reply && is_json_document(text) {
                                    // Render the original bytes, including key order and escapes.
                                    code_block(ui, text, Some("json"));
                                } else {
                                    // Strip the action independently of availability. Otherwise
                                    // archived/obsolete actions become external Markdown links.
                                    let body = crate::directs::suggestion(text).map_or(*text, |(_, brief)| brief);
                                    render_markdown_links(ui, &mut app.markdown_cache, body, true, &mut local);
                                }
                            });
                        }
                    }
                    Part::Text(_) => {}
                    Part::Reasoning(text) => log_line(ui, log_inset, |ui| {
                        egui::CollapsingHeader::new(RichText::new(crate::tr!("Überlegungen")).color(MUTED))
                            .show(ui, |ui| markdown(ui, app, text));
                    }),
                    Part::EncryptedReasoning => {}
                    Part::Tool(tool) => render_tool_row_active(ui, tool,
                        Some(ToolSelection::new(command, entry, Some(index), tool, versions)), TOOL_BACKGROUND,
                        tool_running(tool) && !activity_turn_complete(value)
                            && !app.snapshot.as_ref().is_some_and(|snapshot| snapshot.commands.iter()
                                .any(|run| run.id == command && agent_execution_finished(run)))),
                    Part::Other(other) => log_line(ui, log_inset, |ui| {
                        if other["type"] == "file" {
                            ui.colored_label(
                                MUTED,
                                crate::tr!("Anhang: {}", other["name"].as_str().unwrap_or(crate::tr!("Datei"))),
                            );
                        } else {
                            // Unknown native content is still content. Render it
                            // literally instead of hiding it behind a disclosure.
                            json_read(ui, other);
                        }
                    }),
                });
            }
            if tail {
                if let Some((attempt, detail)) = retry {
                    native_blocks::retry(ui, value, attempt, detail);
                } else if role == "assistant" && !literal_fallback && !value["retry"].is_null() {
                    log_line(ui, log_inset, |ui| json_read(ui, &value["retry"]));
                }
                if !turn_error.is_null() && value["error"]!=*turn_error {
                    native_blocks::failure(ui, turn_error, "turn-error", crate::tr!("Turn fehlgeschlagen"));
                }
                if let Some(error) = value.get("error").filter(|v| !v.is_null()) {
                    native_blocks::failure(ui, error, "model-error", crate::tr!("Modellanfrage fehlgeschlagen"));
                }
                attachments(ui, app, command, entry, preview, log_inset);
                if !versions {
                    if let Some(mut footer) = response_footer(value, &content) {
                        if value["_factory_footer_integrated"].as_bool() == Some(true) {
                            footer.push_str(" · ");
                            footer.push_str(crate::tr!("Worktree integriert"));
                        }
                        let height = line_height(ui);
                        ui.add_space(height);
                        log_line(ui, LOG_INSET, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                native_blocks::turn_icon(ui,&value["_factory_turn_marker"]);
                                ui.add(egui::Label::new(RichText::new(&footer).monospace().color(MUTED))
                                    .truncate()).on_hover_text(footer);
                            });
                        });
                    }
                    if let Some((direct, (_, action, brief))) = &direct_suggestion {
                        let message = value["id"].as_str().map(str::to_owned)
                            .unwrap_or_else(|| format!("{command}/{}", entry.sequence));
                        let height = line_height(ui);
                        ui.add_space(height);
                        log_line(ui, LOG_INSET, |ui| crate::directs::action_link(ui, app, direct, &message, *action, brief));
                    }
                }
            }
            if versions {
                revision_label(ui, entry);
            }
            if user {
                let height = line_height(ui);
                ui.add_space(height);
            }
        })
        .response;
    if let Some(target) = target { open_file_preview(ui.ctx(), app, command, target); }
    if let Some(background) = background {
        let (fill, marker) = if factory_prompt { (FACTORY_BACKGROUND, PETROL) } else { (USER_BACKGROUND, BLUE) };
        paint_marked_background(ui, background, response.rect, fill, marker, USER_MARKER_WIDTH);
        let texts = || content.iter().filter_map(|part| match part {
            Part::Text(text) => Some(*text),
            _ => None,
        });
        if texts().next().is_some() {
            copy_block(ui, &response, || texts().collect::<Vec<_>>().join("\n"));
        }
    }
    if resized { response.mark_changed(); }
    response
}

fn revision_label(ui: &mut egui::Ui, entry: &ArchivedMessage) {
    ui.label(RichText::new(format!("Revision {} · {}",
        entry.sample_revision, timestamp(entry.captured_unix_ms))).small().color(MUTED));
}

fn compaction(ui: &mut egui::Ui, app: &mut App, value: &Value) {
    let summary = value["summary"].as_str();
    let error = &value["error"];
    let (label, color) = match value["status"].as_str() {
        Some("running") if summary.is_some() => (crate::tr!("Kontext wird komprimiert …"), MUTED),
        Some("completed") if summary.is_some() => (crate::tr!("Kontext komprimiert"), MUTED),
        Some("failed") if !error.is_null() => (crate::tr!("Kontextkomprimierung fehlgeschlagen"), RED),
        _ => return json_read(ui, value),
    };
    let reason = match value["reason"].as_str() {
        Some("auto") => crate::tr!("automatisch"),
        Some("manual") => crate::tr!("manuell"),
        _ => return json_read(ui, value),
    };
    ui.label(RichText::new(format!("{label} · {reason}")).monospace().color(color));
    if let Some(summary) = summary.filter(|text| !text.trim().is_empty()) {
        markdown(ui, app, summary);
    }
    if !error.is_null() {
        if let Some(detail) = error["message"].as_str().or_else(|| error.as_str())
            .filter(|text| !text.trim().is_empty()) {
            read_text(ui, detail, true);
        } else {
            json_read(ui, error);
        }
    }
}

fn design_error_line(error: &Value) -> String {
    if error_message(error)=="Factory model access not ready" {
        return crate::tr!("Der Modellzugang ist nicht bereit. Factory versucht die Anmeldung zu erneuern. Falls das fehlschlägt, in Settings → Provider erneut anmelden und danach die Session fortsetzen.").into();
    }
    if error_message(error).contains("HTTP 404: 404 page not found") {
        return crate::tr!("Die Modellverbindung wurde unterbrochen, zum Beispiel durch einen Factory-Rollout. Sobald die Verbindung wieder verfügbar ist, kann dieselbe Session fortgesetzt werden. Falls sie nicht automatisch weiterläuft, unten „continue“ senden.").into();
    }
    crate::tr!("Fehler: {}", crate::design::elide_first_line(error_message(error), 240))
}

fn publication_notice(ui: &mut egui::Ui, app: &App, command: CommandId, value: &Value) -> egui::Response {
    let width = ui.available_width();
    egui::Frame::new().inner_margin(egui::Margin::symmetric(22, 0)).show(ui, |ui| {
        ui.set_min_width((width - 44.0).max(1.0));
        if value["id"] != format!("factory_publication_{command}") { return; }
        let Ok(notice) = serde_json::from_value::<PublicationNotice>(value["publication"].clone()) else { return; };
        let merger = app.snapshot.as_ref().filter(|_| matches!(notice.outcome, PublicationOutcome::NotPublished))
            .and_then(|s| s.commands.iter().rev().find(|c| c.id != command
                && c.agent_spec.as_ref().is_some_and(|spec| spec.role == MERGER_ROLE)
                && crate::model::publication_session_source(s, c).is_some_and(|source| source.id == command)));
        let merge = merger.filter(|c| retired_worktree_after_publication(c));
        let (label, color, icon): (String, _, _) = match (notice.outcome, merge) {
            (_, Some(merge)) => {
                let label = merge.workspace_spec.as_ref().map_or_else(
                    || crate::tr!("In den Zielbranch gemergt").to_owned(),
                    |workspace| crate::tr!("In `{branch}` gemergt", branch = workspace.base_branch));
                (label, GREEN, egui_phosphor::regular::CHECK_CIRCLE)
            }
            (PublicationOutcome::Local, _) => (crate::tr!("In den Projektordner übernommen").into(), GREEN, egui_phosphor::regular::CHECK_CIRCLE),
            (PublicationOutcome::Managed, _) => (crate::tr!("Auf dem Factory-Basisbranch veröffentlicht").into(), GREEN, egui_phosphor::regular::CHECK_CIRCLE),
            (PublicationOutcome::Blocked, _) => (crate::tr!("Übernahme blockiert · Details im Log").into(), AMBER, egui_phosphor::regular::WARNING_CIRCLE),
            (PublicationOutcome::NotPublished, _) => {
                let Some(snapshot) = app.snapshot.as_deref() else { return; };
                let Some(source) = snapshot.commands.iter().find(|c| c.id == command) else { return; };
                let report = match &source.result {
                    Some(CommandOutput::Agent { agent }) => agent.summary.as_str(),
                    _ => "",
                };
                let reason = if let Some(merger) = merger.filter(|c| c.state == CommandState::Failed
                    || command_publication_blocked(c)) {
                    let Some(CommandOutput::Agent { agent }) = &merger.result else { return; };
                    let Some(reason) = agent.summary.lines().map(str::trim)
                        .find(|line| !line.is_empty() && !line.starts_with("[yoloforge:")) else { return; };
                    publication_error(ui, crate::tr!("Merge fehlgeschlagen: {reason}", reason = reason), RED);
                    return;
                } else if report.lines().take(2).any(|line| line == NO_GIT_CHANGES_MARKER) {
                    crate::tr!("Keine Codeänderungen zu mergen")
                } else if merger.is_some_and(|c| c.state == CommandState::Accepted) {
                    crate::tr!("Merger arbeitet")
                } else if merger.is_some_and(|c| c.state == CommandState::Pending) {
                    crate::tr!("Merger steht in der Warteschlange")
                } else if snapshot.tickets.iter().any(|t| t.execution_command == Some(command)
                    && t.status.lifecycle() == TicketState::Validating) {
                    crate::tr!("Wartet auf Review")
                } else {
                    // This archived event describes only the local runner.
                    // It isn't evidence for a delivery state or failure reason.
                    return;
                };
                (reason.into(), MUTED, egui_phosphor::regular::INFO)
            }
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
            ui.label(RichText::new(icon).size(15.0).color(color));
            ui.label(RichText::new(label).monospace().color(color));
        });
    }).response
}

fn publication_error(ui: &mut egui::Ui, label: String, color: Color32) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(egui_phosphor::regular::WARNING_CIRCLE).size(15.0).color(color));
        ui.add(egui::Label::new(RichText::new(label).monospace().color(color)).wrap());
    });
}

/// Harness results arrive as synthetic text, not as native OpenCode tool parts.
fn background_shell_result(value: &Value) -> Option<(&str, &str)> {
    let [Part::Text(text)] = parts(value)[..] else { return None };
    let mut rest = text.trim().strip_prefix("<background-result ")?;
    let mut kind = None;
    let mut command = None;
    loop {
        rest = rest.trim_start();
        if let Some(body) = rest.strip_prefix('>') {
            let output = body.strip_suffix("</background-result>")?;
            return Some((command.filter(|_| kind == Some("shell"))?, output.trim_matches(['\r', '\n'])));
        }
        let (name, attr) = rest.split_once('=')?;
        let name = name.trim_end();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
            return None;
        }
        let attr = attr.trim_start();
        let quote = attr.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (content, remainder) = attr[1..].split_once(quote)?;
        // The harness writes command last and may leave shell quotes
        // unescaped. Its multiline envelope ends on a line with `">`;
        // do not mistake an interior shell quote for the attribute end.
        if name == "command" && kind == Some("shell") && !remainder.trim_start().starts_with('>') {
            let end = format!("{quote}>\n");
            let (command, body) = attr[1..].split_once(&end)?;
            let output = body.strip_suffix("</background-result>")?;
            return Some((command, output.trim_matches(['\r', '\n'])));
        }
        match name {
            "kind" => kind = Some(content),
            "command" => command = Some(content),
            _ => {}
        }
        rest = remainder;
    }
}

fn native_activity(ui: &mut egui::Ui, value: &Value, source: Option<ToolSelection>, fill: Color32) {
    native_activity_with_execution(ui, value, source, fill, tool_running(value));
}

fn native_activity_with_execution(ui: &mut egui::Ui, value: &Value, source: Option<ToolSelection>, fill: Color32, active: bool) {
    let role = value["type"].as_str().or(value["role"].as_str());
    let result = (role == Some("synthetic")).then(|| background_shell_result(value)).flatten();
    let (title, output) = if let Some((command, output)) = result {
        (format!("$ {command}"), Some(output))
    } else if role == Some("shell") {
        let command = value["command"].as_str().unwrap_or_default();
        (format!("$ {command}"), value["output"]["output"].as_str())
    } else {
        let title = value["name"].as_str().or(value["description"].as_str())
            .or_else(|| value["text"].as_str()?.lines().find(|line| !line.trim().is_empty()))
            .unwrap_or(crate::tr!("Anweisung"));
        (title.to_owned(), value["text"].as_str())
    };
    if let Some(source) = source {
        if role == Some("shell") || result.is_some() {
            compact_activity_row(ui, "shell", title.strip_prefix("$ ").unwrap_or(&title),
                tool_status(value), source, active, result.is_some());
        } else {
            compact_activity_row(ui, &title, "", "completed", source, active, false);
        }
        return;
    }
    let mut budget = ToolPreview::new(source.is_some());
    let visible_title = budget.take(&title).unwrap_or("");
    let block = activity_block(ui, visible_title, role == Some("shell") && active, fill, |ui| {
        if value["output"]["truncated"] == true {
            ui.colored_label(AMBER, crate::tr!("Die erfasste Toolausgabe ist gekürzt; nicht als vollständigen Stand behandeln."));
        }
        if let Some(output) = output.and_then(|text| budget.take(text)) {
            let height = line_height(ui);
            ui.add_space(height);
            if !native_blocks::source(ui,output,None) {
                read_activity_output(ui, output, role == Some("shell") || result.is_some());
            }
        }
    });
    tool_details_link(ui, budget.cut, source);
    copy_block(ui, &block, || match output.filter(|text| !text.is_empty()) {
        Some(output) => format!("{title}\n\n{output}"),
        None => title,
    });
}

pub(crate) fn intent_log_step(ui: &mut egui::Ui, entry: &factory_protocol::TaskHistoryEntry) -> bool {
    let title = entry.message.clone();
    if let Some(details) = entry.log.as_deref().filter(|log| {
        !log.trim().is_empty() && log.trim() != entry.message.trim()
    }) {
        return factory_step(ui, ("intent-log", entry.sequence), &title, details);
    }
    factory_action(ui,&title,None);
    false
}

pub(crate) fn factory_step(ui: &mut egui::Ui, key: impl std::hash::Hash, title: &str, details: &str) -> bool {
    factory_step_log(ui,key,title,details,None::<fn(&egui::Ui)>)
}

pub(crate) fn factory_step_log(ui: &mut egui::Ui, key: impl std::hash::Hash, title: &str, details: &str,
    fetch_full: Option<impl FnOnce(&egui::Ui)>) -> bool {
    let remote = fetch_full.is_some();
    let block=egui::Frame::new().fill(TOOL_BACKGROUND).inner_margin(egui::Margin::symmetric(12,4)).show(ui,|ui| {
            let id=egui::Id::new(("factory-step",&key));
            let mut open=ui.data(|d|d.get_temp::<bool>(id)).unwrap_or_default();
            ui.horizontal_top(|ui|{
                ui.colored_label(MUTED,egui_phosphor::regular::FACTORY).on_hover_text("Factory");
                // Header and expanded log share the column after the Factory icon.
                ui.vertical(|ui| {
                    let response=task_header(ui,title,"",MUTED,open);
                    if response.clicked() {open=!open;ui.data_mut(|d|d.insert_temp(id,open));}
                    if open {task_body(ui,false,|ui| {
                        let mut preview = ToolPreview::new(true);
                        if let Some(text) = preview.take(details) {
                            ui.add(egui::Label::new(RichText::new(text).monospace()).wrap());
                        }
                        if preview.cut || fetch_full.is_some() {
                            let link = ui.link(crate::tr!("… Vollständiges Log anzeigen"));
                            #[cfg(test)]
                            ui.data_mut(|d|d.insert_temp(egui::Id::new("test-factory-full-log-link"),link.rect));
                            if link.clicked() {
                                if let Some(fetch) = fetch_full { fetch(ui); }
                                else { open_factory_log_dialog(ui.ctx(), title.to_owned(), details.to_owned()); }
                            }
                        }
                    });}
                    response
                }).inner
            }).inner
        });
    copy_block(ui,&block.response,||format!("{title}\n{details}{}", if remote { "\n…" } else { "" }));
    #[cfg(test)]
    ui.data_mut(|d|{
        d.insert_temp(egui::Id::new("test-factory-step-header"),block.inner.rect);
        d.insert_temp(egui::Id::new("test-factory-step-block"),block.response.rect);
    });
    block.inner.clicked()
}

fn transcript_dialog_id() -> egui::Id { egui::Id::new("transcript-details") }

pub(crate) fn open_factory_log_dialog(ctx: &egui::Context, title: String, log: String) {
    open_transcript_dialog(ctx, crate::tr!("Factory-Log"), title, log);
}

fn open_transcript_dialog(ctx: &egui::Context, header: &'static str, title: String, text: String) {
    ctx.data_mut(|d| d.insert_temp(transcript_dialog_id(), (header, title, text)));
}

pub(crate) fn show_transcript_dialog(ctx: &egui::Context) {
    let id = transcript_dialog_id();
    let Some((header, title, log)) = ctx.data(|d| d.get_temp::<(&'static str, String, String)>(id)) else { return; };
    let size = design::wide_dialog_content_size(ctx.content_rect().size());
    let modal = egui::Modal::new(id)
        .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
        .show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_max_height(size.y);
            let close = design::dialog_header(ui, header).clicked();
            ui.separator();
            let scroll = egui::Frame::new().fill(Color32::BLACK).show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(ui.available_height()).auto_shrink([false, false]).show(ui, |ui| {
                    transcript_style(ui);
                    egui::Frame::new().inner_margin(10).show(ui, |ui| {
                        ui.label(RichText::new(title).monospace().strong());
                        ui.add(egui::Label::new(RichText::new(log).monospace()).wrap().selectable(true));
                    });
                })
            }).inner;
            (close, scroll.id)
        });
    if modal.inner.0 || modal.should_close() {
        ctx.data_mut(|d| d.remove::<(&'static str, String, String)>(id));
        egui::scroll_area::State::default().store(ctx, modal.inner.1);
    }
}

fn activity_block(ui: &mut egui::Ui, title: &str, active: bool, fill: Color32, contents: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    transcript_block(ui, fill, |ui| {
        ui.visuals_mut().override_text_color = Some(TOOL_OUTPUT);
        activity_prefix(ui, active, |ui| ui.add(egui::Label::new(RichText::new(title).monospace().color(TOOL_CALL)).wrap()));
        contents(ui);
    })
}

fn transcript_block(ui: &mut egui::Ui, fill: Color32, contents: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    let width = ui.available_width();
    egui::Frame::new()
        .fill(fill)
        .corner_radius(0)
        .inner_margin(egui::Margin::symmetric(16, 0))
        .show(ui, |ui| {
            ui.set_min_width((width - 32.0).max(1.0));
            let height = line_height(ui);
            ui.add_space(height);
            contents(ui);
            ui.add_space(height);
        }).response
}

pub(crate) fn tool_row(ui: &mut egui::Ui, part: &Value) {
    render_tool_row(ui, part, None, TOOL_BACKGROUND);
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/conversation/support/archived_tool_row.rs"));

fn tool_heading(name: &str, status: &str, argument: &str) -> String {
    let shell = matches!(name, "shell" | "bash");
    let label = if shell { "Shell" } else if name.is_empty() { crate::tr!("Tool-Aufruf ohne Namen") } else { name };
    let state = match status {
        "pending" => crate::tr!("Noch nicht gestartet"),
        "streaming" if shell => crate::tr!("Befehl wird geschrieben …"),
        "streaming" => crate::tr!("Eingabe wird geschrieben …"),
        "running" if shell && argument.is_empty() => crate::tr!("läuft – kein Befehl übermittelt"),
        "running" => crate::tr!("läuft"),
        "error" | "failed" => crate::tr!("Fehler"),
        "completed" | "success" if name.is_empty() || (shell && argument.is_empty()) => crate::tr!("abgeschlossen"),
        "completed" | "success" => "",
        "" => crate::tr!("Kein Status übermittelt"),
        other => other,
    };
    let mut title = format!("$ {label}");
    if !argument.is_empty() {
        if shell { title.push_str(" · "); } else { title.push(' '); }
        title.push_str(argument);
    }
    if !state.is_empty() {
        title.push_str(" · ");
        title.push_str(state);
    }
    title
}

fn render_tool_row(ui: &mut egui::Ui, part: &Value, source: Option<ToolSelection>, fill: Color32) {
    render_tool_row_active(ui, part, source, fill, tool_running(part));
}

fn render_tool_row_active(ui: &mut egui::Ui, part: &Value, source: Option<ToolSelection>, fill: Color32, active: bool) {
    if native_blocks::question(ui,part) {return;}
    if !matches!(tool_name(part), "question" | "form" | "permission") {
        if let Some(source) = source {
            compact_tool_row(ui, part, source, active);
            return;
        }
    }
    let input = tool_input(part);
    let patches = patch_view::patches(part);
    let name = tool_name(part);
    let shell = matches!(name, "shell" | "bash");
    let keys: &[&str] = if shell { &["command"] } else if name.is_empty() { &[] }
        else { &["command", "filePath", "path", "pattern", "description", "query"] };
    let field_summary = keys.iter().find_map(|&key| nonblank_string(&input[key]).map(|text| (key, text)));
    let (summary_key, summary) = if let Some((key, text)) = field_summary {
        (Some(key), text)
    } else if shell || name.is_empty() {
        (None, "")
    } else {
        (None, nonblank_string(input).or_else(|| patches.first().map(|patch| patch.path)).unwrap_or(""))
    };
    // Streaming input can be a raw JSON fragment, not a command.
    let extra_input = !input.is_object() && !input.is_null() && (!input.is_string() || shell || name.is_empty());
    let fields = || input.as_object().into_iter().flatten().filter_map(|(key, value)| {
        if (!patches.is_empty() && key == "patchText") || Some(key.as_str()) == summary_key { return None; }
        let text = value.as_str().map(str::to_string).unwrap_or_else(|| {
            serde_json::to_string_pretty(value).unwrap_or_default()
        });
        Some(format!("{key}: {text}"))
    });
    let captured_output = tool_output(part);
    // Shell/file/patch output has its own presentation and must retain its source text.
    let generic_json = !shell && patches.is_empty() && !matches!(name, "read" | "read_file");
    let json_output = generic_json.then(|| pretty_json_text(&captured_output)).flatten();
    let output = json_output.as_deref().unwrap_or(&captured_output);
    let error = part["state"].get("error").or_else(|| part.get("error")).filter(|value|!value.is_null());
    let truncated = (part["state"]["metadata"]["truncated"] == true)
        .then(|| crate::tr!("Die erfasste Toolausgabe ist gekürzt; nicht als vollständigen Stand behandeln."));
    let mut budget = ToolPreview::new(source.is_some());
    let heading = tool_heading(name, tool_status(part), summary);
    let block = activity_block(ui, budget.take(&heading).unwrap_or(""), active, fill, |ui| {
        tool_detail_section(ui, "input", |ui| {
        if input.is_null() && output.is_empty() && error.is_none() {
            budget.json(ui, &pretty_tool_value(part));
        }
        if generic_json && !input.is_null() {
            budget.json(ui, &pretty_tool_json_value(input));
        } else {
            if extra_input {
                budget.text(ui, &pretty_tool_value(input));
            }
            for field in fields() {
                budget.text(ui, &field);
                if budget.cut { break; }
            }
        }
        for (index, patch) in patches.iter().enumerate() {
            let path = if patches.len() > 1 { budget.take(patch.path).unwrap_or("") } else { patch.path };
            if let Some(text) = budget.take(patch.text) {
                let patch = patch_view::Patch { path, text };
                ui.push_id(("patch", index), |ui| patch_view::show(ui, &patch, patches.len() > 1));
            } else {
                if patches.len() > 1 && !path.is_empty() { read_text(ui, path, true); }
                if budget.cut { break; }
            }
        }
        if let Some(warning) = truncated {
            ui.colored_label(AMBER, warning);
        }
        });
        if let Some(visible) = budget.take(&output) {
            tool_detail_section(ui, "output", |ui| {
            let height = line_height(ui);
            ui.add_space(height);
            let source=matches!(name,"read"|"read_file").then(||input["filePath"].as_str()
                .or(input["path"].as_str()).or(input["file_path"].as_str())).flatten();
            let show_output = |ui: &mut egui::Ui| {
                if visible.len() != output.len() || !native_blocks::source(ui, visible, source) {
                    if json_output.is_some() {
                        read_code_with_limit(ui, visible, Some("json"), 256 * 1024);
                    } else {
                        read_activity_output(ui, visible, shell);
                    }
                }
            };
            if patches.is_empty() && native_blocks::file_read(name, visible) {
                native_blocks::file_read_block(ui, show_output);
            } else {
                show_output(ui);
            }
            });
        }
        if let Some(error) = error {
            tool_detail_section(ui, "error", |ui| {
            if let Some(label) = budget.take(crate::tr!("Toolfehler")) { ui.colored_label(RED, label); }
            budget.text(ui, &pretty_tool_value(error));
            });
        }
    });
    tool_details_link(ui, budget.cut, source);
    copy_block(ui, &block, || {
        let mut text = heading.clone();
        if input.is_null() && output.is_empty() && error.is_none() {
            text.push('\n');
            text.push_str(&pretty_tool_value(part));
        } else if generic_json {
            if !input.is_null() {
                text.push('\n');
                text.push_str(&pretty_tool_json_value(input));
            }
        } else if extra_input {
            text.push('\n');
            text.push_str(&pretty_tool_value(input));
        }
        for field in fields().filter(|_| !generic_json) {
            text.push('\n');
            text.push_str(&field);
        }
        for patch in &patches {
            text.push('\n');
            if patches.len() > 1 {
                text.push_str(patch.path);
                text.push('\n');
            }
            text.push_str(patch.text);
        }
        if let Some(warning) = truncated {
            text.push('\n');
            text.push_str(warning);
        }
        if !output.is_empty() {
            text.push_str("\n\n");
            text.push_str(&output);
        }
        if let Some(error) = error {
            text.push('\n');
            text.push_str(crate::tr!("Toolfehler"));
            text.push('\n');
            text.push_str(&serde_json::to_string_pretty(error).unwrap_or_default());
        }
        text
    });
}

fn compact_tool_row(ui: &mut egui::Ui, part: &Value, source: ToolSelection, active: bool) {
    if reserve_offscreen_compact_row(ui) { return; }
    let input = tool_input(part);
    let name = tool_name(part);
    let patch_paths = matches!(name, "patch" | "apply_patch").then(|| patch_view::path_summary(part)).flatten();
    let keys: &[&str] = if matches!(name, "shell" | "bash") { &["command"] }
        else { &["command", "filePath", "file_path", "path", "pattern", "query", "description"] };
    let argument = patch_paths.as_deref().or_else(|| keys.iter().find_map(|key| nonblank_string(&input[*key])))
        .or_else(|| (!matches!(name, "shell" | "bash")).then(|| nonblank_string(input)).flatten())
        .unwrap_or("");
    compact_activity_row(ui, name, argument, tool_status(part), source, active, false);
}

fn reserve_offscreen_compact_row(ui: &mut egui::Ui) -> bool {
    // Compact rows have an exact height. Reserve it without parsing patch paths
    // or laying out long arguments outside the viewport. The selection scope
    // expands this same clip rect when offscreen selection endpoints are needed.
    let size = egui::vec2(ui.available_width(), line_height(ui) + 8.0);
    if ui.is_rect_visible(egui::Rect::from_min_size(ui.next_widget_position(), size)) {
        return false;
    }
    ui.allocate_exact_size(size, egui::Sense::hover());
    true
}

fn compact_activity_row(ui: &mut egui::Ui, name: &str, argument: &str, status: &str, source: ToolSelection, active: bool, background: bool) {
    if reserve_offscreen_compact_row(ui) { return; }
    #[cfg(test)]
    ui.data_mut(|data| *data.get_temp_mut_or_default::<usize>(egui::Id::new("test-compact-layout-count")) += 1);
    let title = format!("{} {}", if name.is_empty() { crate::tr!("Tool-Aufruf ohne Namen") } else { name }, argument)
        .split_whitespace().collect::<Vec<_>>().join(" ");
    let height = line_height(ui) + 8.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::click());
    let font = FontId::monospace(CLI_FONT_SIZE);
    let indent = 2.0 * activity_glyph_width(ui, &font);
    let mut start = rect.left_top() + egui::vec2(f32::from(LOG_INSET) + indent, 4.0);
    let (icon, color) = match status {
        "error" | "failed" => (egui_phosphor::regular::X, RED),
        "completed" | "success" => (egui_phosphor::regular::CHECK, GREEN),
        _ => (egui_phosphor::regular::CLOCK, AMBER),
    };
    if active {
        paint_activity_spinner(ui, ui.painter(), start - egui::vec2(24.0, 0.0), 16.0, height - 8.0);
    } else {
        ui.painter().text(start - egui::vec2(24.0, 0.0), egui::Align2::LEFT_TOP, icon, FontId::proportional(CLI_FONT_SIZE), color);
    }
    if background {
        ui.painter().text(start, egui::Align2::LEFT_TOP, egui_phosphor::regular::STACK,
            FontId::proportional(CLI_FONT_SIZE), MUTED);
        start.x += 24.0;
    }
    let text_color = if response.hovered() || response.has_focus() { Color32::WHITE } else { MUTED };
    let mut job = egui::text::LayoutJob::simple_singleline(title.clone(), font, text_color);
    job.wrap.max_width = (rect.right() - f32::from(LOG_INSET) - start.x).max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    ui.painter().galley(start, galley, text_color);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &title));
    let response = response.on_hover_text(if background { format!("{}\n{title}", crate::tr!("Background-Task")) } else { title });
    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        ui.data_mut(|data| data.insert_temp(tool_dialog_id(), source));
    }
}

fn pretty_tool_value(value: &Value) -> String {
    value.as_str().map(str::to_owned)
        .unwrap_or_else(|| serde_json::to_string_pretty(value).unwrap_or_default())
}

fn pretty_tool_json_value(value: &Value) -> String {
    value.as_str().map(|text| pretty_json_text(text).unwrap_or_else(|| text.to_owned()))
        .unwrap_or_else(|| serde_json::to_string_pretty(value).unwrap_or_default())
}

fn pretty_json_text(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    // Ordinary scalar output (e.g. a count or a quoted message) stays native text.
    (value.is_object() || value.is_array())
        .then(|| serde_json::to_string_pretty(&value).ok()).flatten()
}

struct ToolPreview {
    remaining: Option<(usize, usize)>,
    cut: bool,
}

impl ToolPreview {
    fn new(limited: bool) -> Self {
        // Also bound layout work for minified data with very few newlines.
        Self { remaining: limited.then_some((20, 4096)), cut: false }
    }

    fn take<'a>(&mut self, text: &'a str) -> Option<&'a str> {
        if text.is_empty() || self.cut { return None; }
        let Some((lines, bytes)) = &mut self.remaining else { return Some(text); };
        let max = text.floor_char_boundary(text.len().min(*bytes));
        let mut end = 0;
        for line in text[..max].split_inclusive('\n').take(*lines) {
            end += line.len();
            *lines -= 1;
        }
        *bytes -= end;
        self.cut = end < text.len();
        (end > 0).then(|| if self.cut || *lines == 0 {
            text[..end].strip_suffix("\r\n").or_else(|| text[..end].strip_suffix('\n')).unwrap_or(&text[..end])
        } else { text })
    }

    fn text(&mut self, ui: &mut egui::Ui, text: &str) {
        if let Some(text) = self.take(text) { read_text(ui, text, true); }
    }

    fn json(&mut self, ui: &mut egui::Ui, text: &str) {
        let json = pretty_json_text(text).is_some();
        if let Some(text) = self.take(text) {
            read_code_with_limit(ui, text, json.then_some("json"), 256 * 1024);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct ToolSelection {
    command: CommandId,
    message: Option<String>,
    sequence: Option<u64>,
    index: Option<usize>,
    call_id: Option<String>,
}

fn tool_call_id(part: &Value) -> Option<&str> {
    ["callId", "callID", "id"].into_iter().find_map(|key| part[key].as_str().filter(|id| !id.is_empty()))
}

impl ToolSelection {
    fn new(command: CommandId, entry: &ArchivedMessage, index: Option<usize>, tool: &Value, revision: bool) -> Self {
        let message = message_identity(entry).0.map(str::to_owned);
        Self {
            command, sequence: (revision || message.is_none()).then_some(entry.sequence), message, index,
            call_id: index.and_then(|_| tool_call_id(tool)).map(str::to_owned),
        }
    }

    fn resolve<'a>(&self, rows: &'a [TranscriptRow]) -> Option<&'a Value> {
        let entry = rows.iter().filter_map(|row| match row {
            TranscriptRow::Message(command, entry) if *command == self.command &&
                self.sequence.map_or_else(|| message_identity(entry).0 == self.message.as_deref(), |seq| seq == entry.sequence) => Some(entry),
            _ => None,
        }).max_by_key(|entry| entry.sequence)?;
        match (self.index, self.call_id.as_deref()) {
            (None, _) => Some(&entry.message),
            (Some(index), Some(id)) => archived_tool(entry, index).filter(|tool| tool_call_id(tool) == Some(id))
                .or_else(|| parts(&entry.message).into_iter().find_map(|part| match part {
                    Part::Tool(tool) if tool_call_id(tool) == Some(id) => Some(tool),
                    _ => None,
                })),
            (Some(index), None) => archived_tool(entry, index),
        }
    }
}

fn tool_dialog_id() -> egui::Id { egui::Id::new("opencode-tool-dialog") }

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

fn tool_detail_section(ui: &mut egui::Ui, section: &str, body: impl FnOnce(&mut egui::Ui)) {
    let rect = ui.scope(body).response.rect;
    let top = ui.clip_rect().top();
    ui.data_mut(|data| {
        if let Some(mut layout) = data.get_temp::<ToolDetailLayout>(tool_dialog_id().with("layout")) {
            if layout.prior.as_ref().is_some_and(|anchor| anchor.section == section) {
                layout.delta = rect.top() - top - layout.prior.as_ref().unwrap().y;
            }
            if layout.next.is_none() && rect.bottom() > top {
                layout.next = Some(ToolDetailAnchor { section: section.into(), y: rect.top() - top });
            }
            data.insert_temp(tool_dialog_id().with("layout"), layout);
        }
    });
}

fn tool_details_link(ui: &mut egui::Ui, cut: bool, source: Option<ToolSelection>) {
    if let Some(source) = source.filter(|_| cut) {
        log_line(ui, LOG_INSET, |ui| {
            let link = ui.link(crate::tr!("… Vollständigen Toolcall anzeigen"));
            if link.clicked() { ui.data_mut(|data| data.insert_temp(tool_dialog_id(), source)); }
        });
    }
}

pub(crate) fn show_tool_dialog(ctx: &egui::Context, rows: &[TranscriptRow], online: bool) {
    let id = tool_dialog_id();
    let Some(selection) = ctx.data(|data| data.get_temp::<ToolSelection>(id)) else { return; };
    let Some(tool) = selection.resolve(rows) else {
        ctx.data_mut(|data| data.remove::<ToolSelection>(id));
        return;
    };
    let display = display_rows(rows, false);
    let background = display.iter().filter_map(|row| match row {
        DisplayRow::Activity(items) => Some(items),
        _ => None,
    }).flatten().find(|item| std::ptr::eq(item.value, tool) && background_shell_started(tool));
    let size = design::wide_dialog_content_size(ctx.content_rect().size());
    let modal = egui::Modal::new(id)
        .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
        .show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_max_height(size.y);
            let close = design::dialog_header(ui, crate::tr!("Toolcall")).clicked();
            if !online { ui.label(crate::tr!("Keine Verbindung zur Factory.")); }
            ui.separator();
            let scroll_id = ui.make_persistent_id("tool-content");
            let scroll = egui::ScrollArea::vertical().id_salt("tool-content")
                .max_height(ui.available_height()).auto_shrink([false, false])
                .animated(false)
                .stick_to_bottom(true);
            // Start at the call's input; stick to the bottom only once the reader gets there.
            let first = ui.data_mut(|data| {
                let first = !data.get_temp::<bool>(scroll_id).unwrap_or_default();
                data.insert_temp(scroll_id, true);
                first
            });
            let scroll = if first { scroll.vertical_scroll_offset(0.0).stick_to_bottom(false) } else { scroll };
            let anchor_id = scroll_id.with("anchor");
            let prior = ui.data(|data| data.get_temp::<ToolDetailAnchor>(anchor_id));
            let interacting = ui.input(|input| input.raw_scroll_delta != egui::Vec2::ZERO
                || input.smooth_scroll_delta != egui::Vec2::ZERO || input.pointer.any_down());
            ui.data_mut(|data| data.insert_temp(id.with("layout"), ToolDetailLayout {
                prior: (!first && !interacting).then_some(prior).flatten(), ..Default::default()
            }));
            let scroll = egui::Frame::new().fill(Color32::BLACK).show(ui, |ui| {
                scroll.show_viewport(ui, |ui, viewport| {
                    transcript_style(ui);
                    if selection.index.is_some() {
                        render_tool_row_active(ui, tool, None, Color32::TRANSPARENT,
                            background.is_none() && tool_running(tool));
                        if let Some(background) = background {
                            tool_detail_section(ui, "background", |ui| {
                                let status = if background.running() { "running" }
                                    else { background.background_result.map_or("", tool_status) };
                                let title = tool_heading(crate::tr!("Background-Task"), status,
                                    &background_shell_task_id(tool).unwrap_or_default());
                                activity_block(ui, &title, background.running(), Color32::TRANSPARENT, |ui| {
                                    if let Some(result) = background.background_result {
                                        native_activity(ui, result, None, Color32::TRANSPARENT);
                                    }
                                });
                            });
                        }
                    } else {
                        native_activity(ui, tool, None, Color32::TRANSPARENT);
                    }
                    let delta = ui.data(|data| data.get_temp::<ToolDetailLayout>(id.with("layout")))
                        .map_or(0.0, |layout| layout.delta);
                    if delta.abs() > 0.5 {
                        ui.scroll_with_delta_animation(egui::vec2(0.0, -delta), egui::style::ScrollAnimation::none());
                        ctx.request_discard("retain the tool detail section");
                    }
                    viewport.top()
                })
            }).inner;
            #[cfg(test)]
            ui.data_mut(|data| data.insert_temp(id.with("test-scroll"), (scroll.id, scroll.inner_rect, anchor_id)));
            ui.data_mut(|data| {
                let layout = data.remove_temp::<ToolDetailLayout>(id.with("layout")).unwrap_or_default();
                let at_end = scroll.state.offset.y >= (scroll.content_size.y - scroll.inner_rect.height()).max(0.0) - 0.5;
                if at_end { data.remove::<ToolDetailAnchor>(anchor_id); }
                else if layout.delta.abs() <= 0.5 || interacting {
                    if let Some(mut anchor) = layout.next {
                        anchor.y -= scroll.state.offset.y - scroll.inner;
                        data.insert_temp(anchor_id, anchor);
                    }
                }
            });
            if (scroll.state.offset.y - scroll.inner).abs() > 0.5 { ctx.request_repaint(); }
            (close, scroll_id)
        });
    if modal.inner.0 || modal.should_close() {
        ctx.data_mut(|data| {
            data.remove::<ToolSelection>(id);
            data.remove::<bool>(modal.inner.1);
        });
    }
}

pub(crate) type FilePreviewResult = std::sync::Arc<std::sync::Mutex<Option<Result<factory_protocol::file_preview::Preview, ()>>>>;

#[derive(Clone)]
struct FilePreviewDialog {
    target: String,
    command: CommandId,
    request: RequestId,
    generation: u64,
    result: FilePreviewResult,
}

fn open_file_preview(ctx: &egui::Context, app: &App, command: CommandId, target: String) {
    let result = FilePreviewResult::default();
    app.backend.file_preview(ctx.clone(), command, target.clone(), result.clone());
    let dialog = FilePreviewDialog { target, command, request: RequestId::new(), generation: app.backend.generation, result };
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("opencode-file-preview"), dialog));
}

pub(crate) fn show_file_preview(ctx: &egui::Context, app: &mut App) {
    use factory_protocol::file_preview::Preview;
    let id = egui::Id::new("opencode-file-preview");
    let Some(dialog) = ctx.data(|d| d.get_temp::<FilePreviewDialog>(id)) else { return; };
    let image_id = id.with(dialog.request).with("image");
    if dialog.generation != app.backend.generation {
        ctx.data_mut(|d| { d.remove::<FilePreviewDialog>(id); d.remove::<Arc<PromptImage>>(image_id); });
        return;
    }
    let compact = matches!(dialog.result.lock().unwrap().as_ref(), Some(Ok(Preview::File { .. } | Preview::NotText | Preview::TooLarge)));
    let actions = matches!(dialog.result.lock().unwrap().as_ref(), Some(Ok(Preview::Text { .. } | Preview::Image { .. } | Preview::File { .. } | Preview::TooLarge | Preview::NotText)));
    let mut size = design::wide_dialog_content_size(ctx.content_rect().size());
    if compact { size.x = size.x.min(440.0); }
    let modal = egui::Modal::new(id)
        .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
        .show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_max_height(size.y);
            let close = design::dialog_header(ui, crate::tr!("Dateivorschau")).clicked();
            ui.separator();
            let separator_space = 6.0;
            let footer_height = design::SETTINGS_FOOTER_HEIGHT + separator_space + 2.0 * ui.spacing().item_spacing.y;
            let body_height = (ui.available_height() - if actions { footer_height } else { 0.0 }).max(0.0);
            egui::ScrollArea::vertical().id_salt(dialog.request).max_height(body_height)
                .auto_shrink([false, true]).show(ui, |ui| {
                    transcript_style(ui);
                    read_text(ui, &dialog.target, true);
                    let gap = line_height(ui);
                    ui.add_space(gap);
                    let result = dialog.result.lock().unwrap();
                    let error = match result.as_ref() {
                        None => { crate::skeleton::show(ui, crate::skeleton::Kind::History); return; }
                        Some(Ok(Preview::Text { content })) if !content.is_empty() => { read_text(ui, content, true); return; }
                        Some(Ok(Preview::Text { .. })) => crate::tr!("Die Datei ist leer."),
                        Some(Ok(Preview::Image { name, mime, data })) => {
                            let image = ctx.data_mut(|d| {
                                d.get_temp::<Arc<PromptImage>>(image_id).unwrap_or_else(|| {
                                    let image = Arc::new(PromptImage { name: name.clone(), mime: mime.clone(), data: data.clone() });
                                    d.insert_temp(image_id, image.clone());
                                    image
                                })
                            });
                            app.preview_image_surface(ui, format!("file-preview/{}", dialog.request), &image,
                                egui::vec2(size.x, (size.y - 150.0).max(80.0)), true);
                            return;
                        }
                        Some(Ok(Preview::File { .. } | Preview::TooLarge | Preview::NotText)) => return,
                        Some(Ok(Preview::Download { .. })) => return,
                        Some(Ok(Preview::RunnerUnavailable)) => crate::tr!("Der Runner hat auf die Vorschau nicht geantwortet."),
                        Some(Ok(Preview::WorkspaceUnavailable)) => crate::tr!("Der Worktree dieser Session ist nicht mehr verfügbar."),
                        Some(Ok(Preview::FileUnavailable)) => crate::tr!("Die Datei ist im Worktree nicht verfügbar."),
                        Some(Err(())) => crate::tr!("Dateivorschau konnte nicht von der Factory geladen werden."),
                    };
                    read_text(ui, error, true);
                });
            if actions {
                ui.add(egui::Separator::default().spacing(separator_space));
                design::dialog_footer(ui, |ui| {
                    let save = ui.button(crate::tr!("Speichern …"));
                    #[cfg(test)]
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-file-preview-save"), save.rect));
                    if save.clicked() {
                        app.backend.save_workspace_file(dialog.command, dialog.target.clone());
                    }
                });
            }
            close
        });
    #[cfg(test)]
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-file-preview-bounds"), modal.response.rect));
    if modal.inner || modal.should_close() {
        ctx.data_mut(|d| { d.remove::<FilePreviewDialog>(id); d.remove::<Arc<PromptImage>>(image_id); });
    }
}

#[derive(Clone, Copy)]
struct AttachmentSource<'a>(&'a Arc<ArchivedMessage>);

impl std::hash::Hash for AttachmentSource<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::hash::Hash::hash(&Arc::as_ptr(self.0), state);
    }
}

struct PreparedArchiveAttachments {
    // Retaining the immutable source also prevents reuse of its cache-key address.
    _source: Arc<ArchivedMessage>,
    files: Vec<ArchiveFile>,
    images: Vec<Option<PromptImage>>,
}

#[derive(Default)]
struct AttachmentComputer;

impl egui::cache::ComputerMut<AttachmentSource<'_>, Arc<PreparedArchiveAttachments>> for AttachmentComputer {
    fn compute(&mut self, source: AttachmentSource<'_>) -> Arc<PreparedArchiveAttachments> {
        let entry = source.0;
        let mut files = archive_inline_files(&entry.message);
        if let Some(value) = entry.message.get(ARCHIVE_FILES_KEY) {
            if let Ok(captured) = serde_json::from_value::<Vec<ArchiveFile>>(value.clone()) {
                files.extend(captured);
            }
        }
        let images = files.iter().map(|file| {
            (file.status == "captured" && file.mime.starts_with("image/"))
                .then(|| file.data.as_ref().map(|data| PromptImage {
                    name: file.name.clone(), mime: file.mime.clone(), data: data.clone(),
                })).flatten()
        }).collect();
        Arc::new(PreparedArchiveAttachments { _source: entry.clone(), files, images })
    }
}

type AttachmentCache = egui::cache::FrameCache<Arc<PreparedArchiveAttachments>, AttachmentComputer>;

fn prepared_archive_attachments(ctx: &egui::Context, entry: &Arc<ArchivedMessage>) -> Arc<PreparedArchiveAttachments> {
    // egui evicts entries no longer used by visible/overscan rows. No payload
    // hashing is needed on cache hits, and revisions get new immutable sources.
    ctx.memory_mut(|memory| memory.caches.cache::<AttachmentCache>().get(AttachmentSource(entry)))
}

fn attachments(ui: &mut egui::Ui, app: &mut App, command: CommandId, entry: &Arc<ArchivedMessage>, preview: bool, inset: i8) {
    let prepared = prepared_archive_attachments(ui.ctx(), entry);
    for (index, file) in prepared.files.iter().enumerate() {
        ui.push_id(("attachment", index), |ui| log_line(ui, inset, |ui| {
            if file.status == "captured" {
                if let Some(data) = &file.data {
                    if let Some(image) = prepared.images[index].as_ref().filter(|_| !preview) {
                        transcript_thumbnail(ui, app, format!("archive/{command}/{}/{index}", entry.sequence), image);
                        return;
                    }
                    if ui.link(crate::tr!("{} speichern …", file.name)).clicked() {
                        match file.bytes() {
                            Ok(Some(_)) => {
                                app.backend.save_input_file(file.name.clone(), data.clone())
                            }
                            _ => app.notice_error(
                                crate::tr!("Anhang nicht verfügbar oder Integritätsprüfung fehlgeschlagen."),
                            ),
                        }
                    }
                }
            } else {
                ui.colored_label(
                    AMBER,
                    crate::tr!("{} · nicht verfügbar ({})", file.name, file.status),
                );
            }
        }));
    }
}

fn transcript_thumbnail(ui: &mut egui::Ui, app: &mut App, key: String, image: &PromptImage) {
    let size = egui::vec2(ui.available_width().clamp(1.0, 240.0), 180.0);
    app.image_thumbnail(ui, key, image, size).on_hover_text(&image.name);
}

#[cfg(test)]
#[path = "../tests/unit/conversation/tests.rs"]
mod tests;
