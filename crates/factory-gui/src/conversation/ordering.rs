use super::*;

impl TranscriptCache {
    pub(crate) fn project(
        &mut self,
        rows: &Arc<Vec<TranscriptRow>>,
        versions: bool,
        snapshot: Option<&factory_protocol::Snapshot>,
    ) -> Arc<Projection> {
        self.projection
            .get_or_insert_with(|| {
                let _span = crate::render_profile::Span::new("history.project");
                let display =
                    yoke::Yoke::<Projected<'static>, _>::attach_to_cart(rows.clone(), |rows| {
                        Projected(display_rows_with_execution(rows, versions, snapshot))
                    });
                let reuse = self.append_base.take().filter(|old| {
                    let new = &display.get().0;
                    new.len() >= old.display().len()
                        && old
                            .display()
                            .iter()
                            .zip(new)
                            .all(|(a, b)| a.same_measured_row(b))
                });
                let revision = if let Some(old) = reuse {
                    old.revision
                } else {
                    // Keep the content-derived key across tab switches, but
                    // don't reuse an append's older key if its suffix vanished.
                    let content = crate::model::hash_of(
                        rows.iter().map(TranscriptRow::key).collect::<Vec<_>>(),
                    );
                    if self.last_layout_revision == Some(content) {
                        !content
                    } else {
                        content
                    }
                };
                self.last_layout_revision = Some(revision);
                Arc::new(Projection { display, revision })
            })
            .clone()
    }

    // A replacement of the final, unfinished prose message cannot change
    // activity groups, folded outcomes or question placement. Its starting
    // position stays valid; VirtualList measures its live height when visible.
    fn update_tail(&mut self, sources: &[(CommandId, Arc<ArchivedMessage>)]) -> bool {
        let Some((last, prefix)) = sources.split_last() else {
            return false;
        };
        let Some((old, previous)) = self.sources.split_last() else {
            return false;
        };
        let Some(TranscriptRow::Message(command, entry)) = self.rows.last() else {
            return false;
        };
        if prefix.len() != previous.len()
            || *command != last.0
            || old.0 != last.0
            || !Arc::ptr_eq(entry, &old.1)
            || last.1.sequence < old.1.sequence
            || message_identity(entry) != message_identity(&last.1)
            || !prefix
                .iter()
                .zip(previous)
                .all(|((id, a), (other, b))| id == other && Arc::ptr_eq(a, b))
        {
            return false;
        }
        for value in [&entry.message, &last.1.message] {
            if !native_blocks::recovered(value)
                || activity_turn_complete(value)
                || !parts(value).iter().all(|p| matches!(p, Part::Text(_)))
            {
                return false;
            }
        }
        *Arc::make_mut(&mut self.rows).last_mut().unwrap() =
            TranscriptRow::Message(last.0, last.1.clone());
        true
    }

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
            && self
                .sources
                .iter()
                .zip(&sources)
                .all(|((id, old), (next_id, next))| id == next_id && Arc::ptr_eq(old, next));
        let stable = self.context == Some(context)
            && same_snapshot
            && self.positions == *positions
            && self.questions == *questions;
        if stable && !same_sources && !context.3 && self.update_tail(&sources) {
            self.sources = sources;
        } else if !stable || !same_sources {
            let _span = crate::render_profile::Span::new("history.prepare");
            // Compare the projected rows, not their source snapshot. Appends
            // and unrelated snapshot updates can keep the measured prefix.
            self.append_base = self.projection.take().filter(|old| {
                self.context == Some(context) && Arc::ptr_eq(old.display.backing_cart(), &self.rows)
            });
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

pub(super) fn message_identity(entry: &ArchivedMessage) -> (Option<&str>, u64) {
    let id = entry.message["id"].as_str().filter(|id| !id.is_empty());
    (id, if id.is_none() { entry.sequence } else { 0 })
}

impl DisplayRow<'_> {
    /// Locate the first displayed answer text, not the preceding tool group.
    pub(crate) fn review_answer(
        &self,
        owners: &BTreeMap<CommandId, Option<&str>>,
    ) -> Option<(CommandId, u8)> {
        let (command, entry, range) = match self {
            Self::Original(TranscriptRow::Message(id, entry)) => (*id, entry, None),
            Self::MessageSlice(id, entry, range, _) => (*id, *entry, Some(range)),
            _ => return None,
        };
        let value = &entry.message;
        let expected = owners.get(&command)?;
        if value["type"].as_str().or(value["role"].as_str()) != Some("assistant")
            || !value["error"].is_null()
            || value["finish"]
                .as_str()
                .is_some_and(|finish| finish != "stop")
        {
            return None;
        }
        let parts = parts(value);
        let (first, text) = previews::reviewer_text(&parts)?;
        if text.trim().is_empty() || range.is_some_and(|range| !range.contains(&first)) {
            return None;
        }
        let rank = if expected.is_some_and(|expected| expected.trim() == text.trim()) {
            4
        } else if matches!(
            serde_json::from_str(text.trim()),
            Ok(ReviewerDecision::Rework { .. })
        ) {
            3
        } else if value["finish"] == "stop" {
            2
        } else {
            1
        };
        Some((command, rank))
    }

    fn same_measured_row(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Original(TranscriptRow::Message(a, first)),
                Self::Original(TranscriptRow::Message(b, second)),
            ) => a == b && Arc::ptr_eq(first, second),
            (
                Self::Original(TranscriptRow::Question(first)),
                Self::Original(TranscriptRow::Question(second)),
            ) => first == second,
            (
                Self::MessageSlice(a, first, range, last),
                Self::MessageSlice(b, second, other_range, other_last),
            ) => a == b && Arc::ptr_eq(first, second) && range == other_range && last == other_last,
            (Self::Reasoning(first, text), Self::Reasoning(second, other)) => {
                Arc::ptr_eq(first, second) && text == other
            }
            (Self::Activity(first), Self::Activity(second)) => {
                first.len() == second.len()
                    && first.iter().zip(second).all(|(a, b)| {
                        a.command == b.command
                            && std::ptr::eq(a.entry, b.entry)
                            && std::ptr::eq(a.value, b.value)
                            && a.part == b.part
                            && a.kind == b.kind
                            && a.turn_complete == b.turn_complete
                            && a.background_running == b.background_running
                            && a.background_result.map(std::ptr::from_ref)
                                == b.background_result.map(std::ptr::from_ref)
                            && a.merged == b.merged
                    })
            }
            _ => false,
        }
    }

    /// Original native row containing this projected slice/group. External
    /// document facts can separate groups without resetting turn processing.
    pub(crate) fn source_key(&self) -> egui::Id {
        match self {
            Self::Original(_) => self.anchor_key(false),
            Self::MessageSlice(_, entry, _, _) | Self::Reasoning(entry, _) => {
                egui::Id::new(("message", message_identity(entry)))
            }
            Self::Activity(items) => egui::Id::new(("message", message_identity(items[0].entry))),
        }
    }

    pub(crate) fn contains_anchor(&self, key: egui::Id, versions: bool) -> bool {
        self.anchor_key(versions) == key
            || matches!(self, Self::Activity(items) if items.iter().any(|item|
            item.expansion_key() == key || egui::Id::new(("activity", message_identity(item.entry), item.part)) == key))
    }

    pub fn anchor_key(&self, versions: bool) -> egui::Id {
        match self {
            Self::Original(TranscriptRow::Message(_, entry)) if versions => {
                egui::Id::new(("revision", entry.sequence))
            }
            Self::Original(TranscriptRow::Message(_, entry)) => {
                egui::Id::new(("message", message_identity(entry)))
            }
            Self::Original(TranscriptRow::Question(q)) => egui::Id::new(("question", q.id)),
            Self::Original(TranscriptRow::Factory(step)) => egui::Id::new(("factory", step.key())),
            Self::MessageSlice(_, entry, range, _) => {
                egui::Id::new(("slice", message_identity(entry), range.start))
            }
            Self::Reasoning(entry, _) => egui::Id::new(("reasoning", message_identity(entry))),
            Self::Activity(items) => {
                // Prepending can extend a group at its beginning, not its end.
                let last = items.last().unwrap();
                egui::Id::new(("activity", message_identity(last.entry), last.part))
            }
        }
    }

    pub(crate) fn expanded_anchor_rect(&self, ui: &egui::Ui, key: egui::Id) -> Option<egui::Rect> {
        if matches!(self,Self::Activity(items) if items.iter().any(|item|item.expansion_key()==key))
        {
            ui.data(|data| data.get_temp::<egui::Rect>(key.with("rect")))
        } else {
            None
        }
    }
}

