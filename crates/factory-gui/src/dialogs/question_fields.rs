use super::*;

pub(super) fn text_page(text: &str, page: usize) -> &str {
    let mut start = (page * 16 * 1024).min(text.len());
    let mut end = ((page + 1) * 16 * 1024).min(text.len());
    while !text.is_char_boundary(start) {
        start += 1;
    }
    while !text.is_char_boundary(end) {
        end += 1;
    }
    &text[start..end]
}

pub(super) fn field_enabled(schema: &Value, values: &BTreeMap<String, Value>) -> bool {
    schema["when"].as_array().is_none_or(|conditions| {
        conditions.iter().all(|c| {
            let equal = c["key"].as_str().and_then(|k| values.get(k)) == c.get("value");
            match c["op"].as_str() {
                Some("eq") => equal,
                Some("neq") => !equal,
                _ => false,
            }
        })
    })
}

pub(super) fn permission_options(ui: &mut egui::Ui, decision: &mut String) {
    for (value, label) in [
        ("once", crate::tr!("Einmal erlauben")),
        (
            "always",
            crate::tr!("Dauerhaft erlauben (erweiterte Freigabe)"),
        ),
        ("reject", crate::tr!("Ablehnen")),
    ] {
        if question_option(ui, decision.as_str() == value, false, label, None) {
            *decision = value.into();
        }
    }
}

pub(super) fn question_option(
    ui: &mut egui::Ui,
    selected: bool,
    multiple: bool,
    label: &str,
    description: Option<&str>,
) -> bool {
    ui.add_space(design::QUESTION_OPTION_GAP);
    let width = ui.available_width();
    let row = ui.vertical(|ui| {
        ui.set_min_width(width);
        let label = egui::RichText::new(label).strong();
        let clicked = if multiple {
            let mut checked = selected;
            design::action_widget(ui, egui::Checkbox::new(&mut checked, label), None)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .changed()
        } else {
            design::action_widget(ui, egui::RadioButton::new(selected, label), None)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        };
        let description_clicked = description
            .filter(|text| !text.trim().is_empty())
            .is_some_and(|text| {
                ui.add_space(design::QUESTION_OPTION_DESCRIPTION_GAP);
                let indent = ui.spacing().icon_width + ui.spacing().icon_spacing;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(indent);
                    design::action_widget(
                        ui,
                        egui::Label::new(egui::RichText::new(text).color(MUTED))
                            .wrap()
                            .sense(egui::Sense::click()),
                        None,
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                })
                .inner
            });
        clicked || description_clicked
    });
    #[cfg(test)]
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            egui::Id::new(("test-question-option", label)),
            row.response.rect,
        )
    });
    row.inner
}

pub(super) fn single_choice_options(schema: &Value) -> Option<&[Value]> {
    schema["options"]
        .as_array()
        .filter(|options| schema["type"] == "string" && !options.is_empty())
        .map(Vec::as_slice)
}

pub(super) fn question_option_label(option: &Value) -> &str {
    option["label"]
        .as_str()
        .or(option["value"].as_str())
        .unwrap_or(crate::tr!("Option"))
}

pub(super) fn question_text_editor(
    ui: &mut egui::Ui,
    text: &mut String,
    blocked: Option<&'static str>,
) -> (bool, bool) {
    let (input, submit) = design::question_answer_editor(ui, text, blocked);
    #[cfg(test)]
    ui.ctx().data_mut(|d| {
        d.insert_temp(egui::Id::new("test-question-text-editor"), input.rect);
        d.insert_temp(
            egui::Id::new("test-question-text-editor-enabled"),
            input.enabled(),
        );
    });
    (input.changed(), submit)
}

pub(super) fn single_choice_selection(
    options: &[Value],
    custom: bool,
    value: &Value,
    custom_answers: &BTreeMap<String, CustomQuestionAnswer>,
    key: &str,
) -> (Option<usize>, bool) {
    let selected = options.iter().position(|option| option["value"] == *value);
    let own = custom
        && custom_answers.get(key).map_or_else(
            || value.is_string() && selected.is_none(),
            |draft| draft.selected,
        );
    (selected, own)
}

