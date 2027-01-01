use super::*;

pub(crate) fn answer_text(value: &Value, schema: Option<&Value>) -> String {
    if let Some(label) = schema
        .and_then(|s| s["options"].as_array())
        .and_then(|options| options.iter().find(|option| option["value"] == *value))
        .and_then(|option| option["label"].as_str())
    {
        return label.to_string();
    }
    match value {
        Value::Null => crate::tr!("Noch nicht beantwortet.").into(),
        Value::String(text) => text.clone(),
        Value::Bool(value) => if *value {
            crate::tr!("Ja")
        } else {
            crate::tr!("Nein")
        }
        .into(),
        Value::Number(value) => value.to_string(),
        Value::Array(values) => values
            .iter()
            .map(|v| answer_text(v, schema))
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(values) => values
            .iter()
            .map(|(key, value)| format!("{key}: {}", answer_text(value, None)))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

pub(crate) fn question_answer_text(question: &Question, field: Option<&Value>) -> String {
    let answer = question.answer.as_ref().and_then(|answer| {
        field.map_or(Some(answer), |field| {
            field["key"].as_str().and_then(|key| answer.get(key))
        })
    });
    if question.external.kind == QuestionKind::Permission {
        match answer.and_then(|answer| answer["decision"].as_str()) {
            Some("once") => crate::tr!("Einmal erlaubt").into(),
            Some("always") => crate::tr!("Dauerhaft erlaubt").into(),
            Some("reject") => crate::tr!("Abgelehnt").into(),
            _ => answer.map_or_else(
                || crate::tr!("Noch nicht beantwortet.").into(),
                |v| answer_text(v, field),
            ),
        }
    } else {
        answer.map_or_else(
            || crate::tr!("Noch nicht beantwortet.").into(),
            |v| answer_text(v, field),
        )
    }
}

impl QuestionAnswer {
    pub(super) fn new(question: Question) -> Self {
        let values = question.external.payload["fields"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|field| {
                let key = field["key"].as_str()?;
                let value = question
                    .answer
                    .as_ref()
                    .and_then(|answer| answer.get(key))
                    .or(field.get("default"))
                    .cloned()
                    .unwrap_or(Value::Null);
                Some((key.to_owned(), value))
            })
            .collect();
        Self {
            question,
            values,
            custom_answers: BTreeMap::new(),
            decision: String::new(),
            images: Vec::new(),
            clipboard_images: Vec::new(),
        }
    }

    pub(super) fn restore_draft(&mut self, app: &App) {
        if let Some(draft) = app
            .settings
            .question_drafts
            .iter()
            .find(|d| d.server == app.server && d.question == self.question.id)
        {
            self.values.extend(draft.values.clone());
            self.custom_answers.clone_from(&draft.custom_answers);
            self.decision.clone_from(&draft.decision);
            self.images.clone_from(&draft.images);
            self.clipboard_images.clone_from(&draft.clipboard_images);
        }
    }

    pub(super) fn save_draft(&self, app: &mut App) {
        let drafts = &mut app.settings.question_drafts;
        if let Some(draft) = drafts
            .iter_mut()
            .find(|d| d.server == app.server && d.question == self.question.id)
        {
            if draft.values == self.values
                && draft.custom_answers == self.custom_answers
                && draft.decision == self.decision
                && draft.images == self.images
                && draft.clipboard_images == self.clipboard_images
            {
                return;
            }
            draft.values.clone_from(&self.values);
            draft.custom_answers.clone_from(&self.custom_answers);
            draft.decision.clone_from(&self.decision);
            draft.images.clone_from(&self.images);
            draft.clipboard_images.clone_from(&self.clipboard_images);
        } else {
            drafts.push(crate::persistence::QuestionDraft {
                server: app.server.clone(),
                question: self.question.id,
                values: self.values.clone(),
                custom_answers: self.custom_answers.clone(),
                decision: self.decision.clone(),
                images: self.images.clone(),
                clipboard_images: self.clipboard_images.clone(),
            });
        }
        app.settings_dirty = true;
    }

    pub(super) fn path(&self) -> String {
        format!("/v1/questions/{}/answer", self.question.id)
    }

    pub(super) fn pending_request(&self, app: &App) -> Option<u64> {
        let path = self.path();
        app.settings
            .pending
            .iter()
            .find(|r| r.server == app.server && r.path == path)
            .map(|r| r.id)
    }

    pub(super) fn send(&self, app: &mut App, body: AnswerQuestion) {
        let mut body = json!(body);
        if !self.images.is_empty() {
            body["images"] = json!(self.images);
        }
        app.write(crate::tr!("Frage beantworten"), "POST", self.path(), body);
    }

    pub(super) fn offer_images(&self, app: &App) -> bool {
        self.question.external.kind == QuestionKind::Form
            && !self
                .question
                .external
                .external_id
                .starts_with("intent-clarification-")
            && !self
                .question
                .external
                .external_id
                .starts_with("routing-clarification-")
            && app.snapshot.as_ref().is_some_and(|s| {
                crate::model::server_supports(
                    s,
                    factory_protocol::QUESTION_ANSWER_IMAGES_CAPABILITY,
                )
            })
    }

    pub(super) fn pick_images(&self, app: &mut App) {
        self.save_draft(app);
        app.backend
            .pick_question_images(app.server.clone(), self.question.id);
    }

    pub(super) fn show_images(&mut self, ui: &mut egui::Ui, app: &mut App, blocked: Option<&str>) {
        if self.images.is_empty() {
            return;
        }
        let mut remove = None;
        let mut select = None;
        ui.horizontal_wrapped(|ui| {
            for (index, image) in self.images.iter().enumerate() {
                if design::attachment_tile(
                    ui,
                    &image.name,
                    &design::attachment_details(&image.mime, &image.data),
                    blocked,
                    |ui| {
                        let response = app.image_thumbnail(
                            ui,
                            format!("draft/{}", image_digest(std::slice::from_ref(image))),
                            image,
                            design::ATTACHMENT_SIZE - egui::vec2(8.0, 8.0),
                        );
                        if let Some(alternative) = self
                            .clipboard_images
                            .iter()
                            .find(|alternative| alternative.index == index)
                        {
                            if let Some(original) = design::clipboard_image_menu(
                                &response,
                                alternative.original_selected,
                                blocked.is_none(),
                            ) {
                                select = Some((index, original));
                            }
                        }
                        response
                    },
                ) {
                    remove = Some(index);
                }
            }
        });
        if let Some(index) = remove {
            self.images.remove(index);
            crate::persistence::ClipboardImageAlternative::remove(
                &mut self.clipboard_images,
                index,
            );
            self.save_draft(app);
        }
        if let Some((index, original)) = select {
            if crate::persistence::ClipboardImageAlternative::select(
                &mut self.clipboard_images,
                &mut self.images,
                index,
                original,
            ) {
                self.save_draft(app);
            }
        }
    }

    pub(super) fn payload(&self) -> Result<AnswerQuestion, String> {
        validate_images(&self.images)?;
        let q = &self.question;
        let answer = if q.external.kind == QuestionKind::Permission {
            if self.decision.is_empty() {
                return Err(crate::tr!("Bitte jede Berechtigung ausdrücklich entscheiden.").into());
            }
            json!({"decision": self.decision})
        } else {
            let mut answer = serde_json::Map::new();
            let fields = q.external.payload["fields"]
                .as_array()
                .ok_or(crate::tr!("Unbekanntes Frageformat"))?;
            for schema in fields {
                if !field_enabled(schema, &self.values) || schema["type"] == "external" {
                    continue;
                }
                let key = schema["key"]
                    .as_str()
                    .ok_or(crate::tr!("Feldschlüssel fehlt"))?;
                let value = self.values.get(key).unwrap_or(&Value::Null);
                if value.is_null() && schema["required"] != true {
                    continue;
                }
                validate_field(schema, value)
                    .map_err(|e| format!("{}: {e}", schema["title"].as_str().unwrap_or(key)))?;
                answer.insert(key.into(), value.clone());
            }
            if !fields.is_empty() && fields.iter().all(|s| s["type"] == "external") {
                return Err(crate::tr!(
                    "Externes Formular: Bitte zuerst den angezeigten Link verwenden."
                )
                .into());
            }
            Value::Object(answer)
        };
        if answer.to_string().len() > 32768 {
            return Err(crate::tr!("Antwort maximal 32 KiB").into());
        }
        Ok(AnswerQuestion {
            request_id: RequestId::new(),
            legacy_revision: None,
            answer,
        })
    }
}
