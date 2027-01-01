//! One Intent document; execution sessions and native archive cursors stay separate.
use crate::{
    app::{App, MUTED, RED},
    backend::ArchiveRead,
    conversation, design,
    model::*,
    model_settings::Load,
};
use conversation::factory_action;
use factory_core::*;
use factory_protocol::{
    intent_history::{ComposerMode, Input, InputPage},
    TaskHistoryEntry, TaskHistoryPage,
};
use std::{collections::BTreeMap, sync::Arc};
mod initial_load;
mod sections;

pub(crate) fn receive_document(
    app: &mut App,
    id: TicketId,
    document: factory_protocol::desktop_reads::IntentDocument,
) {
    app.receive_intent_context(id, Ok(document.context));
    for tab in app.tabs.iter_mut().filter(|tab| tab.intent == Some(id)) {
        let state = &mut tab.intent_history;
        state.payload.value = Some(document.payload.clone());
        state.inputs = document
            .inputs
            .entries
            .iter()
            .map(|v| (v.sequence, v.clone()))
            .collect();
        state.events = document
            .history
            .entries
            .iter()
            .map(|v| (v.sequence, v.clone()))
            .collect();
        state.inputs_loaded = true;
        state.events_loaded = true;
        state.next_input = None;
        state.next_event = None;
        state.facts_current = !state.facts_changed_during_document;
        state.facts_changed_during_document = false;
        state.revision += 1;
        tab.intent_settings.value = Some(Some(document.settings.clone()));
        for (command, window) in &document.archives {
            tab.loading.remove(command);
            tab.archive_errors.remove(command);
            tab.older_cursors.remove(command);
            tab.initialized.insert(*command);
            tab.merge_archive_window(*command, window, true);
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    transcript_cache: conversation::TranscriptCache,
    pub commands: BTreeMap<CommandId, RunnerCommand>,
    pub inputs: BTreeMap<u64, Input>,
    events: BTreeMap<u64, TaskHistoryEntry>,
    input_read: Load<InputPage>,
    event_read: Load<TaskHistoryPage>,
    payload: Load<Ticket>,
    next_input: Option<u64>,
    next_event: Option<u64>,
    input_pages: factory_protocol::intent_history::CursorFrontier,
    event_pages: factory_protocol::intent_history::CursorFrontier,
    input_before: Option<u64>,
    event_before: Option<u64>,
    facts_current: bool,
    facts_changed_during_document: bool,
    jump: Option<egui::Id>,
    anchor: Option<(egui::Id, f32)>,
    revision: u64,
    layout: Vec<egui::Id>,
    observed_revision: u64,
    native_revision: u64,
    inputs_loaded: bool,
    events_loaded: bool,
    pub(crate) presented: bool,
    prepared_layout: Option<u64>,
}

pub(crate) fn enabled(app: &App, index: usize) -> bool {
    app.tabs[index].intent.is_some()
        && app
            .snapshot
            .as_deref()
            .is_some_and(|s| server_supports(s, factory_protocol::intent_history::CAPABILITY))
}

pub(crate) fn changed(app: &mut App, event: Option<&factory_protocol::FactoryEvent>) {
    if event.is_some_and(|event| !crate::tab_activity::event_relevant(&event.kind)) {
        return;
    }
    for tab in &mut app.tabs {
        let Some(intent) = tab.intent else {
            continue;
        };
        if event.is_none_or(|event| {
            event.aggregate_id == intent.to_string()
                || event.payload["ticket_id"] == intent.to_string()
                || event.payload["root_command_id"] == tab.root.to_string()
                || tab
                    .intent_history
                    .commands
                    .keys()
                    .any(|id| event.aggregate_id == id.to_string())
        }) {
            tab.intent_history.facts_current = false;
            if !tab.intent_history.inputs_loaded || !tab.intent_history.events_loaded {
                tab.intent_history.facts_changed_during_document = true;
            }
        }
    }
}

enum Row {
    Order(Ticket),
    Settings(Ticket),
    Section(RunnerCommand, usize),
    Native(conversation::TranscriptRow),
    Event(TaskHistoryEntry),
    Input(Input, bool),
    Pending(u64, conversation::SubmittedPrompt, egui::Color32),
    Result(CommandId, CommandOutput, u64),
}
impl Row {
    fn key(&self) -> egui::Id {
        match self {
            Self::Order(t) => egui::Id::new(("intent-order", t.id)),
            Self::Settings(t) => egui::Id::new(("intent-settings", t.id)),
            Self::Section(c, _) => egui::Id::new(("intent-section", c.id)),
            Self::Native(conversation::TranscriptRow::Message(_, m)) => native_key(m),
            Self::Native(conversation::TranscriptRow::Question(q)) => {
                egui::Id::new(("intent-question", q.id))
            }
            Self::Native(row) => egui::Id::new(row.key()),
            Self::Event(e) => egui::Id::new(("intent-event", e.sequence)),
            Self::Input(i, false) => egui::Id::new(("intent-receipt", i.request_id)),
            Self::Input(i, true) => egui::Id::new(("intent-input", i.request_id)),
            Self::Pending(id, prompt, _) => prompt
                .native_message_id
                .as_deref()
                .and_then(|message| message.strip_prefix("msg_factory_queue_"))
                .and_then(|request| request.parse::<RequestId>().ok())
                .map(|request| egui::Id::new(("intent-input", request)))
                .unwrap_or_else(|| egui::Id::new(("intent-submitted", id))),
            Self::Result(id, _, _) => egui::Id::new(("intent-result", id)),
        }
    }
    fn show(
        &self,
        ui: &mut egui::Ui,
        app: &mut App,
        index: usize,
        review: Option<egui::Id>,
    ) -> Option<egui::Id> {
        let mut jump = None;
        ui.push_id(self.key(), |ui| {
            match self {
                Self::Order(t) => {
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), 0.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.label(egui_phosphor::regular::USER);
                            ui.strong(crate::tr!("Auftrag"));
                        },
                    );
                    ui.add_space(conversation::line_height(ui));
                    conversation::SubmittedPrompt::from_inputs(
                        task_intent_source(t),
                        &t.images,
                        &t.files,
                    )
                    .with_image_namespace(("intent-order", t.id, order_image_revision(ui, t)))
                    .show(ui, app, crate::app::BLUE);
                }
                Self::Settings(t) => crate::intent_details_view::settings(ui, app, index, t),
                Self::Section(c, n) => {
                    sections::show(ui, c, *n);
                }
                Self::Native(_) => {
                    unreachable!("native spans use the shared OpenCode display projection")
                }
                Self::Event(e) => {
                    let color = match e.level {
                        factory_protocol::TaskHistoryLevel::Error => crate::app::RED,
                        factory_protocol::TaskHistoryLevel::Warning => crate::app::AMBER,
                        factory_protocol::TaskHistoryLevel::UserAction => crate::app::PURPLE,
                        _ => crate::app::PETROL,
                    };
                    if conversation::factory_event_row(
                        ui,
                        crate::i18n::label(&e.message),
                        e.log.as_deref(),
                        color,
                        review.map(|_| crate::tr!("Zur Reviewer-Antwort")),
                    ) {
                        jump = review;
                    }
                }
                Self::Input(i, show_body) => {
                    if *show_body {
                        conversation::SubmittedPrompt::from_intent_input(i).show(
                            ui,
                            app,
                            crate::app::BLUE,
                        );
                    }
                    let status = if i.processed_unix_ms.is_some() {
                        crate::tr!("Verarbeitet")
                    } else if i.delivered_unix_ms.is_some() {
                        crate::tr!("Zugestellt")
                    } else {
                        crate::tr!("Vorgemerkt")
                    };
                    input_receipt(ui, status);
                }
                Self::Pending(_, prompt, color) => {
                    prompt.show(ui, app, *color);
                }
                Self::Result(_, result, _) => {
                    let details = serde_json::to_string_pretty(result).unwrap_or_default();
                    if matches!(result, CommandOutput::Agent { .. }) {
                        conversation::factory_action_colored(
                            ui,
                            crate::tr!("Merge erfolgreich durchgeführt."),
                            Some(&details),
                            crate::app::GREEN,
                        );
                    } else {
                        factory_action(ui, &details, None);
                    }
                }
            }
            let height = conversation::line_height(ui);
            ui.add_space(height);
        });
        jump
    }
}