pub(super) fn single_choice_radios(
    ui: &mut egui::Ui,
    options: &[Value],
    custom: bool,
    value: &mut Value,
    custom_answers: &mut BTreeMap<String, CustomQuestionAnswer>,
    key: &str,
) -> (Option<usize>, bool) {
    let (mut selected, mut own) =
        single_choice_selection(options, custom, value, custom_answers, key);
    for (index, option) in options.iter().enumerate() {
        let clicked = ui
            .push_id(index, |ui| {
                question_option(
                    ui,
                    !own && selected == Some(index),
                    false,
                    question_option_label(option),
                    option["description"].as_str(),
                )
            })
            .inner;
        if clicked {
            if own {
                let draft = custom_answers.entry(key.to_owned()).or_default();
                draft.selected = false;
                draft.text = value.as_str().unwrap_or_default().to_owned();
            }
            own = false;
            selected = Some(index);
            *value = option["value"].clone();
        }
    }
    if custom
        && ui
            .push_id("own", |ui| {
                question_option(ui, own, false, crate::tr!("Eigene Antwort"), None)
            })
            .inner
        && !own
    {
        own = true;
        let draft = custom_answers.entry(key.to_owned()).or_default();
        draft.selected = true;
        *value = json!(draft.text);
    }

    (selected, own)
}

pub(super) fn single_choice_text(
    options: &[Value],
    value: &Value,
    selected: Option<usize>,
    own: bool,
) -> String {
    if own {
        value.as_str().unwrap_or_default().to_owned()
    } else {
        selected
            .map(|i| question_option_label(&options[i]))
            .unwrap_or_default()
            .to_owned()
    }
}

pub(super) fn single_choice_edit_blocker(
    custom: bool,
    selected: Option<usize>,
    own: bool,
) -> Option<&'static str> {
    (!own).then_some(if !custom {
        crate::tr!("Für diese Frage sind nur vorgegebene Antworten möglich.")
    } else if selected.is_some() {
        crate::tr!("Wähle „Eigene Antwort“, um Text einzugeben.")
    } else {
        crate::tr!("Wähle zuerst eine Antwort aus.")
    })
}

pub(super) fn save_custom_choice(
    value: &mut Value,
    custom_answers: &mut BTreeMap<String, CustomQuestionAnswer>,
    key: &str,
    text: String,
) {
    *value = json!(text);
    custom_answers.insert(
        key.to_owned(),
        CustomQuestionAnswer {
            selected: true,
            text,
        },
    );
}

pub(super) fn single_choice_field(
    ui: &mut egui::Ui,
    options: &[Value],
    custom: bool,
    value: &mut Value,
    custom_answers: &mut BTreeMap<String, CustomQuestionAnswer>,
    key: &str,
) -> bool {
    let (selected, own) = single_choice_radios(ui, options, custom, value, custom_answers, key);
    ui.add_space(design::QUESTION_OPTION_GAP);
    let mut text = single_choice_text(options, value, selected, own);
    let (changed, submit) = question_text_editor(
        ui,
        &mut text,
        single_choice_edit_blocker(custom, selected, own),
    );
    if own && changed {
        save_custom_choice(value, custom_answers, key, text);
    }
    submit
}

pub(super) fn question_field_heading<'a>(ui: &mut egui::Ui, schema: &'a Value) -> &'a str {
    let title = schema["title"]
        .as_str()
        .or(schema["key"].as_str())
        .unwrap_or(crate::tr!("Feld"));
    design::question_heading(
        ui,
        &format!(
            "{title}{}",
            if schema["required"] == true { " *" } else { "" }
        ),
    );
    if let Some(description) = schema["description"].as_str() {
        ui.add_space(design::QUESTION_HEADING_GAP);
        ui.label(description);
    }
    title
}