impl Activity<'_> {
    pub(super) fn expansion_key(&self) -> egui::Id {
        egui::Id::new((
            "session-activity",
            self.command,
            message_identity(self.entry),
            self.part,
        ))
    }

    pub(super) fn running(&self) -> bool {
        if self.background_result.is_some() {
            return false;
        }
        let shell = matches!(tool_name(self.value), "shell" | "bash")
            || self.value["type"].as_str().or(self.value["role"].as_str()) == Some("shell");
        self.background_running
            || ((!self.turn_complete || shell)
                && (self.part.is_some()
                    || self.value["type"].as_str().or(self.value["role"].as_str())
                        == Some("shell"))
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
    if versions {
        return entries;
    }
    let mut latest = BTreeMap::new();
    let mut first_seen = BTreeMap::new();
    for (command, entry) in entries {
        let id = entry.message["id"].as_str().filter(|id| !id.is_empty());
        // Unknown native shapes without an ID are not revisions of one shared
        // empty ID. Keep every source row and provide the plain-text fallback.
        let key = (
            id.map(str::to_owned),
            if id.is_none() { entry.sequence } else { 0 },
        );
        first_seen.entry(key.clone()).or_insert_with(|| {
            id.and_then(|id| message_positions.and_then(|positions| positions.get(id)))
                .copied()
                .unwrap_or(entry.sequence)
        });
        latest.insert(key, (command, entry));
    }
    let mut ordered: Vec<_> = latest
        .into_iter()
        .map(|(key, entry)| (first_seen[&key], entry))
        .collect();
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
    let mut present: BTreeSet<_> = entries
        .iter()
        .filter_map(|(_, entry)| entry.message["id"].as_str().map(str::to_owned))
        .collect();
    for command in snapshot.commands.iter().filter(|command| {
        command.session_root() == root
            && matches!(
                command.state,
                CommandState::Succeeded | CommandState::Failed
            )
    }) {
        let Some(spec) = command.agent_spec.as_ref().filter(|spec| spec.manual_turn) else {
            continue;
        };
        if spec.prompt.trim().is_empty()
            && spec
                .user_prompt
                .as_deref()
                .is_none_or(|text| text.trim().is_empty())
            && spec.images.is_empty()
            && spec.files.is_empty()
        {
            continue;
        }
        let id = agent_message_id(command.id);
        if !present.insert(id.clone()) {
            continue;
        }
        let attachments: Vec<_> = spec
            .images
            .iter()
            .map(|file| file.name.as_str())
            .chain(spec.files.iter().map(|file| file.name.as_str()))
            .map(|name| serde_json::json!({"type":"file","name":name}))
            .collect();
        let fallback = (
            command.id,
            Arc::new(ArchivedMessage {
                sequence: 0,
                sample_revision: 0,
                captured_unix_ms: command.created_unix_ms,
                message: serde_json::json!({
                    "id":id, "type":"user",
                    "text":spec.user_prompt.as_ref().filter(|text| !text.trim().is_empty()).unwrap_or(&spec.prompt),
                    "parts":attachments,
                    "factory_prompt_fallback":true,
                    "factory_prompt_state":command.state,
                    "time":{"created":command.created_unix_ms},
                }),
            }),
        );
        // Insert only the missing request; do not sort native rows by clocks.
        let position = entries
            .iter()
            .position(|(_, entry)| {
                entry.message["time"]["created"]
                    .as_u64()
                    .unwrap_or(entry.captured_unix_ms)
                    > command.created_unix_ms
            })
            .unwrap_or(entries.len());
        entries.insert(position, fallback);
    }
}

impl ActivityKind {
    pub(super) fn tool(tool: &Value) -> Self {
        match tool_name(tool) {
            "read" | "glob" | "grep" | "list" => Self::Read,
            "bash" | "shell" => Self::Command,
            "apply_patch" | "patch" | "edit" | "multiedit" | "write" => Self::Edit,
            _ => Self::Tool,
        }
    }

    pub(super) fn count(self, count: usize) -> String {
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
    display_rows_at_boundaries(rows, versions, &BTreeSet::new())
}

pub(super) fn display_rows_at_boundaries<'a>(
    rows: &'a [TranscriptRow],
    versions: bool,
    boundaries: &BTreeSet<usize>,
) -> Vec<DisplayRow<'a>> {
    let completed = completed_activity_turns(rows);
    let mut display = Vec::new();
    let projected_scripts = rows
        .iter()
        .filter_map(|row| match row {
            TranscriptRow::Factory(crate::project_merger_view::TimelineStep::NativeScript(
                entry,
                index,
                _,
            )) => Some((message_identity(entry), *index)),
            _ => None,
        })
        .collect::<BTreeSet<_>>();
    let mut pending: Vec<Activity<'_>> = Vec::new();
    fn flush<'a>(display: &mut Vec<DisplayRow<'a>>, pending: &mut Vec<Activity<'a>>) {
        if !pending.is_empty() {
            display.push(DisplayRow::Activity(std::mem::take(pending)));
        }
    }
    for (row_index, row) in rows.iter().enumerate() {
        if boundaries.contains(&row_index) {
            flush(&mut display, &mut pending);
        }
        if let TranscriptRow::Message(command, entry) = row {
            let message = &entry.message;
            if !versions {
                if pending
                    .last()
                    .is_some_and(|activity| activity.command != *command)
                {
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
                    pending.push(Activity {
                        command: *command,
                        entry,
                        part: None,
                        value: message,
                        kind,
                        turn_complete: completed[row_index],
                        background_running: false,
                        background_result: None,
                        merged: false,
                    });
                    continue;
                }
            }
            if versions {
                if message["type"].as_str().or(message["role"].as_str()) == Some("assistant") {
                    let parts = parts(message);
                    if reasoning_only(&parts) && !has_response_tail(message, &parts) {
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
                                    display.push(DisplayRow::MessageSlice(
                                        *command,
                                        entry,
                                        start..index,
                                        false,
                                    ));
                                }
                                if projected_scripts.contains(&(message_identity(entry), index)) {
                                    flush(&mut display, &mut pending);
                                } else if matches!(
                                    tool_name(tool),
                                    "question" | "form" | "permission"
                                ) || subagent_results::is_spawn(tool)
                                {
                                    // A native question and its result belong in the
                                    // transcript, not inside a collapsed generic tool group.
                                    flush(&mut display, &mut pending);
                                    display.push(DisplayRow::MessageSlice(
                                        *command,
                                        entry,
                                        index..index + 1,
                                        false,
                                    ));
                                } else {
                                    pending.push(Activity {
                                        command: *command,
                                        entry,
                                        part: Some(index),
                                        value: tool,
                                        kind: ActivityKind::tool(tool),
                                        turn_complete: completed[row_index],
                                        background_running: false,
                                        background_result: None,
                                        merged: false,
                                    });
                                }
                            } else if !matches!(part, Part::HiddenReasoning | Part::Reasoning(_)) {
                                start.get_or_insert(index);
                            }
                        }
                        if start.is_some() || has_tail {
                            flush(&mut display, &mut pending);
                            display.push(DisplayRow::MessageSlice(
                                *command,
                                entry,
                                start.unwrap_or(parts.len())..parts.len(),
                                true,
                            ));
                        }
                    } else if has_tail || !reasoning_only(&parts) {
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
        if let DisplayRow::Activity(items) = row {
            items.retain(|item| !item.merged);
        }
    }
    display.retain(|row| !matches!(row, DisplayRow::Activity(items) if items.is_empty()));
    for row in rows.iter().rev() {
        let TranscriptRow::Message(_, entry) = row else {
            break;
        };
        let content = parts(&entry.message);
        if has_response_tail(&entry.message, &content) {
            break;
        }
        match content.iter().rev().find(|part| {
            !matches!(part, Part::HiddenReasoning)
                && !matches!(part, Part::Text(text) if text.trim().is_empty())
        }) {
            Some(Part::Reasoning(text)) => {
                display.push(DisplayRow::Reasoning(entry, text));
                break;
            }
            None if !content.is_empty() => continue,
            _ => break,
        }
    }
    display
}

