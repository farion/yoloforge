use super::*;

pub(crate) fn automation_message_time(entry: &ArchivedMessage) -> u64 {
    entry.message["time"]["created"]
        .as_u64()
        .or_else(|| entry.message["info"]["time"]["created"].as_u64())
        .unwrap_or(entry.captured_unix_ms)
}

pub(crate) fn project_script_steps(
    entries: &[(CommandId, Arc<ArchivedMessage>)],
) -> Vec<crate::project_merger_view::TimelineStep> {
    let mut steps = Vec::new();
    for (_, entry) in entries {
        if entry.message["type"]
            .as_str()
            .or(entry.message["role"].as_str())
            != Some("assistant")
        {
            continue;
        }
        for (index, part) in parts(&entry.message).into_iter().enumerate() {
            let Part::Tool(tool) = part else {
                continue;
            };
            if project_script_command(tool).is_some() {
                steps.push(crate::project_merger_view::TimelineStep::NativeScript(
                    entry.clone(),
                    index,
                    tool["state"]["time"]["start"]
                        .as_u64()
                        .unwrap_or_else(|| automation_message_time(entry)),
                ));
            }
        }
    }
    steps
}

pub(crate) fn project_script_command(tool: &Value) -> Option<&str> {
    if !matches!(tool_name(tool), "shell" | "bash") {
        return None;
    }
    if tool_status(tool) == "pending" && tool["state"]["time"]["start"].as_u64().is_none() {
        return None;
    }
    let input = tool_input(tool);
    input["command"]
        .as_str()
        .or(input.as_str())
        .filter(|command| {
            command.split([';', '|', '&', '\n']).any(|segment| {
                let mut words = segment
                    .split_whitespace()
                    .map(|word| word.trim_matches(['\'', '"']));
                let mut executable = words.next();
                if matches!(executable, Some("bash" | "sh" | "/bin/bash" | "/bin/sh")) {
                    executable = words.find(|word| !word.starts_with('-'));
                }
                matches!(
                    executable,
                    Some(
                        ".factory/validate.sh"
                            | "./.factory/validate.sh"
                            | ".factory/release.sh"
                            | "./.factory/release.sh"
                    )
                )
            })
        })
}

pub(crate) fn archived_tool(entry: &ArchivedMessage, index: usize) -> Option<&Value> {
    match parts(&entry.message).into_iter().nth(index)? {
        Part::Tool(tool) => Some(tool),
        _ => None,
    }
}

/// Preserve native conversation order and anchored questions; only Factory steps use clocks.

pub(crate) fn interleave_factory_steps(
    rows: Vec<TranscriptRow>,
    mut steps: Vec<crate::project_merger_view::TimelineStep>,
) -> Vec<TranscriptRow> {
    steps.sort_by_cached_key(|step| (step.order(), step.key()));
    let mut steps = steps.into_iter().peekable();
    let mut merged = Vec::with_capacity(rows.len() + steps.len());
    for row in rows {
        if let TranscriptRow::Message(_, message) = &row {
            let time = automation_message_time(message);
            while steps.peek().is_some_and(|step| step.order().0 < time) {
                merged.push(TranscriptRow::Factory(steps.next().unwrap()));
            }
        }
        merged.push(row);
    }
    merged.extend(steps.map(TranscriptRow::Factory));
    merged
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/conversation/support/transcript_rows.rs"
));

pub(crate) fn transcript_rows_with_history(
    entries: Vec<(CommandId, Arc<ArchivedMessage>)>,
    snapshot: Option<&factory_protocol::Snapshot>,
    root: CommandId,
    selected: Option<CommandId>,
    history: &BTreeMap<QuestionId, Question>,
) -> Vec<TranscriptRow> {
    transcript_rows_for_sources(entries, snapshot, root, selected, history, None)
}

