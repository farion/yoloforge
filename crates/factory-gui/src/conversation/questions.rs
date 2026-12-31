use super::*;

pub fn question(ui: &mut egui::Ui, question: &Question, app: Option<&mut App>) {
    question_with_composer(ui, question, app, None);
}

pub(super) fn payload_fields(
    text: &mut String,
    label: &str,
    value: &Value,
    depth: usize,
    decode_body: bool,
) {
    if decode_body && matches!(label, "body" | "responseBody") {
        if let Some(body) = value
            .as_str()
            .and_then(|body| serde_json::from_str::<Value>(body).ok())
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
                payload_fields(
                    text,
                    &(index + 1).to_string(),
                    value,
                    depth + 1,
                    decode_body,
                );
            }
        }
        Value::String(value) => {
            let _ = write!(text, ": {value}");
        }
        Value::Object(_) | Value::Array(_) => text.push_str(": —"),
        _ => {
            let _ = write!(text, ": {value}");
        }
    }
}

pub(crate) fn question_with_composer(
    ui: &mut egui::Ui,
    question: &Question,
    app: Option<&mut App>,
    composer: Option<(CommandId, Option<&'static str>)>,
) {
    if crate::model::question_metadata_only(question) {
        if let Some(app) = app {
            let cached = app
                .tabs
                .iter()
                .find_map(|tab| tab.question_details.get(&question.id))
                .filter(|q| q.update_seq == question.update_seq && q.state == question.state)
                .cloned();
            if let Some(full) = cached {
                question_with_composer(ui, &full, Some(app), composer);
                return;
            }
            app.load_question_details(question, false);
            let failed = app.tabs.iter().any(|tab| {
                tab.question_details_failed
                    && app.snapshot.as_ref().is_some_and(|s| {
                        s.commands
                            .iter()
                            .any(|c| c.id == question.command_id && c.session_root() == tab.root)
                    })
            });
            if failed {
                if ui.button(crate::tr!("Erneut versuchen")).clicked() {
                    app.load_question_details(question, true);
                }
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::tr!("Frage wird geladen …"));
                });
            }
        } else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::tr!("Frage wird geladen …"));
            });
        }
        return;
    }
    if question.is_factory_handoff() {
        transcript_style(ui);
        let snapshot = app.as_ref().and_then(|app| app.snapshot.as_ref());
        let command = snapshot.and_then(|snapshot| {
            snapshot
                .commands
                .iter()
                .find(|c| c.id == question.command_id)
        });
        // A successful turn alone does not mean the scheduler handed it on:
        // snapshot recovery can still be running. Use the actual successor.
        let transferred = snapshot.is_some_and(|snapshot| {
            snapshot.commands.iter().any(|next| {
                next.agent_spec.as_ref().is_some_and(|spec| {
                    spec.role == "reviewer" && spec.review_source == Some(question.command_id)
                })
            })
        });
        let status = crate::model::factory_handoff_receipt(question, command, transferred);
        let completed = transferred && command.is_some_and(|c| c.state == CommandState::Succeeded);
        let active = command
            .is_none_or(|c| matches!(c.state, CommandState::Pending | CommandState::Accepted))
            && matches!(
                question.state,
                QuestionState::Pending | QuestionState::AnswerQueued | QuestionState::Rejected
            )
            && !question
                .answer
                .as_ref()
                .is_some_and(|answer| answer["decision"] == "reject");
        let width = ui.available_width();
        let background = ui.painter().add(egui::Shape::Noop);
        let block = transcript_text(ui, |ui| {
            ui.set_min_width((width - TRANSCRIPT_TEXT_INSET.sum().x).max(1.0));
            let line = line_height(ui);
            ui.add_space(line);
            activity_prefix(ui, active, |ui| {
                ui.add(
                    egui::Label::new(RichText::new(&status).monospace().strong().color(PETROL))
                        .wrap(),
                );
            });
            if !completed && !question.orchestration_note.is_empty() {
                read_text(ui, &question.orchestration_note, true);
            }
            ui.add_space(line);
        })
        .response;
        paint_factory_background(ui, background, block.rect, true);
        copy_block(ui, &block, || {
            [
                status.as_str(),
                if completed {
                    ""
                } else {
                    &question.orchestration_note
                },
            ]
            .into_iter()
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
        });
        return;
    }
    let editing = app.is_some() && crate::model::needs_answer(question);
    let background = (!editing).then(|| ui.painter().add(egui::Shape::Noop));
    let width = ui.available_width();
    let margin = egui::Margin {
        top: if editing {
            design::QUESTION_START_PADDING
        } else {
            0
        },
        ..egui::Margin::symmetric(22, 0)
    };
    let response = egui::Frame::new()
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_min_width((width - 44.0).max(1.0));
            transcript_style(ui);
            let line = line_height(ui);
            if !editing {
                ui.visuals_mut().override_text_color = Some(MUTED);
                ui.add_space(line);
            }
            let payload = &question.external.payload;
            let permission = question.external.kind == QuestionKind::Permission;
            let title = payload["title"].as_str().filter(|title| {
                !title.trim().is_empty() && !crate::model::generic_question_title(title)
            });
            let description =
                crate::model::question_description(payload).filter(|text| Some(*text) != title);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
                let (icon, label) = if permission {
                    (
                        egui_phosphor::regular::SHIELD_CHECK,
                        crate::tr!("Berechtigung"),
                    )
                } else {
                    (
                        egui_phosphor::regular::CHAT_CIRCLE_TEXT,
                        crate::tr!("Frage"),
                    )
                };
                if editing {
                    ui.label(RichText::new(icon).size(15.0).color(MUTED));
                }
                ui.label(RichText::new(label).monospace().color(MUTED));
                // The history reflects what was saved, not an active delivery warning.
                let status = match question.state {
                    QuestionState::Unknown if crate::model::has_saved_answer(question) => {
                        crate::tr!("Antwort gespeichert")
                    }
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
                let text = if editing {
                    text.strong()
                } else {
                    text.color(MUTED)
                };
                ui.add(egui::Label::new(text).wrap().selectable(true));
                if editing && description.is_some() {
                    ui.add_space(design::QUESTION_HEADING_GAP);
                }
            }
            if let Some(description) = description {
                ui.push_id("question-description", |ui| {
                    read_text(ui, description, true)
                });
            }
            if permission {
                for (key, label) in [
                    ("action", crate::tr!("Aktion")),
                    ("permission", crate::tr!("Berechtigung")),
                    ("resource", crate::tr!("Ziel")),
                    ("resources", crate::tr!("Ziel")),
                    ("patterns", crate::tr!("Geltungsbereich")),
                    ("command", crate::tr!("Befehl")),
                ] {
                    if let Some(value) = payload.get(key).filter(|v| !v.is_null()) {
                        ui.push_id(key, |ui| {
                            read_text(
                                ui,
                                &format!("{label}: {}", crate::dialogs::answer_text(value, None)),
                                true,
                            )
                        });
                    }
                }
                if let Some(command) = payload["metadata"]["command"]
                    .as_str()
                    .filter(|command| payload["command"].as_str() != Some(*command))
                {
                    ui.push_id("metadata-command", |ui| {
                        read_text(
                            ui,
                            &crate::tr!("Befehl: {command}", command = command),
                            true,
                        )
                    });
                }
            }
            if let Some(app) = app.filter(|_| editing) {
                ui.add_space(design::QUESTION_SECTION_GAP);
                if let Some((root, blocked)) =
                    composer.filter(|_| crate::dialogs::session_question_fields(question).is_some())
                {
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
            for (index, field) in fields
                .iter()
                .filter(|field| field["hidden"] != true)
                .enumerate()
            {
                ui.push_id(("question-field", index), |ui| {
                    let label = field["title"]
                        .as_str()
                        .filter(|text| !text.trim().is_empty() && Some(*text) != title);
                    let detail = field["description"].as_str().filter(|text| {
                        !text.trim().is_empty()
                            && Some(*text) != description
                            && Some(*text) != label
                    });
                    if index > 0
                        || ((title.is_some() || description.is_some())
                            && (label.is_some() || detail.is_some()))
                    {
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
            if let Some((agent, reason)) = crate::model::automatic_answer_details(question) {
                ui.add_space(line);
                read_text(
                    ui,
                    &crate::tr!("Antwort (durch {agent})", agent = agent),
                    true,
                );
                read_text(
                    ui,
                    &crate::tr!("Begründung: {reason}", reason = reason),
                    true,
                );
            }
            ui.add_space(line);
        })
        .response;
    if let Some(background) = background {
        paint_marked_background(
            ui,
            background,
            response.rect,
            QUESTION_BACKGROUND,
            QUESTION_MARKER,
            QUESTION_MARKER_WIDTH,
        );
    }
}

pub(super) fn question_answer(ui: &mut egui::Ui, question: &Question, field: Option<&Value>) {
    ui.push_id("question-answer", |ui| {
        if question.state == QuestionState::Unknown && !crate::model::has_saved_answer(question) {
            read_text(ui, crate::tr!("Keine Antwort gespeichert."), true);
        } else {
            ui.visuals_mut().override_text_color = Some(Color32::WHITE);
            read_text(
                ui,
                &crate::dialogs::question_answer_text(question, field),
                true,
            );
        }
    });
}