/// A completed tool invocation can have handed off a still-running process.
/// Match its later harness result in execution order; never alter native data.
pub(super) fn project_background_shells(display: &mut [DisplayRow<'_>]) {
    let mut items: Vec<_> = display
        .iter_mut()
        .filter_map(|row| match row {
            DisplayRow::Activity(items) => Some(items.iter_mut()),
            _ => None,
        })
        .flatten()
        .collect();
    let mut pending: BTreeMap<(CommandId, String), std::collections::VecDeque<usize>> =
        BTreeMap::new();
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
                    let position = queue.iter().position(|index| {
                        background_shell_task_id(items[*index].value).as_deref() == Some(id)
                    })?;
                    queue.remove(position)
                } else {
                    queue.pop_front()
                }
            });
            if let Some(launch) = launch {
                items[launch].background_running = false;
                items[launch].background_result = Some(items[index].value);
                items[index].merged = true;
            }
        }
    }
}

pub(super) fn background_shell_started(part: &Value) -> bool {
    background_shell_task_id(part).is_some()
}

pub(super) fn background_shell_task_id(part: &Value) -> Option<String> {
    if !matches!(tool_name(part), "shell" | "bash") {
        return None;
    }
    let output = tool_output(part);
    output
        .trim_start()
        .strip_prefix("Command moved to the background (shell ID: ")?
        .split_once(')')
        .map(|(id, _)| id.to_owned())
}

