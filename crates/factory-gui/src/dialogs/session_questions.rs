use super::*;

pub(crate) fn session_question_fields(question: &Question) -> Option<&[Value]> {
    if question.external.kind != QuestionKind::Form {
        return None;
    }
    let fields = question.external.payload["fields"].as_array()?;
    (!fields.is_empty()
        && fields.iter().all(|schema| {
            schema["hidden"] != true
                && schema["key"].is_string()
                && schema["when"].as_array().is_none_or(Vec::is_empty)
                && matches!(schema["type"].as_str(), Some("string" | "multiselect"))
        }))
    .then_some(fields)
}

pub(super) fn session_question_tab(root: CommandId, question: &Question) -> egui::Id {
    egui::Id::new(("session-question-tab", root, question.id))
}

pub(super) fn session_field_valid(schema: &Value, value: &Value) -> bool {
    !value.is_null()
        && validate_field(schema, value).is_ok()
        && !value.as_array().is_some_and(Vec::is_empty)
        && !value.as_str().is_some_and(|text| text.trim().is_empty())
}

pub(super) fn session_field_title(schema: &Value) -> &str {
    schema["title"]
        .as_str()
        .or(schema["key"].as_str())
        .unwrap_or(crate::tr!("Frage"))
}

pub(super) fn session_field_preview(schema: &Value, value: &Value) -> String {
    if value.is_null() {
        String::new()
    } else {
        answer_text(value, Some(schema))
    }
}

pub(super) fn session_field_value(entry: &QuestionAnswer, schema: &Value) -> Value {
    let key = schema["key"].as_str().unwrap();
    let value = &entry.values[key];
    if schema["type"] == "multiselect" {
        if let Some(custom) = entry
            .custom_answers
            .get(key)
            .filter(|draft| draft.selected && !draft.text.trim().is_empty())
        {
            let mut selected = value.as_array().cloned().unwrap_or_default();
            let custom = json!(custom.text);
            if !selected.contains(&custom) {
                selected.push(custom);
            }
            return json!(selected);
        }
    }
    value.clone()
}

pub(crate) fn session_question_controls(
    ui: &mut egui::Ui,
    app: &mut App,
    root: CommandId,
    question: &Question,
    blocked: Option<&'static str>,
) {
    let fields = session_question_fields(question).unwrap();
    let mut entry = QuestionAnswer::new(question.clone());
    entry.restore_draft(app);
    let tab_id = session_question_tab(root, question);
    let mut tab = ui
        .data(|d| d.get_temp::<usize>(tab_id))
        .unwrap_or(0)
        .min(fields.len());
    let blocked = blocked.or(design::pending(entry.pending_request(app).is_some()));
    if fields.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            for (index, schema) in fields.iter().enumerate() {
                let value = session_field_value(&entry, schema);
                let status = if session_field_valid(schema, &value) {
                    crate::tr!("Bereit")
                } else if value.is_null() && schema["required"] != true {
                    crate::tr!("Optional")
                } else {
                    crate::tr!("Offen")
                };
                let title = format!("{status} · {}", session_field_title(schema));
                let response = design::tab(ui, &title, tab == index, 180.0, false).0;
                #[cfg(test)]
                ui.data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new(("test-inline-question-tab", question.id, index)),
                        response.rect,
                    )
                });
                if response.clicked() {
                    tab = index;
                    ui.ctx().request_repaint();
                }
            }
            let index = fields.len();
            let response = design::tab(ui, crate::tr!("Übersicht"), tab == index, 180.0, false).0;
            #[cfg(test)]
            ui.data_mut(|d| {
                d.insert_temp(
                    egui::Id::new(("test-inline-question-tab", question.id, index)),
                    response.rect,
                )
            });
            if response.clicked() {
                tab = index;
                ui.ctx().request_repaint();
            }
        });
        ui.data_mut(|d| d.insert_temp(tab_id, tab));
        ui.add_space(design::QUESTION_SECTION_GAP);
    }
    let Some(schema) = fields.get(tab) else {
        for schema in fields {
            let value = session_field_value(&entry, schema);
            let preview = session_field_preview(schema, &value);
            let preview = if !preview.trim().is_empty() {
                &preview
            } else if schema["required"] == true {
                crate::tr!("Antwort fehlt")
            } else {
                crate::tr!("Keine Antwort")
            };
            ui.label(format!("{}: {preview}", session_field_title(schema)));
        }
        return;
    };
    let key = schema["key"].as_str().unwrap();
    let value = entry.values.get_mut(key).unwrap();
    let before = (value.clone(), entry.custom_answers.get(key).cloned());
    design::action_scope(ui, blocked, |ui| {
        question_field_heading(ui, schema);
        ui.push_id(key, |ui| {
            if let Some(options) = single_choice_options(schema) {
                single_choice_radios(
                    ui,
                    options,
                    schema["custom"] == true,
                    value,
                    &mut entry.custom_answers,
                    key,
                );
            } else if schema["type"] == "multiselect" {
                let options = schema["options"].as_array().map_or(&[][..], Vec::as_slice);
                let mut selected = value.as_array().cloned().unwrap_or_default();
                for (i, option) in options.iter().enumerate() {
                    let checked = selected.contains(&option["value"]);
                    if ui
                        .push_id(i, |ui| {
                            question_option(
                                ui,
                                checked,
                                true,
                                question_option_label(option),
                                option["description"].as_str(),
                            )
                        })
                        .inner
                    {
                        if checked {
                            selected.retain(|v| v != &option["value"]);
                        } else {
                            selected.push(option["value"].clone());
                        }
                        *value = if selected.is_empty() {
                            Value::Null
                        } else {
                            json!(selected)
                        };
                    }
                }
                if schema["custom"] == true {
                    let own = entry
                        .custom_answers
                        .get(key)
                        .is_some_and(|draft| draft.selected);
                    if ui
                        .push_id("own", |ui| {
                            question_option(ui, own, true, crate::tr!("Eigene Antwort"), None)
                        })
                        .inner
                    {
                        entry
                            .custom_answers
                            .entry(key.to_owned())
                            .or_default()
                            .selected = !own;
                    }
                }
            }
        });
    });
    if before.0 != *value || before.1.as_ref() != entry.custom_answers.get(key) {
        entry.save_draft(app);
        ui.ctx().request_repaint();
    }
}

