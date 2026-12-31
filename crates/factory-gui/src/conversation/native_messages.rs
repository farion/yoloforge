use super::*;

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
    let content = message["content"].as_array();
    let legacy = message["parts"]
        .as_array()
        .filter(|parts| Some(*parts) != content);
    for content in content.into_iter().chain(legacy) {
        for part in content {
            match part["type"].as_str() {
                Some("text") => {
                    if let Some(text) = part["text"].as_str() {
                        if !text.is_empty() && message["text"].as_str() != Some(text) {
                            out.push(Part::Text(text));
                        } else if text.is_empty()
                            && part.as_object().is_some_and(|object| object.len() > 2)
                        {
                            out.push(Part::Other(part));
                        }
                    } else {
                        out.push(Part::Other(part));
                    }
                }
                Some("reasoning") => {
                    match part["text"].as_str() {
                        Some("") | None
                            if part["native"]["reasoningEncryptedContent"]
                                .as_str()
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

fn completed_reply(message: &Value) -> bool {
    message["type"].as_str().or(message["role"].as_str()) == Some("assistant")
        && message["error"].is_null()
        && (message["finish"] == "stop"
            || message["finish"].is_null() && message["time"]["completed"].is_number())
}

#[derive(Default)]
pub(crate) struct ReplyActions<'a> {
    pub blocks: std::collections::BTreeMap<usize, (Vec<(Option<usize>, &'a str)>, &'a str)>,
    pub offers: Vec<(String, &'a str)>,
    pub footer: Option<(crate::directs::Action, &'a str)>,
}

pub(crate) fn reply_actions<'a>(
    command: CommandId,
    entry: &'a ArchivedMessage,
    content: &[Part<'a>],
) -> ReplyActions<'a> {
    use crate::directs::Action;
    use factory_protocol::directs::{follow_up_key, suggestions, SuggestedAction};
    let mut reply = ReplyActions::default();
    let mut briefs = Vec::new();
    let mut last = None;
    for (part, item) in content.iter().enumerate() {
        let Part::Text(text) = item else { continue };
        if text.trim().is_empty() {
            continue;
        }
        last = Some((part, *text));
        let (blocks, tail) = suggestions(text);
        if !blocks.is_empty() {
            let blocks = blocks
                .into_iter()
                .map(|(kind, brief)| match kind {
                    SuggestedAction::FollowUp => {
                        briefs.push(brief);
                        (Some(briefs.len() - 1), brief)
                    }
                    SuggestedAction::Release => (None, brief),
                })
                .collect();
            reply.blocks.insert(part, (blocks, tail));
        }
    }
    if !completed_reply(&entry.message) {
        return reply;
    }
    let count = briefs.len();
    let answer = crate::directs::answer_id(command, entry);
    reply.offers = briefs
        .into_iter()
        .enumerate()
        .map(|(index, brief)| (follow_up_key(&answer, index, count), brief))
        .collect();
    if let Some((part, text)) = last {
        reply.footer = match reply.blocks.get(&part) {
            Some((blocks, tail)) if tail.trim().is_empty() => match blocks.last().copied() {
                Some((None, brief)) => Some((Action::Release, brief)),
                Some((Some(_), brief)) if count == 1 => Some((Action::FollowUp, brief)),
                _ => None,
            },
            None if factory_protocol::releases::pending_rollout(text) => {
                Some((Action::Release, text))
            }
            _ => None,
        };
    }
    reply
}

pub(crate) fn direct_action(message: &Value) -> Option<(usize, crate::directs::Action, &str)> {
    if !completed_reply(message) {
        return None;
    }
    let (index, text) = parts(message)
        .into_iter()
        .enumerate()
        .rev()
        .find_map(|(i, part)| match part {
            Part::Text(text) if !text.trim().is_empty() => Some((i, text)),
            _ => None,
        })?;
    let (action, brief) = crate::directs::suggestion(text)?;
    Some((index, action, brief))
}

/// Ignore transport/status rows, but never offer an action from an older turn
/// or from an assistant message followed by more assistant output.
pub(super) fn latest_action_message<'a>(
    messages: impl DoubleEndedIterator<Item = &'a Value>,
) -> Option<&'a Value> {
    messages
        .rev()
        .find(|message| {
            matches!(
                message["type"].as_str().or(message["role"].as_str()),
                Some("user" | "assistant")
            )
        })
        .filter(|message| direct_action(message).is_some())
}

pub fn tool_name(part: &Value) -> &str {
    [&part["name"], &part["tool"]]
        .into_iter()
        .find_map(nonblank_string)
        .unwrap_or("")
}

pub fn tool_status(part: &Value) -> &str {
    if part["type"].as_str().or(part["role"].as_str()) == Some("synthetic")
        && background_shell_result(part).is_some()
    {
        return if matches!(
            background_shell_attribute(part, "state"),
            Some("failed" | "error" | "cancelled" | "interrupted")
        ) {
            "failed"
        } else {
            "completed"
        };
    }
    [&part["state"]["status"], &part["status"]]
        .into_iter()
        .find_map(nonblank_string)
        .unwrap_or("")
}

pub(super) fn nonblank_string(value: &Value) -> Option<&str> {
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
    let content = part["state"]
        .get("content")
        .or_else(|| part["state"].get("output"))
        .or_else(|| part.get("output"));
    match content {
        Some(Value::String(text)) => Cow::Borrowed(text),
        Some(Value::Array(values)) if values.iter().any(|value| value["text"].is_string()) => {
            Cow::Owned(
                values
                    .iter()
                    .map(|v| {
                        v["text"]
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| serde_json::to_string_pretty(v).unwrap_or_default())
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        }
        Some(value) => Cow::Owned(serde_json::to_string_pretty(value).unwrap_or_default()),
        None => Cow::Borrowed(""),
    }
}

pub(super) fn response_footer(message: &Value, content: &[Part<'_>]) -> Option<String> {
    if message["type"].as_str().or(message["role"].as_str()) != Some("assistant")
        || !message["error"].is_null()
        || matches!(message["finish"].as_str(), Some("tool-calls" | "error"))
        || !content
            .iter()
            .any(|part| matches!(part, Part::Text(text) if !text.trim().is_empty()))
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
    if let Some(name) = model["name"]
        .as_str()
        .filter(|name| !name.is_empty())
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

/// Reuse the native turn marker/footer for a successful Factory command.
/// Only presentation copies are changed; the original event/archive survives.
pub(crate) fn command_completion_footer(message: &mut Arc<ArchivedMessage>) -> bool {
    let value = &message.message;
    if response_footer(value, &parts(value)).is_none() {
        return false;
    }
    if !value["_factory_turn_marker"].is_null() {
        return native_blocks::turn_outcome(&value["_factory_turn_marker"]) == Some("succeeded");
    }
    let marker = serde_json::json!({"id":format!("factory-command-completion-{}",value["id"].as_str().unwrap_or_default()),
        "type":"idle","outcome":"succeeded","time":{"created":value["time"]["completed"]}});
    Arc::make_mut(message).message["_factory_turn_marker"] = marker;
    true
}

pub(crate) fn fold_turn_outcomes(entries: &mut Vec<(CommandId, Arc<ArchivedMessage>)>) {
    native_blocks::fold_recovered_notices(entries);
    let mut footers = BTreeMap::new();
    let mut folded = BTreeSet::new();
    for index in 0..entries.len() {
        let value = &entries[index].1.message;
        match value["type"].as_str().or(value["role"].as_str()) {
            Some("user") if subagent_results::result(value).is_none() => {
                footers.remove(&entries[index].0);
            }
            Some("assistant") if response_footer(value, &parts(value)).is_some() => {
                footers.insert(entries[index].0, index);
            }
            Some("idle") => {
                if native_blocks::turn_outcome(value).is_some() {
                    if let Some(target) = footers.remove(&entries[index].0) {
                        let marker = value.clone();
                        // Presentation copy only: original archive rows and the
                        // technical revision view retain the native idle entry.
                        Arc::make_mut(&mut entries[target].1).message["_factory_turn_marker"] =
                            marker;
                        folded.insert(index);
                    }
                }
                footers.remove(&entries[index].0);
            }
            _ => {}
        }
    }
    let mut index = 0;
    entries.retain(|_| {
        let keep = !folded.contains(&index);
        index += 1;
        keep
    });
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
        if message["type"] != PUBLICATION_ARCHIVE_TYPE
            || message["id"] != format!("factory_publication_{command}")
        {
            continue;
        }
        if let Ok(notice) =
            serde_json::from_value::<PublicationNotice>(message["publication"].clone())
        {
            integrated.insert(
                *command,
                matches!(
                    notice.outcome,
                    PublicationOutcome::Local | PublicationOutcome::Managed
                ),
            );
        }
    }
    let mut folded = std::collections::BTreeSet::new();
    for (command, index) in footers {
        let published = snapshot.is_some_and(|s| {
            s.commands.iter().any(|delivery| {
                retired_worktree_after_publication(delivery)
                    && crate::model::publication_session_source(s, delivery)
                        .is_some_and(|source| source.id == command)
            })
        });
        if let Some(status) = if published {
            Some(true)
        } else {
            integrated.get(&command).copied()
        } {
            std::sync::Arc::make_mut(&mut entries[index].1).message["_factory_footer_integrated"] =
                serde_json::json!(status);
            folded.insert(command);
        }
    }
    entries.retain(|(command, entry)| {
        entry.message["type"] != PUBLICATION_ARCHIVE_TYPE
            || !folded.contains(command)
            || matches!(
                serde_json::from_value::<PublicationNotice>(entry.message["publication"].clone()),
                Ok(PublicationNotice {
                    outcome: PublicationOutcome::Blocked,
                    ..
                })
            )
    });
}