pub(crate) fn transcript_rows_for_sources(
    entries: Vec<(CommandId, Arc<ArchivedMessage>)>,
    snapshot: Option<&factory_protocol::Snapshot>,
    root: CommandId,
    selected: Option<CommandId>,
    history: &BTreeMap<QuestionId, Question>,
    sources: Option<&std::collections::BTreeSet<CommandId>>,
) -> Vec<TranscriptRow> {
    // A compact live snapshot intentionally omits answered questions. It is not
    // a replacement for the selected session's already loaded history.
    let mut retained = history.clone();
    if let Some(snapshot) = snapshot {
        for question in &snapshot.questions {
            if retained.get(&question.id).is_some_and(|old| {
                old.update_seq.0 > question.update_seq.0
                    || old.update_seq == question.update_seq
                        && !crate::model::question_metadata_only(old)
                        && crate::model::question_metadata_only(question)
            }) {
                continue;
            }
            let mut question = question.clone();
            question.observed_unix_ms = question
                .observed_unix_ms
                .or_else(|| retained.get(&question.id)?.observed_unix_ms);
            retained.insert(question.id, question);
        }
    }
    let mut questions = snapshot
        .map(|s| {
            retained
                .values()
                .filter(|q| {
                    if let Some(sources) = sources {
                        return sources.contains(&q.command_id);
                    }
                    q.session_id == agent_session_id(root)
                        && selected.is_none_or(|id| q.command_id == id)
                        && s.commands
                            .iter()
                            .any(|c| c.id == q.command_id && c.session_root() == root)
                })
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    questions.sort_by_key(|q| q.observed_unix_ms.unwrap_or(u64::MAX));
    let last_entries: std::collections::BTreeMap<_, _> = entries
        .iter()
        .enumerate()
        .filter(|(_, (_, entry))| entry.message["type"] != PUBLICATION_ARCHIVE_TYPE)
        .map(|(index, (command, _))| (*command, index))
        .collect();
    let mut anchors: BTreeMap<_, _> = questions
        .iter()
        .filter_map(|q| {
            let payload = &q.external.payload;
            let source = &payload["source"];
            let tool = &payload["metadata"]["tool"];
            let message_ids = [
                source.get("messageID").filter(|_| source["type"] == "tool"),
                tool.get("messageID"),
            ];
            let call_ids = [
                source.get("id").filter(|_| source["type"] == "tool"),
                tool.get("id"),
            ];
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
                    if matches_native_id(&tool["id"], &call_ids)
                        || matches_native_id(&tool["callID"], &call_ids)
                        || !id.is_empty()
                            && (tool["id"] == id
                                || tool["callID"] == id
                                || tool_input(tool)["id"] == id
                                || tool["state"]["metadata"]["formID"] == id)
                    {
                        return Some((q.id, (index, Some(native_question_output(tool)))));
                    }
                    if q.external.kind == QuestionKind::Form && !search_provider_form(q) {
                        let prompts = tool_input(tool);
                        let candidate = (index, Some(native_question_output(tool)));
                        if matching_question_prompts(payload, prompts) {
                            if source_message {
                                return Some((q.id, candidate));
                            }
                            unique_anchor(&mut by_prompt, candidate);
                        } else if tool_name(tool) == "question"
                            && matching_question_header(payload, prompts)
                        {
                            unique_anchor(&mut by_header, candidate);
                        }
                    }
                }
            }
            // The native provider-selection form has no message/call ID. Its
            // explicit kind identifies the search it gates, not a trailing reply.
            // Only use this fallback when there is exactly one matching source.
            let provider_anchor = if search_provider_form(q) {
                let mut candidates =
                    entries.iter().enumerate().filter(|(_, (command, entry))| {
                        *command==q.command_id && parts(&entry.message).iter().any(|part|
                    matches!(part,Part::Tool(tool) if tool_name(tool)=="websearch"))
                    });
                let first = candidates.next().map(|(index, _)| index);
                if candidates.next().is_none() {
                    first
                } else {
                    None
                }
            } else {
                None
            };
            let matched = by_prompt.flatten().or_else(|| {
                if by_prompt.is_none() {
                    by_header.flatten()
                } else {
                    None
                }
            });
            by_message
                .map(|index| {
                    matched
                        .filter(|(i, _)| *i == index)
                        .unwrap_or((index, None))
                })
                .or(matched)
                .or(provider_anchor.map(|index| (index, None)))
                .map(|anchor| (q.id, anchor))
        })
        .collect();
    // Archive ownership can change when a continuation contains old messages.
    // Anchor the receipt to its native turn, never to the archive's moving end.
    for q in questions.iter().filter(|q| q.is_factory_handoff()) {
        if let Some(&(start, _)) = anchors.get(&q.id) {
            let owner = entries[start].0;
            let end = entries
                .iter()
                .enumerate()
                .skip(start + 1)
                .take_while(|(_, (command, entry))| {
                    *command == owner
                        && entry.message["type"] != "user"
                        && entry.message["type"] != PUBLICATION_ARCHIVE_TYPE
                })
                .map(|(index, _)| index)
                .last()
                .unwrap_or(start);
            anchors.insert(q.id, (end, None));
        } else if let Some(index) = last_entries.get(&q.command_id) {
            anchors.insert(q.id, (*index, None));
        }
    }
    questions.retain(|question| {
        question.is_factory_handoff()
            || !(question.state == QuestionState::Answered
                && anchors
                    .get(&question.id)
                    .is_some_and(|(_, answered)| *answered == Some(true)))
    });
    // Forms are fetched separately from native messages. If no source is in
    // the loaded archive, place the receipt before the first later message;
    // never use these clocks to change the order of native messages.
    let before_receipt: BTreeMap<_, _> = questions
        .iter()
        .filter(|q| !q.is_factory_handoff() && !anchors.contains_key(&q.id))
        .filter_map(|q| {
            let observed = q.observed_unix_ms?;
            let index = entries.iter().position(|(_, entry)| {
                entry.message["time"]["created"]
                    .as_u64()
                    .is_some_and(|created| created > observed)
            })?;
            Some((q.id, index))
        })
        .collect();
    // The complete native question/result is already rendered at its source
    // position. Factory details only fill a gap, never duplicate that exchange.
    let mut rows = Vec::new();
    for (index, (command, entry)) in entries.iter().enumerate() {
        let (before, remaining): (Vec<_>, Vec<_>) = questions.into_iter().partition(|q| {
            before_receipt.get(&q.id) == Some(&index)
                || search_provider_form(q)
                    && anchors
                        .get(&q.id)
                        .is_some_and(|(anchor, _)| *anchor == index)
        });
        rows.extend(before.into_iter().map(TranscriptRow::Question));
        questions = remaining;
        rows.push(TranscriptRow::Message(*command, entry.clone()));
        let last = last_entries.get(command) == Some(&index);
        let mut remaining = Vec::new();
        for q in questions {
            if !before_receipt.contains_key(&q.id)
                && anchors
                    .get(&q.id)
                    .map_or(q.command_id == *command && last, |(anchor, _)| {
                        *anchor == index
                    })
            {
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

pub(super) fn matches_native_id(value: &Value, ids: &[Option<&Value>]) -> bool {
    value.as_str().is_some_and(|id| {
        !id.is_empty()
            && ids
                .iter()
                .flatten()
                .any(|candidate| candidate.as_str() == Some(id))
    })
}

pub(super) fn unique_anchor<T: Copy>(slot: &mut Option<Option<T>>, candidate: T) {
    *slot = Some(if slot.is_none() {
        Some(candidate)
    } else {
        None
    });
}

pub(super) fn native_question_output(tool: &Value) -> bool {
    matches!(tool_name(tool), "question" | "form" | "permission")
        && matches!(tool_status(tool), "completed" | "success")
        && !tool_output(tool).is_empty()
}

pub(super) fn matching_question_prompts(form: &Value, input: &Value) -> bool {
    let fields = form["fields"]
        .as_array()
        .or_else(|| form["questions"].as_array());
    let Some((fields, prompts)) = fields.zip(input["questions"].as_array()) else {
        return false;
    };
    !fields.is_empty()
        && fields.len() == prompts.len()
        && fields.iter().zip(prompts).all(|(field, prompt)| {
            field["description"]
                .as_str()
                .or_else(|| field["question"].as_str())
                .filter(|text| !text.trim().is_empty())
                .is_some_and(|text| prompt["question"].as_str() == Some(text))
        })
}

pub(super) fn search_provider_form(q: &Question) -> bool {
    q.external.kind == QuestionKind::Form
        && q.external.payload["metadata"]["kind"] == "websearch.provider"
}

pub(super) fn matching_question_header(form: &Value, input: &Value) -> bool {
    input["questions"].as_array().is_some_and(|items| {
        items.iter().any(|item| {
            let Some(header) = item["header"].as_str().filter(|title| {
                !title.trim().is_empty() && !crate::model::generic_question_title(title)
            }) else {
                return false;
            };
            form["title"] == header
                || form["fields"]
                    .as_array()
                    .is_some_and(|fields| fields.iter().any(|field| field["title"] == header))
        })
    })
}