pub(super) fn background_shell_attribute<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    let text = parts(value).into_iter().find_map(|part| match part {
        Part::Text(text) => Some(text),
        _ => None,
    })?;
    let header = text.split("command=").next()?;
    let (_, attribute) = header.split_once(&format!(" {name}="))?;
    let quote = attribute
        .chars()
        .next()
        .filter(|quote| matches!(quote, '\'' | '"'))?;
    attribute[1..].split_once(quote).map(|(value, _)| value)
}

/// Settle turn-bound activity when native history has no final marker.
/// A Factory execution result says nothing about a shell process's lifetime.
/// This changes presentation only, never native data.
pub fn display_rows_with_execution<'a>(
    rows: &'a [TranscriptRow],
    versions: bool,
    snapshot: Option<&factory_protocol::Snapshot>,
) -> Vec<DisplayRow<'a>> {
    display_rows_with_execution_boundaries(rows, versions, snapshot, &BTreeSet::new())
}

pub(crate) fn display_rows_with_execution_boundaries<'a>(
    rows: &'a [TranscriptRow],
    versions: bool,
    snapshot: Option<&factory_protocol::Snapshot>,
    boundaries: &BTreeSet<usize>,
) -> Vec<DisplayRow<'a>> {
    let mut display = display_rows_at_boundaries(rows, versions, boundaries);
    let finished: BTreeSet<_> = snapshot
        .into_iter()
        .flat_map(|snapshot| &snapshot.commands)
        .filter(|command| agent_execution_finished(command))
        .map(|command| command.id)
        .collect();
    for row in &mut display {
        if let DisplayRow::Activity(items) = row {
            for item in items {
                item.turn_complete |= finished.contains(&item.command);
            }
        }
    }
    display
}