pub(super) fn question_field(
    ui: &mut egui::Ui,
    schema: &Value,
    value: &mut Value,
    custom_answers: &mut BTreeMap<String, CustomQuestionAnswer>,
    key: &str,
) -> bool {
    let title = question_field_heading(ui, schema);
    if schema["type"] == "external" {
        if let Some(url) = schema["url"].as_str().filter(|u| {
            u.starts_with("https://")
                || u.starts_with("http://localhost")
                || u.starts_with("http://127.0.0.1")
        }) {
            let link = ui.hyperlink_to(crate::tr!("Externes Formular öffnen"), url);
            design::action_tooltip(ui, link, None);
        } else {
            ui.label(crate::tr!(
                "Kein gültiger Link zum externen Formular vorhanden."
            ));
        }
        return false;
    }
    if let Some(options) = single_choice_options(schema) {
        return single_choice_field(
            ui,
            options,
            schema["custom"] == true,
            value,
            custom_answers,
            key,
        );
    }
    let multiple = schema["type"] == "multiselect";
    let options = schema["options"].as_array().filter(|v| !v.is_empty());
    if let Some(options) = options {
        for (index, option) in options.iter().enumerate() {
            let label = question_option_label(option);
            let description = option["description"].as_str();
            if multiple {
                let mut values = value.as_array().cloned().unwrap_or_default();
                let selected = values.contains(&option["value"]);
                if ui
                    .push_id(index, |ui| {
                        question_option(ui, selected, true, label, description)
                    })
                    .inner
                {
                    if selected {
                        values.retain(|v| v != &option["value"]);
                    } else {
                        values.push(option["value"].clone());
                    }
                    *value = Value::Array(values);
                }
            } else if ui
                .push_id(index, |ui| {
                    question_option(ui, *value == option["value"], false, label, description)
                })
                .inner
            {
                *value = option["value"].clone();
            }
        }
        if schema["custom"] != true {
            return false;
        }
        ui.add_space(8.0);
        ui.label(crate::tr!("Eigene Antwort (optional)"));
    }
    match schema["type"].as_str() {
        Some("boolean") => {
            ui.horizontal(|ui| {
                if design::action_widget(
                    ui,
                    egui::RadioButton::new(*value == true, crate::tr!("Ja")),
                    None,
                )
                .clicked()
                {
                    *value = json!(true);
                }
                if design::action_widget(
                    ui,
                    egui::RadioButton::new(*value == false, crate::tr!("Nein")),
                    None,
                )
                .clicked()
                {
                    *value = json!(false);
                }
            });
        }
        Some("string") => {
            if options.is_none() {
                let gap = crate::conversation::line_height(ui);
                ui.add_space(gap);
            }
            let mut text = value.as_str().unwrap_or("").to_string();
            let (changed, submit) = question_text_editor(ui, &mut text, None);
            if changed {
                *value = json!(text);
            }
            return submit;
        }
        Some("number" | "integer") => {
            // Preserve invalid text in egui memory rather than silently resetting it.
            let id = ui.make_persistent_id((title, "numeric-answer"));
            let mut text = ui
                .data_mut(|d| d.get_temp::<String>(id))
                .unwrap_or_else(|| {
                    if value.is_null() {
                        String::new()
                    } else {
                        value.to_string()
                    }
                });
            if ui.add(design::singleline(&mut text)).changed() {
                *value = serde_json::from_str(&text).unwrap_or_else(|_| json!(text));
                ui.data_mut(|d| d.insert_temp(id, text));
            }
        }
        Some("multiselect") => {
            if value.is_null() {
                *value = json!([]);
            }
            structured_editor(ui, value, title);
        }
        _ => {
            ui.colored_label(
                RED,
                crate::tr!("Dieser Antworttyp wird hier nicht unterstützt."),
            );
        }
    }
    false
}

pub fn validate_field(schema: &Value, value: &Value) -> Result<(), String> {
    let valid = match schema["type"].as_str() {
        Some("string") => value.is_string(),
        Some("boolean") => value.is_boolean(),
        Some("number") => value.is_number(),
        Some("integer") => value.as_i64().is_some() || value.as_u64().is_some(),
        Some("multiselect") => value
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_string)),
        _ => false,
    };
    if !valid {
        return Err(crate::tr!("Bitte einen gültigen Wert eingeben").into());
    }
    if let Some(text) = value.as_str() {
        let len = text.chars().count() as u64;
        if (schema["required"] == true && text.trim().is_empty())
            || schema["minLength"].as_u64().is_some_and(|n| len < n)
            || schema["maxLength"].as_u64().is_some_and(|n| len > n)
        {
            return Err(crate::tr!("Textlänge außerhalb der erlaubten Grenzen").into());
        }
    }
    if let Some(n) = value.as_f64() {
        if schema["minimum"].as_f64().is_some_and(|v| n < v)
            || schema["maximum"].as_f64().is_some_and(|v| n > v)
        {
            return Err(crate::tr!("Zahl außerhalb des erlaubten Bereichs").into());
        }
    }
    if let Some(a) = value.as_array() {
        if schema["minItems"]
            .as_u64()
            .is_some_and(|n| (a.len() as u64) < n)
            || schema["maxItems"]
                .as_u64()
                .is_some_and(|n| (a.len() as u64) > n)
        {
            return Err(crate::tr!("Anzahl der Auswahlwerte außerhalb der Grenzen").into());
        }
    }
    if let Some(options) = schema["options"].as_array().filter(|o| !o.is_empty()) {
        let values = value
            .as_array()
            .cloned()
            .unwrap_or_else(|| vec![value.clone()]);
        if schema["custom"] != true
            && values
                .iter()
                .any(|v| !options.iter().any(|o| o["value"] == *v))
        {
            return Err(crate::tr!("Bitte eine angebotene Option auswählen").into());
        }
    }
    Ok(())
}