fn order_image_revision(ui: &egui::Ui, ticket: &Ticket) -> u64 {
    let id = egui::Id::new(("intent-order-image-revision", ticket.id));
    if let Some((revision, images)) = ui.data(|data| data.get_temp::<(u64, u64)>(id)) {
        if revision == ticket.revision.0 {
            return images;
        }
    }
    // Ticket revisions also change on status updates. Only changed attachment
    // bytes should replace the textures and their measured dimensions.
    let images = egui::util::hash(
        ticket
            .images
            .iter()
            .map(|image| &image.data)
            .collect::<Vec<_>>(),
    );
    ui.data_mut(|data| data.insert_temp(id, (ticket.revision.0, images)));
    images
}
fn input_receipt(ui: &mut egui::Ui, status: &str) {
    let height = conversation::line_height(ui);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), height),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.colored_label(MUTED, status);
        },
    );
}

fn native_key(m: &ArchivedMessage) -> egui::Id {
    let id = m.message["id"].as_str().unwrap_or_default();
    if let Some(request) = id
        .strip_prefix("msg_factory_queue_")
        .and_then(|id| id.parse::<RequestId>().ok())
    {
        return egui::Id::new(("intent-input", request));
    }
    egui::Id::new((
        "intent-message",
        if id.is_empty() {
            m.sequence.to_string()
        } else {
            id.to_owned()
        },
    ))
}