pub(crate) fn session_question_prompt(
    ui: &mut egui::Ui,
    app: &mut App,
    root: CommandId,
    question: &Question,
    footer: &mut SessionPromptFooter,
) {
    footer.discussion = None;
    let fields = session_question_fields(question).unwrap();
    let tab_id = session_question_tab(root, question);
    let tab = ui
        .data(|d| d.get_temp::<usize>(tab_id))
        .unwrap_or(0)
        .min(fields.len());
    let multi = fields.len() > 1;
    let review = tab == fields.len();
    let mut entry = QuestionAnswer::new(question.clone());
    if crate::model::needs_answer(question) {
        entry.restore_draft(app);
    }
    let pending = design::pending(
        entry.pending_request(app).is_some() || !crate::model::needs_answer(question),
    );
    footer.question_images = entry.offer_images(app);
    footer.offer_attachments = footer.question_images;
    footer.question_images_blocked = pending.or(design::offline(app.online));
    let invalid = |entry: &QuestionAnswer| {
        fields.iter().any(|schema| {
            let value = session_field_value(entry, schema);
            (!value.is_null() || schema["required"] == true || fields.len() == 1)
                && !session_field_valid(schema, &value)
        })
    };
    let blocked = pending.or_else(|| {
        if review || !multi {
            design::offline(app.online).or(invalid(&entry).then_some(crate::tr!(
                "Ergänze die fehlenden oder ungültigen Antworten."
            )))
        } else {
            None
        }
    });
    let label = if !multi {
        crate::tr!("Antwort abgeben")
    } else if review {
        crate::tr!("Antworten absenden")
    } else {
        crate::tr!("Prüfen & absenden")
    };
    let offer_images = footer.question_images;
    let (enter, submit) = session_prompt_bar_with_action(ui, root, footer, label, blocked, |ui| {
        entry.show_images(ui, app, pending);
        let schema = fields.get(tab);
        let key = schema
            .and_then(|schema| schema["key"].as_str())
            .unwrap_or_default();
        let value = entry.values.get(key).unwrap_or(&Value::Null);
        let mut own = false;
        let (mut text, edit_blocked) = match schema {
            Some(schema) if single_choice_options(schema).is_some() => {
                let options = single_choice_options(schema).unwrap();
                let custom = schema["custom"] == true;
                let (selected, custom_selected) =
                    single_choice_selection(options, custom, value, &entry.custom_answers, key);
                own = custom_selected;
                (
                    single_choice_text(options, value, selected, own),
                    single_choice_edit_blocker(custom, selected, own),
                )
            }
            Some(schema) if schema["type"] == "multiselect" => {
                let custom = entry.custom_answers.get(key).filter(|draft| draft.selected);
                own = custom.is_some();
                (
                    custom.map_or_else(
                        || session_field_preview(schema, value),
                        |draft| draft.text.clone(),
                    ),
                    (!own).then_some(crate::tr!("Wähle eine Antwort aus den Optionen.")),
                )
            }
            Some(_) => (value.as_str().unwrap_or_default().to_owned(), None),
            None => (
                String::new(),
                Some(crate::tr!("Prüfe deine Antworten in der Übersicht.")),
            ),
        };
        // Keep answer cursor, undo history and IME state separate from the normal prompt.
        if offer_images && pending.or(edit_blocked).is_none() && app.online {
            entry.save_draft(app);
            app.question_attachment_target = Some((root, question.id));
        }
        let (input, enter) = ui
            .push_id(("question-answer", question.id, key), |ui| {
                design::answer_prompt(ui, &mut text, 3, pending.or(edit_blocked))
            })
            .inner;
        #[cfg(test)]
        ui.data_mut(|d| {
            d.insert_temp(
                egui::Id::new(("test-session-radio-editor", root)),
                input.rect,
            );
            d.insert_temp(
                egui::Id::new(("test-session-radio-editor-enabled", root)),
                input.enabled(),
            );
        });
        if let Some(schema) = schema.filter(|_| input.changed()) {
            let value = entry.values.get_mut(key).unwrap();
            if own && schema["type"] == "multiselect" {
                let custom = entry.custom_answers.get_mut(key).unwrap();
                custom.text = text;
            } else if own {
                save_custom_choice(value, &mut entry.custom_answers, key, text);
            } else {
                *value = if text.trim().is_empty() {
                    Value::Null
                } else {
                    json!(text)
                };
            }
            entry.save_draft(app);
            ui.ctx().request_repaint();
        }
        enter
    });
    if footer.pick_attachments {
        entry.pick_images(app);
    }
    if submit.clicked() && multi && !review {
        ui.data_mut(|d| d.insert_temp(tab_id, fields.len()));
        ui.ctx().request_repaint();
    } else if (submit.clicked()
        || (!multi && enter && pending.is_none() && app.online && app.dialog.is_none()))
        && !invalid(&entry)
    {
        let effective_values = fields
            .iter()
            .map(|schema| {
                (
                    schema["key"].as_str().unwrap().to_owned(),
                    session_field_value(&entry, schema),
                )
            })
            .collect::<BTreeMap<_, _>>();
        entry.save_draft(app);
        entry.values = effective_values;
        match entry.payload() {
            Ok(body) => {
                entry.send(app, body);
            }
            Err(error) => app.project_notice(crate::app::ToastKind::Error, None, error),
        }
    }
}