pub(super) fn activity_turn_complete(message: &Value) -> bool {
    let role = message["type"].as_str().or(message["role"].as_str());
    (role == Some("idle")
        && matches!(
            message["outcome"].as_str(),
            Some("succeeded" | "failed" | "interrupted")
        ))
        || (role == Some("assistant")
            && (activity_turn_complete(&message["_factory_turn_marker"])
                || response_footer(message, &parts(message)).is_some()
                || (message["time"]["completed"].is_number()
                    && matches!(
                        message["finish"].as_str(),
                        Some("stop" | "length" | "content-filter" | "error")
                    ))))
}

pub(super) fn completed_activity_turns(rows: &[TranscriptRow]) -> Vec<bool> {
    let mut completed = vec![false; rows.len()];
    let mut turns: BTreeMap<CommandId, Vec<usize>> = BTreeMap::new();
    for (index, row) in rows.iter().enumerate() {
        let TranscriptRow::Message(command, entry) = row else {
            continue;
        };
        let turn = turns.entry(*command).or_default();
        if entry.message["type"]
            .as_str()
            .or(entry.message["role"].as_str())
            == Some("user")
            && subagent_results::result(&entry.message).is_none()
        {
            // A later prompt is an execution boundary even if the previous
            // turn's idle marker was not archived.
            for index in turn.drain(..) {
                completed[index] = true;
            }
        }
        turn.push(index);
        if activity_turn_complete(&entry.message) {
            for index in turn.drain(..) {
                completed[index] = true;
            }
        }
    }
    completed
}

pub(super) fn reasoning_only(parts: &[Part<'_>]) -> bool {
    !parts.is_empty()
        && parts
            .iter()
            .all(|part| matches!(part, Part::HiddenReasoning | Part::Reasoning(_)))
}

pub(super) fn has_response_tail(message: &Value, parts: &[Part<'_>]) -> bool {
    response_footer(message, parts).is_some()
        || !message["error"].is_null()
        || !message["retry"].is_null()
        || !message["_factory_turn_marker"]["error"].is_null()
        || message[ARCHIVE_FILES_KEY]
            .as_array()
            .is_some_and(|files| !files.is_empty())
        || has_archive_inline_files(message)
}

pub(super) fn activity_summary(items: &[Activity<'_>]) -> String {
    let kinds = [
        ActivityKind::Read,
        ActivityKind::Command,
        ActivityKind::Edit,
        ActivityKind::Tool,
        ActivityKind::Instruction,
    ];
    let mut counts = [0; 5];
    for item in items {
        counts[item.kind as usize] += 1;
    }
    kinds
        .into_iter()
        .zip(counts)
        .filter(|(_, count)| *count != 0)
        .map(|(kind, count)| kind.count(count))
        .collect::<Vec<_>>()
        .join(", ")
}