enum DocumentRow<'a> {
    Fact(&'a Row, Option<egui::Id>),
    Native(conversation::DisplayRow<'a>),
}
impl DocumentRow<'_> {
    fn contains_anchor(&self, key: egui::Id) -> bool {
        self.key() == key || matches!(self,Self::Native(row) if row.contains_anchor(key,false))
    }
    fn anchor(&self, ui: &egui::Ui, top: f32, visible: egui::Rect) -> (egui::Id, f32) {
        match self {
            Self::Native(row) => conversation::history_row_anchor(ui, row, false, top, visible),
            Self::Fact(..) => (self.key(), top - visible.top()),
        }
    }
    fn key(&self) -> egui::Id {
        match self {
            Self::Fact(row, _) => row.key(),
            Self::Native(conversation::DisplayRow::Original(
                conversation::TranscriptRow::Message(_, m),
            )) => native_key(m),
            Self::Native(row) => row.anchor_key(false),
        }
    }
    fn show(&self, ui: &mut egui::Ui, app: &mut App, index: usize) -> Option<egui::Id> {
        match self {
            Self::Fact(row, review) => row.show(ui, app, index, *review),
            Self::Native(row) => {
                ui.push_id(self.key(), |ui| {
                    conversation::show_display_row(ui, app, row, false, false);
                    let height = conversation::line_height(ui);
                    ui.add_space(height);
                });
                None
            }
        }
    }
}

