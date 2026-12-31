use super::*;

#[cfg(test)]
#[path = "../../tests/unit/conversation/tests/submitted_image_identity.rs"]
mod tests;

impl SubmittedPrompt {
    pub(crate) fn same_chat_input(&self, other: &Self) -> bool {
        // File names alone cannot prove two uploads contain the same bytes.
        self.attachments.is_empty()
            && other.attachments.is_empty()
            && self.text == other.text
            && self.images == other.images
    }

    pub(crate) fn new<'a>(text: &str, names: impl Iterator<Item = &'a str>) -> Self {
        Self {
            text: text.into(),
            attachments: names.map(str::to_owned).collect(),
            images: Arc::default(),
            image_namespace: egui::Id::new(RequestId::new()),
            native_message_id: None,
            steering: None,
            execution: None,
            transferring: false,
        }
    }

    /// Immutable input identity, not its potentially megabyte-sized image data.
    pub(crate) fn with_image_namespace(mut self, source: impl std::hash::Hash) -> Self {
        self.image_namespace = egui::Id::new(source);
        self
    }

    fn image_key(&self, index: usize) -> String {
        format!(
            "submitted/{:016x}",
            self.image_namespace.with(index).value()
        )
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
        Self::from_inputs(
            spec.user_prompt
                .as_ref()
                .filter(|text| {
                    !text.trim().is_empty() || !spec.images.is_empty() || !spec.files.is_empty()
                })
                .unwrap_or(&spec.prompt),
            &spec.images,
            &spec.files,
        )
    }

    pub(crate) fn from_intent_input(input: &factory_protocol::intent_history::Input) -> Self {
        let mut prompt = Self::from_inputs(&input.prompt, &input.images, &[]);
        prompt.attachments.extend(input.attachments.iter().cloned());
        prompt.with_image_namespace(("intent-input", input.request_id))
    }

    pub(crate) fn from_request(body: &Value) -> Option<Self> {
        let mut prompt = Self::new(
            body["prompt"].as_str()?,
            body["files"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|file| file["name"].as_str()),
        );
        if let Some(request) = body["request_id"].as_str() {
            prompt = prompt.with_image_namespace(("request", request));
        }
        for file in body["images"].as_array().into_iter().flatten() {
            if let (Some(name), Some(mime), Some(data)) = (
                file["name"].as_str(),
                file["mime"].as_str(),
                file["data"].as_str(),
            ) {
                if !data.is_empty() {
                    Arc::make_mut(&mut prompt.images).push(PromptImage {
                        name: name.into(),
                        mime: mime.into(),
                        data: data.into(),
                    });
                    continue;
                }
            }
            if let Some(name) = file["name"].as_str() {
                prompt.attachments.push(name.into());
            }
        }
        Some(prompt)
    }

    pub(crate) fn show(&self, ui: &mut egui::Ui, app: &mut App, marker: Color32) -> egui::Response {
        if self.text.trim().is_empty() && self.attachments.is_empty() && self.images.is_empty() {
            return ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover());
        }
        let width = ui.available_width();
        let background = ui.painter().add(egui::epaint::Shape::Noop);
        let frame = egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(22, 0))
            .show(ui, |ui| {
                ui.set_min_width((width - 44.0).max(1.0));
                let height = line_height(ui);
                // CommonMark supplies its own leading blank row for a heading.
                // Plain text and other Markdown blocks need the frame's blank row.
                let heading = markdown_prepare::is_prompt(ui.ctx(), &self.text)
                    && matches!(
                        pulldown_cmark::Parser::new(&self.text).next(),
                        Some(pulldown_cmark::Event::Start(
                            pulldown_cmark::Tag::Heading { .. }
                        ))
                    );
                if !heading {
                    ui.add_space(height);
                }
                if !self.text.is_empty() {
                    prompt_text(ui, &mut app.markdown_cache, &self.text);
                }
                if marker == RED {
                    ui.label(
                        RichText::new(crate::tr!(
                            "Factory konnte den eingereihten Prompt nicht zustellen."
                        ))
                        .monospace()
                        .color(MUTED),
                    );
                }
                for (index, image) in self.images.iter().enumerate() {
                    let key = self.image_key(index);
                    let response = transcript_thumbnail(ui, app, key, image);
                    if self.transferring {
                        design::image_loading_bar(ui, response.rect);
                    }
                }
                for name in &self.attachments {
                    ui.colored_label(MUTED, crate::tr!("Anhang: {}", name));
                }
                if self.transferring {
                    ui.colored_label(MUTED, crate::tr!("Nachricht wird übertragen …"));
                }
                if let Some(state) = self
                    .steering
                    .and_then(|(command, prompt)| {
                        app.snapshot
                            .as_ref()?
                            .prompt_deliveries
                            .iter()
                            .find(|s| s.command_id == command && s.prompt_request_id == prompt)
                    })
                    .cloned()
                {
                    if matches!(
                        state.actual.as_str(),
                        "preparing" | "queue" | "steer" | "interrupting"
                    ) {
                        // Bound the row height: with_layout alone centers the controls
                        // in the entire remaining transcript viewport.
                        ui.allocate_ui_with_layout(
                            egui::vec2(ui.available_width(), 20.0),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if app.show_delivery_feedback(ui, &state) {
                                    return;
                                }
                                let label = match state.actual.as_str() {
                                    "interrupting" => crate::tr!("Unterbrechung angefordert"),
                                    "steer" => crate::tr!("Beim nächsten Schritt"),
                                    "preparing"
                                        if state.requested
                                            == factory_protocol::PromptDelivery::Steer =>
                                    {
                                        crate::tr!("Beim nächsten Schritt")
                                    }
                                    _ => crate::tr!("Nach Abschluss"),
                                };
                                ui.label(RichText::new(label).small().color(MUTED));
                                // Always keyboard reachable; pointer hover also highlights
                                // the same native actions instead of text links.
                                for (mode, icon, label) in [
                                    (
                                        factory_protocol::PromptDelivery::Cancel,
                                        egui_phosphor::regular::TRASH,
                                        crate::tr!("Prompt zurückziehen"),
                                    ),
                                    (
                                        factory_protocol::PromptDelivery::Interrupt,
                                        egui_phosphor::regular::STOP,
                                        crate::tr!("Unterbrechen und senden"),
                                    ),
                                    (
                                        factory_protocol::PromptDelivery::Steer,
                                        egui_phosphor::regular::ARROW_BEND_UP_RIGHT,
                                        crate::tr!("Beim nächsten Schritt senden"),
                                    ),
                                    (
                                        factory_protocol::PromptDelivery::Queue,
                                        egui_phosphor::regular::CLOCK,
                                        crate::tr!("Nach Abschluss senden"),
                                    ),
                                ] {
                                    if mode == factory_protocol::PromptDelivery::Queue
                                        && app.snapshot.as_ref().is_some_and(|s| {
                                            s.commands
                                                .iter()
                                                .find(|c| c.id == state.command_id)
                                                .is_some_and(implementer_needs_review_snapshot)
                                        })
                                    {
                                        continue;
                                    }
                                    if (mode == factory_protocol::PromptDelivery::Queue
                                        && matches!(state.actual.as_str(), "queue" | "preparing"))
                                        || (mode == factory_protocol::PromptDelivery::Steer
                                            && matches!(
                                                state.actual.as_str(),
                                                "steer" | "interrupting"
                                            ))
                                    {
                                        continue;
                                    }
                                    let id = ui.make_persistent_id((
                                        state.prompt_request_id,
                                        mode as u8,
                                        "prompt-action",
                                    ));
                                    let (_, rect) = ui.allocate_space(egui::vec2(24.0, 20.0));
                                    #[cfg(test)]
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(
                                            egui::Id::new((
                                                "delivery-button",
                                                state.prompt_request_id,
                                                mode as u8,
                                            )),
                                            rect,
                                        )
                                    });
                                    let response = ui.interact(
                                        rect,
                                        id,
                                        if !state.can_change() {
                                            egui::Sense::hover()
                                        } else {
                                            egui::Sense::click()
                                        },
                                    );
                                    response.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::WidgetType::Button,
                                            state.can_change(),
                                            label,
                                        )
                                    });
                                    let focused = ui.memory(|m| m.focused()).is_some_and(|id| {
                                        (0..4).any(|mode| {
                                            id == ui.make_persistent_id((
                                                state.prompt_request_id,
                                                mode as u8,
                                                "prompt-action",
                                            ))
                                        })
                                    });
                                    if ui.rect_contains_pointer(ui.min_rect().expand(22.0))
                                        || focused
                                        || response.has_focus()
                                    {
                                        if response.hovered() || response.has_focus() {
                                            ui.painter().rect_filled(rect, 3.0, design::HOVER_FILL);
                                        }
                                        ui.painter().text(
                                            rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            icon,
                                            FontId::proportional(15.0),
                                            MUTED,
                                        );
                                    }
                                    if response
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(label)
                                        .clicked()
                                        && state.can_change()
                                    {
                                        app.change_delivery(&state, mode, label);
                                        ui.ctx().request_discard(
                                            "show prompt delivery in the click frame",
                                        );
                                    }
                                }
                            },
                        );
                    }
                    if let Some(error) = state.error {
                        ui.colored_label(RED, error);
                    }
                }
                ui.add_space(height);
            });
        paint_marked_background(
            ui,
            background,
            frame.response.rect,
            USER_BACKGROUND,
            marker,
            USER_MARKER_WIDTH,
        );
        if !self.text.is_empty() {
            copy_block(ui, &frame.response, || self.text.clone());
        }
        if marker == PENDING_PROMPT_MARKER {
            frame.response.on_hover_text(crate::tr!(
                "Warte, bis der Prompt im OpenCode-Verlauf erscheint."
            ))
        } else {
            frame.response
        }
    }
}