/// Edit an open question in the session transcript without a modal or another scroll area.

pub(crate) fn inline_question_answer(ui: &mut egui::Ui, app: &mut App, question: &Question) {
    let mut entry = QuestionAnswer::new(question.clone());
    entry.restore_draft(app);
    let pending = entry.pending_request(app);
    let error_id = ui.make_persistent_id(("inline-question-validation", question.update_seq.0));
    let tab_id = ui.make_persistent_id("question-tab");
    let permission = question.external.kind == QuestionKind::Permission;
    let fields = question.external.payload["fields"].as_array();
    if !permission && fields.is_none_or(Vec::is_empty) {
        ui.label(crate::tr!(
            "Dieses Frageformat kann hier nicht beantwortet werden."
        ));
        return;
    }

    let (previous_values, previous_custom, previous_decision) = (
        entry.values.clone(),
        entry.custom_answers.clone(),
        entry.decision.clone(),
    );
    let mut submit_from_editor = false;
    let visible: Vec<_> = fields
        .into_iter()
        .flatten()
        .filter(|schema| schema["hidden"] != true && field_enabled(schema, &entry.values))
        .collect();
    let mut selected = ui
        .data(|data| data.get_temp::<String>(tab_id))
        .and_then(|key| visible.iter().position(|field| field["key"] == key))
        .unwrap_or(0);
    if !permission && visible.len() > 1 {
        let width = (ui.available_width() / visible.len() as f32 - ui.spacing().item_spacing.x)
            .clamp(96.0, 180.0);
        ui.horizontal_wrapped(|ui| {
            for (index, schema) in visible.iter().enumerate() {
                let title = schema["title"]
                    .as_str()
                    .or(schema["key"].as_str())
                    .unwrap_or(crate::tr!("Frage"));
                let response = design::tab(ui, title, selected == index, width, false).0;
                #[cfg(test)]
                ui.data_mut(|data| {
                    data.insert_temp(
                        egui::Id::new(("test-inline-question-tab", question.id, index)),
                        response.rect,
                    )
                });
                if response.clicked() {
                    selected = index;
                    if let Some(key) = schema["key"].as_str() {
                        ui.data_mut(|data| data.insert_temp(tab_id, key.to_owned()));
                    }
                }
            }
        });
    }
    design::action_scope(ui, design::pending(pending.is_some()), |ui| {
        if permission {
            permission_options(ui, &mut entry.decision);
        } else if let Some(schema) = visible.get(selected) {
            if let Some(key) = schema["key"].as_str() {
                if visible.len() > 1 {
                    ui.add_space(design::QUESTION_SECTION_GAP);
                }
                submit_from_editor = ui
                    .push_id(key, |ui| {
                        question_field(
                            ui,
                            schema,
                            entry.values.entry(key.to_owned()).or_insert(Value::Null),
                            &mut entry.custom_answers,
                            key,
                        )
                    })
                    .inner;
            }
        }
    });
    if previous_values != entry.values
        || previous_custom != entry.custom_answers
        || previous_decision != entry.decision
    {
        entry.save_draft(app);
        ui.data_mut(|data| data.remove::<String>(error_id));
    }

    let missing_choice = !permission
        && visible.iter().any(|schema| {
            (visible.len() == 1 || schema["required"] == true)
                && single_choice_options(schema).is_some()
                && schema["key"]
                    .as_str()
                    .is_some_and(|key| entry.values.get(key).is_none_or(Value::is_null))
        });
    ui.add_space(design::QUESTION_SECTION_GAP);
    entry.show_images(ui, app, design::pending(pending.is_some()));
    let button_padding = 8.0;
    let row_height = ui.spacing().interact_size.y + 2.0 * button_padding;
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), row_height),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            let blocked = design::offline(app.online)
                .or(design::pending(pending.is_some()))
                .or(missing_choice.then_some(crate::tr!("Wähle zuerst eine Antwort aus.")));
            let label = if visible.len() > 1 {
                crate::tr!("Alle Antworten abschicken")
            } else {
                crate::tr!("Antwort abgeben")
            };
            // The transcript uses zero vertical button padding for compact rows.
            ui.spacing_mut().button_padding.y = button_padding;
            let submit = design::accent_button(
                ui,
                egui::Button::new(label),
                blocked,
                BLUE.gamma_multiply(0.7),
            );
            if entry.offer_images(app)
                && design::icon_button(
                    ui,
                    egui_phosphor::regular::PAPERCLIP,
                    crate::tr!("Bilder hinzufügen"),
                    design::offline(app.online).or(design::pending(pending.is_some())),
                )
                .clicked()
            {
                entry.pick_images(app);
            }
            #[cfg(test)]
            ui.data_mut(|data| {
                data.insert_temp(
                    egui::Id::new(("test-inline-question-submit", question.id)),
                    submit.rect,
                );
                data.insert_temp(
                    egui::Id::new(("test-inline-question-submit-enabled", question.id)),
                    submit.enabled(),
                );
            });
            if submit.clicked() || (submit.enabled() && visible.len() <= 1 && submit_from_editor) {
                match entry.payload() {
                    Ok(body) => {
                        entry.save_draft(app);
                        entry.send(app, body);
                        ui.data_mut(|data| data.remove::<String>(error_id));
                    }
                    Err(error) => ui.data_mut(|data| {
                        if let Some(key) = visible.iter().find_map(|schema| {
                            let key = schema["key"].as_str()?;
                            let value = entry.values.get(key).unwrap_or(&Value::Null);
                            ((!value.is_null() || schema["required"] == true)
                                && validate_field(schema, value).is_err())
                            .then_some(key)
                        }) {
                            data.insert_temp(tab_id, key.to_owned());
                        }
                        data.insert_temp(error_id, error);
                    }),
                }
            }
            if pending.is_some_and(|id| app.in_flight.contains(&id)) {
                ui.label(crate::tr!("Wird übertragen …"));
                ui.spinner();
            }
        },
    );
    if let Some(error) = ui.data(|data| data.get_temp::<String>(error_id)) {
        ui.add(egui::Label::new(egui::RichText::new(error).color(RED)).wrap());
    }
}