/// Project the whole native history once. Explicit external boundaries flush
/// groups but preserve shared turn lifetimes and background-shell resolution.
fn document_rows<'a>(
    rows: &'a [Row],
    native: &'a [conversation::TranscriptRow],
    snapshot: &factory_protocol::Snapshot,
) -> Vec<DocumentRow<'a>> {
    let mut boundaries = std::collections::BTreeSet::new();
    let mut positions = std::collections::HashMap::new();
    let mut count = 0;
    let mut result = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if let Row::Native(row) = row {
            positions.insert(
                conversation::DisplayRow::Original(row).anchor_key(false),
                index,
            );
            count += 1;
        } else {
            boundaries.insert(count);
            result.push((index, DocumentRow::Fact(row, None)));
        }
    }
    result.extend(
        conversation::display_rows_with_execution_boundaries(
            native,
            false,
            Some(snapshot),
            &boundaries,
        )
        .into_iter()
        .map(|row| (positions[&row.source_key()], DocumentRow::Native(row))),
    );
    result.sort_by_key(|(index, _)| *index);
    let mut owners = rows
        .iter()
        .filter_map(|row| match row {
            Row::Event(e) if e.review_rework => e.command_id.map(|id| (id, None)),
            _ => None,
        })
        .collect::<BTreeMap<_, _>>();
    if owners.is_empty() {
        return result.into_iter().map(|(_, row)| row).collect();
    }
    for command in &snapshot.commands {
        if let (Some(expected), Some(CommandOutput::Agent { agent })) =
            (owners.get_mut(&command.id), &command.result)
        {
            *expected = Some(agent.summary.as_str());
        }
    }
    let mut answers = BTreeMap::new();
    for (_, row) in &result {
        if let DocumentRow::Native(native) = row {
            if let Some((owner, rank)) = native.review_answer(&owners) {
                if answers.get(&owner).is_none_or(|(best, _)| rank >= *best) {
                    answers.insert(owner, (rank, row.key()));
                }
            }
        }
    }
    for (_, row) in &mut result {
        if let DocumentRow::Fact(Row::Event(e), target) = row {
            if e.review_rework {
                *target = e
                    .command_id
                    .and_then(|id| answers.get(&id))
                    .map(|(_, key)| *key);
            }
        }
    }
    result.into_iter().map(|(_, row)| row).collect()
}

