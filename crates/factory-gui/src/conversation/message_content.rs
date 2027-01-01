use super::*;

pub(super) fn message_content(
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
    if subagent_results::result(value).is_some() {
        let mut response = ui
            .scope(|ui| {
                transcript_style(ui);
                subagent_results::render(ui, app, value);
                if versions {
                    revision_label(ui, entry);
                }
            })
            .response;
        if subagent_results::take_resized(ui) {
            response.mark_changed();
        }
        return response;
    }
    if empty_user(value)
        && value.as_object().is_some_and(|object| {
            object.keys().all(|key| {
                matches!(
                    key.as_str(),
                    "id" | "type" | "role" | "time" | "text" | "content" | "parts" | "error"
                )
            })
        })
    {
        return ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover());
    }
    let role = value["type"]
        .as_str()
        .or(value["role"].as_str())
        .unwrap_or("unknown");
    let user = role == "user";
    let content = parts(value);
    let chat = (!preview && !versions)
        .then(|| {
            let index = app.active_tab.checked_sub(1)?;
            let tab = app.tabs.get(index)?;
            if !tab.archives.contains_key(&command) {
                return None;
            }
            Some((index, app.snapshot.clone()?, tab.direct_id?))
        })
        .flatten();
    let direct = chat
        .as_ref()
        .and_then(|(_, snapshot, id)| snapshot.directs.iter().find(|d| d.id == *id));
    let reply = if user {
        Default::default()
    } else {
        reply_actions(command, entry, &content)
    };
    let direct_suggestion = direct.and_then(|direct| {
        let action = reply.footer?;
        let message = crate::directs::answer_id(command, entry);
        if action.0 == crate::directs::Action::FollowUp {
            return (crate::directs::accepts_actions(direct)
                || direct.follow_ups.contains_key(&message))
            .then_some((direct, action, message));
        }
        let index = chat.as_ref()?.0;
        let tab = &app.tabs[index];
        if app.tab_prompt_pending(index) {
            return None;
        }
        let messages = ordered_messages(
            tab.archives
                .iter()
                .flat_map(|(id, entries)| entries.iter().map(move |entry| (*id, entry.clone()))),
            false,
            Some(&tab.message_positions),
        );
        if latest_action_message(messages.iter().map(|(_, entry)| &entry.message)).is_none_or(
            |latest| {
                latest["id"]
                    .as_str()
                    .filter(|id| !id.is_empty())
                    .map_or(latest != value, |id| value["id"] != id)
            },
        ) {
            return None;
        }
        // The latest completed native answer is authoritative. Snapshot/result
        // processing can still report "working" after this answer is available.
        if !crate::directs::accepts_actions(direct) || direct.queue_wait.is_some() {
            return None;
        }
        Some((direct, action, message))
    });
    let can_show_decision = !versions
        && role == "assistant"
        && value["error"].is_null()
        && value["finish"]
            .as_str()
            .is_none_or(|finish| finish == "stop");
    let mut snapshot = if user || can_show_decision {
        app.snapshot.clone()
    } else {
        None
    };
    if let Some(snapshot) = &mut snapshot {
        let snapshot = std::sync::Arc::make_mut(snapshot);
        for detail in app
            .tabs
            .iter()
            .flat_map(|tab| tab.execution_details.values())
        {
            if let Some(command) = snapshot.commands.iter_mut().find(|c| c.id == detail.id) {
                *command = detail.clone();
            }
        }
    }
    let owner = snapshot.as_ref().and_then(|s| {
        let archive = s.commands.iter().find(|c| c.id == command)?;
        s.commands.iter().find(|c| {
            c.session_root() == archive.session_root()
                && value["id"].as_str() == Some(agent_message_id(c.id).as_str())
        })
    });
    let agent_spec = owner
        .or_else(|| {
            snapshot
                .as_ref()
                .and_then(|s| s.commands.iter().find(|c| c.id == command))
        })
        .and_then(|c| c.agent_spec.as_ref());
    let feedback = direct.and_then(|chat| {
        let key = format!("factory-result:{}", value["id"].as_str()?);
        user.then(|| chat.follow_ups.get(&key))
            .flatten()
            .map(|intent| (chat.project_id, intent))
    });
    let factory_prompt = feedback.is_some()
        || user
            && owner.is_some_and(|c| {
                c.agent_spec.as_ref().is_some_and(|spec| {
                    let user_input = if !spec.files.is_empty() || !spec.images.is_empty() {
                        Some(true)
                    } else {
                        // Compact Merger entries omit nonempty user text; only a full
                        // execution can treat an absent original as no user input.
                        spec.user_prompt
                            .as_ref()
                            .map(|text| !text.is_empty())
                            .or_else(|| {
                                (spec.role == MERGER_ROLE
                                    && app
                                        .tabs
                                        .iter()
                                        .any(|tab| tab.execution_details.contains_key(&c.id)))
                                .then_some(false)
                            })
                    };
                    is_factory_generated_prompt(&spec.role, spec.manual_turn, user_input)
                })
            });
    let review_reply = can_show_decision && agent_spec.is_some_and(|spec| spec.role == "reviewer");
    let orchestrator_reply = can_show_decision
        && agent_spec.is_some_and(|spec| {
            !spec.manual_turn
                && matches!(
                    spec.role.as_str(),
                    "orchestrator" | "orchestrator-question" | "orchestrator-memory"
                )
        });
    let width = ui.available_width();
    if role == PUBLICATION_ARCHIVE_TYPE {
        return publication_notice(ui, app, command, value);
    }
    if role == "idle" {
        return egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(LOG_INSET, 0))
            .show(ui, |ui| {
                if versions || !native_blocks::idle(ui, value) {
                    json_read(ui, value);
                }
            })
            .response;
    }
    if role == "compaction" {
        return ui
            .scope(|ui| {
                transcript_style(ui);
                compaction(ui, app, value);
                if versions {
                    revision_label(ui, entry);
                }
            })
            .response;
    }
    // Reserve the background layer before text; paint background and marker
    // from the very same rect afterwards, with no differing frame margins.
    let background = user.then(|| ui.painter().add(egui::epaint::Shape::Noop));
    let inset = if user { LOG_INSET } else { 0 };
    let frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(inset, 0));
    let mut target = None;
    let mut local = |link: &str, action| target = Some((link.to_owned(), action));
    let mut resized = false;
    let mut response = frame
        .show(ui, |ui| {
            ui.set_min_width((width - 2.0 * inset as f32).max(1.0));
            transcript_style(ui);
            if user {
                let height = line_height(ui);
                ui.add_space(height);
            }
            if let Some((project, intent)) = feedback {
                crate::directs::intent_link(ui, app, project, intent);
            } else if factory_prompt {
                let text = content
                    .iter()
                    .find_map(|part| match part {
                        Part::Text(text) => Some(*text),
                        _ => None,
                    })
                    .or_else(|| value["text"].as_str())
                    .unwrap_or("");
                if !agent_spec
                    .is_some_and(|spec| factory_prompt::Rework::envelope(text, spec).is_some())
                {
                    ui.label(
                        RichText::new(factory_prompt::purpose(
                            agent_spec.map_or("", |spec| spec.role.as_str()),
                            text,
                        ))
                        .monospace()
                        .color(PETROL),
                    );
                }
            }
            if user {
                if let Some(text) = value["text"].as_str() {
                    resized |= native_blocks::prompt(
                        ui,
                        &mut app.markdown_cache,
                        text,
                        agent_spec,
                        owner.is_some(),
                        &mut local,
                    );
                }
            }
            let log_inset = if user { 0 } else { LOG_INSET };
            let retry = (role == "assistant")
                .then(|| native_blocks::retry_info(value))
                .flatten();
            let turn_error = &value["_factory_turn_marker"]["error"];
            let literal_fallback = content.is_empty()
                && value["error"].is_null()
                && turn_error.is_null()
                && !has_archive_inline_files(value)
                && value[ARCHIVE_FILES_KEY]
                    .as_array()
                    .is_none_or(Vec::is_empty);
            if literal_fallback && retry.is_none() {
                log_line(ui, log_inset, |ui| {
                    if let Some(change) = (!versions)
                        .then(|| {
                            native_blocks::model_switch(
                                value,
                                app.models
                                    .factory
                                    .value
                                    .as_ref()
                                    .map_or(&[], |settings| settings.accesses.as_slice()),
                            )
                        })
                        .flatten()
                    {
                        ui.colored_label(MUTED, crate::tr!("Modell gewechselt · {}", change));
                    } else if let Some(model) = (!versions)
                        .then(|| native_blocks::empty_assistant_model(value))
                        .flatten()
                    {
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
                            resized |= native_blocks::prompt(
                                ui,
                                &mut app.markdown_cache,
                                text,
                                agent_spec,
                                owner.is_some(),
                                &mut local,
                            );
                        } else if let Some((first, decision)) = &decision {
                            if index == *first {
                                log_line(ui, LOG_INSET, |ui| {
                                    show_reviewer_decision(ui, decision);
                                    if matches!(decision, ReviewerDecision::Rework { .. }) {
                                        resized |= native_blocks::factory_details(
                                            ui,
                                            crate::tr!("Unveränderte Reviewer-Antwort"),
                                            &previews::reviewer_text(&content).unwrap().1,
                                            "",
                                        );
                                    }
                                });
                            }
                        } else {
                            log_line(ui, LOG_INSET, |ui| {
                                if orchestrator_reply
                                    && orchestrator_title::render(
                                        ui,
                                        app,
                                        text,
                                        agent_spec.map_or("", |spec| spec.prompt.as_str()),
                                    )
                                {
                                    return;
                                }
                                if orchestrator_reply && is_json_document(text) {
                                    // Render the original bytes, including key order and escapes.
                                    code_block(ui, text, Some("json"));
                                } else {
                                    // Strip the action independently of availability. Otherwise
                                    // archived/obsolete actions become external Markdown links.
                                    let Some((blocks, rest)) = reply.blocks.get(&index) else {
                                        render_markdown_links(
                                            ui,
                                            &mut app.markdown_cache,
                                            text,
                                            true,
                                            &mut local,
                                        );
                                        return;
                                    };
                                    for &(offer, body) in blocks {
                                        render_markdown_links(
                                            ui,
                                            &mut app.markdown_cache,
                                            body,
                                            true,
                                            &mut local,
                                        );
                                        if matches!(
                                            reply.footer,
                                            Some((crate::directs::Action::FollowUp, _))
                                        ) {
                                            continue;
                                        }
                                        let (Some(chat), Some((key, brief))) =
                                            (direct, offer.and_then(|i| reply.offers.get(i)))
                                        else {
                                            continue;
                                        };
                                        if crate::directs::accepts_actions(chat)
                                            || chat.follow_ups.contains_key(key)
                                        {
                                            ui.push_id(key, |ui| {
                                                crate::directs::action_link(
                                                    ui,
                                                    app,
                                                    chat,
                                                    key,
                                                    crate::directs::Action::FollowUp,
                                                    brief,
                                                )
                                            });
                                        }
                                    }
                                    if !rest.trim().is_empty() {
                                        render_markdown_links(
                                            ui,
                                            &mut app.markdown_cache,
                                            rest,
                                            true,
                                            &mut local,
                                        );
                                    }
                                }
                            });
                        }
                    }
                    Part::Text(_) => {}
                    Part::Reasoning(text) => log_line(ui, log_inset, |ui| {
                        egui::CollapsingHeader::new(
                            RichText::new(crate::tr!("Überlegungen")).color(MUTED),
                        )
                        .show(ui, |ui| markdown(ui, app, text));
                    }),
                    Part::EncryptedReasoning => {}
                    Part::Tool(tool) => render_tool_row_active(
                        ui,
                        tool,
                        Some(ToolSelection::new(
                            command,
                            entry,
                            Some(index),
                            tool,
                            versions,
                        )),
                        TOOL_BACKGROUND,
                        tool_running(tool)
                            && !activity_turn_complete(value)
                            && !app.snapshot.as_ref().is_some_and(|snapshot| {
                                snapshot
                                    .commands
                                    .iter()
                                    .any(|run| run.id == command && agent_execution_finished(run))
                            }),
                    ),
                    Part::Other(other) => log_line(ui, log_inset, |ui| {
                        if other["type"] == "file" {
                            ui.colored_label(
                                MUTED,
                                crate::tr!(
                                    "Anhang: {}",
                                    other["name"].as_str().unwrap_or(crate::tr!("Datei"))
                                ),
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
                if !turn_error.is_null() && value["error"] != *turn_error {
                    native_blocks::failure(
                        ui,
                        turn_error,
                        "turn-error",
                        crate::tr!("Turn fehlgeschlagen"),
                    );
                }
                if let Some(error) = value.get("error").filter(|v| !v.is_null()) {
                    native_blocks::failure(
                        ui,
                        error,
                        "model-error",
                        crate::tr!("Modellanfrage fehlgeschlagen"),
                    );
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
                            ui.horizontal(|ui| {
                                native_blocks::turn_icon(ui, &value["_factory_turn_marker"]);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&footer).monospace().color(MUTED),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(footer);
                            });
                        });
                    }
                    if let Some((direct, (action, brief), message)) = &direct_suggestion {
                        let height = line_height(ui);
                        ui.add_space(height);
                        log_line(ui, LOG_INSET, |ui| {
                            crate::directs::action_link(ui, app, direct, message, *action, brief)
                        });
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
    if let Some((target, action)) = target {
        attachments::file_action(ui.ctx(), app, command, target, action);
    }
    if let Some(background) = background {
        let (fill, marker) = if factory_prompt {
            (FACTORY_BACKGROUND, PETROL)
        } else {
            (USER_BACKGROUND, BLUE)
        };
        paint_marked_background(
            ui,
            background,
            response.rect,
            fill,
            marker,
            USER_MARKER_WIDTH,
        );
        let texts = || {
            content.iter().filter_map(|part| match part {
                Part::Text(text) => Some(*text),
                _ => None,
            })
        };
        if texts().next().is_some() {
            copy_block(ui, &response, || texts().collect::<Vec<_>>().join("\n"));
        }
    }
    resized |= subagent_results::take_resized(ui);
    if resized {
        response.mark_changed();
    }
    response
}

pub(super) fn revision_label(ui: &mut egui::Ui, entry: &ArchivedMessage) {
    ui.label(
        RichText::new(format!(
            "Revision {} · {}",
            entry.sample_revision,
            timestamp(entry.captured_unix_ms)
        ))
        .small()
        .color(MUTED),
    );
}

pub(super) fn compaction(ui: &mut egui::Ui, app: &mut App, value: &Value) {
    let summary = value["summary"].as_str();
    let error = &value["error"];
    let (label, color) = match value["status"].as_str() {
        Some("running") if summary.is_some() => (crate::tr!("Kontext wird komprimiert …"), MUTED),
        Some("completed") if summary.is_some() => (crate::tr!("Kontext komprimiert"), MUTED),
        Some("failed") if !error.is_null() => {
            (crate::tr!("Kontextkomprimierung fehlgeschlagen"), RED)
        }
        _ => return json_read(ui, value),
    };
    let reason = match value["reason"].as_str() {
        Some("auto") => crate::tr!("automatisch"),
        Some("manual") => crate::tr!("manuell"),
        _ => return json_read(ui, value),
    };
    ui.label(
        RichText::new(format!("{label} · {reason}"))
            .monospace()
            .color(color),
    );
    if let Some(summary) = summary.filter(|text| !text.trim().is_empty()) {
        markdown(ui, app, summary);
    }
    if !error.is_null() {
        if let Some(detail) = error["message"]
            .as_str()
            .or_else(|| error.as_str())
            .filter(|text| !text.trim().is_empty())
        {
            read_text(ui, detail, true);
        } else {
            json_read(ui, error);
        }
    }
}

pub(super) fn design_error_line(error: &Value) -> String {
    if error_message(error) == "Factory model access not ready" {
        return crate::tr!("Der Modellzugang ist nicht bereit. Factory versucht die Anmeldung zu erneuern. Falls das fehlschlägt, in Settings → Provider erneut anmelden und danach die Session fortsetzen.").into();
    }
    if error_message(error).contains("HTTP 404: 404 page not found") {
        return crate::tr!("Die Modellverbindung wurde unterbrochen, zum Beispiel durch einen Factory-Rollout. Sobald die Verbindung wieder verfügbar ist, kann dieselbe Session fortgesetzt werden. Falls sie nicht automatisch weiterläuft, unten „continue“ senden.").into();
    }
    crate::tr!(
        "Fehler: {}",
        crate::design::elide_first_line(error_message(error), 240)
    )
}

pub(super) fn publication_notice(
    ui: &mut egui::Ui,
    app: &App,
    command: CommandId,
    value: &Value,
) -> egui::Response {
    let width = ui.available_width();
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(22, 0))
        .show(ui, |ui| {
            ui.set_min_width((width - 44.0).max(1.0));
            if value["id"] != format!("factory_publication_{command}") {
                return;
            }
            let Ok(notice) =
                serde_json::from_value::<PublicationNotice>(value["publication"].clone())
            else {
                return;
            };
            let merger = app
                .snapshot
                .as_ref()
                .filter(|_| matches!(notice.outcome, PublicationOutcome::NotPublished))
                .and_then(|s| {
                    s.commands.iter().rev().find(|c| {
                        c.id != command
                            && c.agent_spec
                                .as_ref()
                                .is_some_and(|spec| spec.role == MERGER_ROLE)
                            && crate::model::publication_session_source(s, c)
                                .is_some_and(|source| source.id == command)
                    })
                });
            let merge = merger.filter(|c| retired_worktree_after_publication(c));
            let (label, color, icon): (String, _, _) = match (notice.outcome, merge) {
                (_, Some(merge)) => {
                    let label = merge.workspace_spec.as_ref().map_or_else(
                        || crate::tr!("In den Zielbranch gemergt").to_owned(),
                        |workspace| {
                            crate::tr!("In `{branch}` gemergt", branch = workspace.base_branch)
                        },
                    );
                    (label, GREEN, egui_phosphor::regular::CHECK_CIRCLE)
                }
                (PublicationOutcome::Local, _) => (
                    crate::tr!("In den Projektordner übernommen").into(),
                    GREEN,
                    egui_phosphor::regular::CHECK_CIRCLE,
                ),
                (PublicationOutcome::Managed, _) => (
                    crate::tr!("Auf dem Factory-Basisbranch veröffentlicht").into(),
                    GREEN,
                    egui_phosphor::regular::CHECK_CIRCLE,
                ),
                (PublicationOutcome::Blocked, _) => (
                    crate::tr!("Übernahme blockiert · Details im Log").into(),
                    AMBER,
                    egui_phosphor::regular::WARNING_CIRCLE,
                ),
                (PublicationOutcome::NotPublished, _) => {
                    let Some(snapshot) = app.snapshot.as_deref() else {
                        return;
                    };
                    let Some(source) = snapshot.commands.iter().find(|c| c.id == command) else {
                        return;
                    };
                    let report = match &source.result {
                        Some(CommandOutput::Agent { agent }) => agent.summary.as_str(),
                        _ => "",
                    };
                    let reason = if let Some(merger) = merger.filter(|c| {
                        c.state == CommandState::Failed || command_publication_blocked(c)
                    }) {
                        let Some(CommandOutput::Agent { agent }) = &merger.result else {
                            return;
                        };
                        let Some(reason) = agent
                            .summary
                            .lines()
                            .map(str::trim)
                            .find(|line| !line.is_empty() && !line.starts_with("[yoloforge:"))
                        else {
                            return;
                        };
                        publication_error(
                            ui,
                            crate::tr!("Merge fehlgeschlagen: {reason}", reason = reason),
                            RED,
                        );
                        return;
                    } else if report
                        .lines()
                        .take(2)
                        .any(|line| line == NO_GIT_CHANGES_MARKER)
                    {
                        crate::tr!("Keine Codeänderungen zu mergen")
                    } else if merger.is_some_and(|c| c.state == CommandState::Accepted) {
                        crate::tr!("Merger arbeitet")
                    } else if merger.is_some_and(|c| c.state == CommandState::Pending) {
                        crate::tr!("Merger steht in der Warteschlange")
                    } else if snapshot.tickets.iter().any(|t| {
                        t.execution_command == Some(command)
                            && t.status.lifecycle() == TicketState::Validating
                    }) {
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
        })
        .response
}

pub(super) fn publication_error(ui: &mut egui::Ui, label: String, color: Color32) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(egui_phosphor::regular::WARNING_CIRCLE)
                .size(15.0)
                .color(color),
        );
        ui.add(egui::Label::new(RichText::new(label).monospace().color(color)).wrap());
    });
}

/// Harness results arrive as synthetic text, not as native OpenCode tool parts.

pub(super) fn background_shell_result(value: &Value) -> Option<(&str, &str)> {
    let [Part::Text(text)] = parts(value)[..] else {
        return None;
    };
    let mut rest = text.trim().strip_prefix("<background-result ")?;
    let mut kind = None;
    let mut command = None;
    loop {
        rest = rest.trim_start();
        if let Some(body) = rest.strip_prefix('>') {
            let output = body.strip_suffix("</background-result>")?;
            return Some((
                command.filter(|_| kind == Some("shell"))?,
                output.trim_matches(['\r', '\n']),
            ));
        }
        let (name, attr) = rest.split_once('=')?;
        let name = name.trim_end();
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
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