fn merge_rows(mut native: Vec<conversation::TranscriptRow>, mut facts: Vec<Row>) -> Vec<Row> {
    // Lifecycle completion is the response footer, not a second result below
    // it. Keep failures/details and commands without a renderable answer.
    facts.retain(|row| {
        let Row::Event(event) = row else {
            return true;
        };
        if event.command_state != Some(CommandState::Succeeded) || event.log.is_some() {
            return true;
        }
        !native
            .iter_mut()
            .rev()
            .find_map(|row| match row {
                conversation::TranscriptRow::Message(id, message)
                    if Some(*id) == event.command_id
                        && matches!(
                            message.message["type"]
                                .as_str()
                                .or(message.message["role"].as_str()),
                            Some("assistant" | "user")
                        ) =>
                {
                    Some(conversation::command_completion_footer(message))
                }
                _ => None,
            })
            .unwrap_or(false)
    });
    // Separately loaded questions can precede every loaded message. They own
    // their clock and command scope; inheriting zero puts startup facts after them.
    let times = native
        .iter()
        .scan(0, |at, row| {
            match row {
                conversation::TranscriptRow::Message(_, m) => {
                    // A response's result exists at completion, not when its
                    // empty assistant envelope was created. Only select fact gaps;
                    // the authoritative native sequence remains untouched.
                    let value = &m.message;
                    let assistant = value["type"]
                        .as_str()
                        .or(value["role"].as_str())
                        .or(value["info"]["role"].as_str())
                        == Some("assistant");
                    *at = assistant
                        .then(|| {
                            value["time"]["completed"]
                                .as_u64()
                                .or_else(|| value["info"]["time"]["completed"].as_u64())
                        })
                        .flatten()
                        .filter(|at| *at > 0)
                        .unwrap_or_else(|| conversation::automation_message_time(m));
                    Some(*at)
                }
                conversation::TranscriptRow::Question(q) => Some(q.observed_unix_ms.unwrap_or(*at)),
                conversation::TranscriptRow::Factory(_) => Some(*at),
            }
        })
        .collect::<Vec<_>>();
    let bounds = |command: CommandId| {
        let mut positions = native.iter().enumerate().filter_map(|(n, row)| {
            let owner = match row {
                conversation::TranscriptRow::Message(id, _) => Some(*id),
                conversation::TranscriptRow::Question(q) => Some(q.command_id),
                conversation::TranscriptRow::Factory(_) => None,
            };
            (owner == Some(command)).then_some(n)
        });
        positions
            .next()
            .map(|first| first..positions.last().unwrap_or(first) + 1)
    };
    let ids = native
        .iter()
        .enumerate()
        .filter_map(|(n, row)| match row {
            conversation::TranscriptRow::Message(_, m) => {
                Some((m.message["id"].as_str()?.to_owned(), n))
            }
            _ => None,
        })
        .collect::<BTreeMap<_, _>>();
    let mut gaps = BTreeMap::<usize, Vec<((u64, u8, u64), Row)>>::new();
    for row in facts {
        let (at, kind, sequence, command) = match &row {
            Row::Order(t) => (t.created_unix_ms, 0, 0, None),
            Row::Settings(t) => (t.created_unix_ms, 0, 1, None),
            Row::Section(c, n) => (c.created_unix_ms, 1, *n as u64, Some(c.id)),
            Row::Event(e) => (e.created_unix_ms, 2, e.sequence, e.command_id),
            Row::Input(i, _) => (
                i.delivered_unix_ms.unwrap_or(i.accepted_unix_ms),
                3,
                i.sequence,
                i.command_id,
            ),
            Row::Result(id, _, at) => (*at, 4, 0, Some(*id)),
            Row::Pending(_, _, _) => (u64::MAX, 5, 0, None),
            Row::Native(_) => unreachable!(),
        };
        let scope = command.and_then(bounds).unwrap_or(0..native.len());
        let slot = match &row {
            Row::Order(_) | Row::Settings(_) => 0,
            Row::Section(c, _) => bounds(c.id).map(|r| r.start).unwrap_or_else(|| {
                factory_protocol::intent_history::causal_slot(&times, scope, at)
            }),
            // A late completion can belong after the next role's start. Keep
            // its lower causal bound, but do not clamp it to its own run's end.
            Row::Event(e)
                if matches!(
                    e.command_state,
                    Some(CommandState::Pending | CommandState::Accepted)
                ) && command.and_then(bounds).is_some() =>
            {
                scope.start
            }
            Row::Event(_) => {
                factory_protocol::intent_history::causal_slot(&times, scope.start..native.len(), at)
            }
            Row::Input(i, false) => ids
                .get(&factory_protocol::queued_prompt_message_id(i.request_id))
                .map(|n| n + 1)
                .unwrap_or_else(|| {
                    factory_protocol::intent_history::causal_slot(&times, scope, at)
                }),
            Row::Input(i, true) => {
                let id = factory_protocol::queued_prompt_message_id(i.request_id);
                native
                    .iter()
                    .position(|row| {
                        matches!(row,conversation::TranscriptRow::Message(_,m)
                    if m.message["parentID"]==id || m.message["info"]["parentID"]==id)
                    })
                    .unwrap_or_else(|| {
                        factory_protocol::intent_history::causal_slot(&times, scope, at)
                    })
            }
            Row::Result(id, _, _) => bounds(*id).map(|r| r.end).unwrap_or_else(|| {
                factory_protocol::intent_history::causal_slot(&times, scope, at)
            }),
            _ => factory_protocol::intent_history::causal_slot(&times, scope, at),
        };
        gaps.entry(slot)
            .or_default()
            .push(((at, kind, sequence), row));
    }
    let mut result = Vec::new();
    for (n, row) in native
        .into_iter()
        .map(Some)
        .chain(std::iter::once(None))
        .enumerate()
    {
        if let Some(mut facts) = gaps.remove(&n) {
            facts.sort_by_key(|(key, _)| *key);
            result.extend(facts.into_iter().map(|(_, row)| row));
        }
        if let Some(row) = row {
            result.push(Row::Native(row));
        }
    }
    let mut attempts = BTreeMap::new();
    for row in &mut result {
        if let Row::Section(command, number) = row {
            let count = attempts.entry(intent_run_stage(command)).or_insert(0);
            *count += 1;
            *number = *count;
        }
    }
    result
}
fn order_runs(
    commands: &BTreeMap<CommandId, RunnerCommand>,
    entries: &mut [(CommandId, Arc<ArchivedMessage>)],
) {
    let boundaries = commands
        .values()
        .map(|c| (agent_message_id(c.id), c.id))
        .collect::<BTreeMap<_, _>>();
    let mut owners = BTreeMap::new();
    for (source, message) in entries.iter_mut() {
        let Some(command) = commands.get(source) else {
            continue;
        };
        let owner = owners.entry(command.session_root()).or_insert(*source);
        if let Some(boundary) = message.message["id"]
            .as_str()
            .and_then(|id| boundaries.get(id))
        {
            *owner = *boundary;
        }
        *source = *owner;
    }
    // Archive positions group entire sessions by root. A continuation can run
    // after another role, so first resolve native prompt boundaries, then place
    // each execution in Factory order. Stable sorting preserves native order
    // within a run, including revisions and messages with unreliable clocks.
    entries.sort_by_key(|(id, _)| (commands.get(id).map_or(0, |c| c.created_unix_ms), *id));
}

pub(crate) fn navigation(app: &mut App, index: usize, menu: &egui::Response, open: bool) {
    let mut jump = None;
    let popup = egui::Popup::menu(menu);
    let popup = if open {
        popup.open_memory(egui::SetOpenCommand::Bool(true))
    } else {
        popup
    };
    popup.show(|ui| {
        let mut commands = app.tabs[index]
            .intent_history
            .commands
            .values()
            .collect::<Vec<_>>();
        commands.sort_by_key(|c| (c.created_unix_ms, c.id));
        let mut attempts = BTreeMap::new();
        for c in commands {
            let number = attempts.entry(intent_run_stage(c)).or_insert(0);
            *number += 1;
            let option = ui.selectable_label(false, sections::label(c, *number));
            #[cfg(test)]
            ui.data_mut(|d| {
                d.insert_temp(
                    egui::Id::new(("test-intent-section-choice", c.id)),
                    option.rect,
                )
            });
            if option.clicked() {
                jump = Some(c.id);
                ui.close();
            }
        }
    });
    #[cfg(test)]
    menu.ctx.data_mut(|d| {
        d.insert_temp(egui::Id::new("test-intent-jump-menu"), menu.rect);
    });
    if let Some(jump) = jump {
        app.tabs[index].intent_history.jump = Some(egui::Id::new(("intent-section", jump)));
    }
}

pub(crate) fn question_for_composer<'a>(
    questions: impl Iterator<Item = &'a Question>,
) -> Option<&'a Question> {
    questions
        .filter(|q| question_blocks_prompt(q))
        .min_by_key(|q| (!needs_answer(q), q.id))
}

mod transcript;
pub(crate) use transcript::show;

#[cfg(test)]
#[path = "../tests/unit/intent_history_view/tests.rs"]
mod tests;

impl State {
    fn retry_read(&mut self, app: &mut App, id: TicketId, part: usize) {
        match part {
            0 => {
                self.input_before = None;
                self.input_read
                    .fetch(app, &format!("/v1/tasks/{id}/inputs"));
            }
            1 => {
                self.event_before = None;
                self.event_read
                    .fetch(app, &format!("/v1/tasks/{id}/history"));
            }
            _ => self.payload.fetch(app, &format!("/v1/tasks/{id}")),
        }
    }
}
fn archive_error(
    ui: &mut egui::Ui,
    app: &mut App,
    index: usize,
    command: CommandId,
    error: &str,
    read_mode: impl FnOnce(&crate::app::SessionTab) -> ArchiveRead,
) {
    conversation::factory_error(ui, error);
    let retry = design::button(
        ui,
        egui::Button::new(crate::tr!("Erneut versuchen")),
        design::offline(app.online).or(design::pending(
            app.tabs[index].loading.contains_key(&command),
        )),
    );
    #[cfg(test)]
    ui.data_mut(|d| {
        d.insert_temp(
            egui::Id::new(("test-intent-archive-retry", command)),
            retry.rect,
        )
    });
    if retry.clicked() {
        let request = app.next_request;
        app.next_request += 1;
        let mode = read_mode(&app.tabs[index]);
        app.tabs[index].loading.insert(command, (request, mode));
        app.backend.archive(command, mode, request, false);
    }
}
