use super::*;

impl App {
    pub(crate) fn view_legacy_intent_history(&mut self, ticket: &Ticket) {
        let Dialog::Task(task) =
            Dialog::task_read_only(self.server.clone(), ticket.project_id, ticket, false)
        else {
            unreachable!()
        };
        self.dialog = Some(Dialog::IntentHistory { task });
    }

    pub(crate) fn draw_dialog(&mut self, ctx: &egui::Context) {
        if let Some(mut dialog) = self.dialog.take() {
            let close = dialog.show(ctx, self);
            if close {
                if let Dialog::Form(form) = &dialog {
                    if let Some(key) = form
                        .follow_up_archive
                        .as_ref()
                        .filter(|_| form.request.is_none())
                    {
                        self.settings
                            .dismissed_chat_archive_questions
                            .insert(key.clone());
                        self.settings_dirty = true;
                    }
                }
            }
            if !close && self.dialog.is_none() {
                self.dialog = Some(dialog);
            }
        }
        if self.dialog.is_none() {
            while let Some(index) = self
                .pending_chat_archive_questions
                .iter()
                .position(|(server, _)| server == &self.server)
            {
                let key @ (_, id) = self.pending_chat_archive_questions.remove(index);
                if self
                    .settings
                    .dismissed_chat_archive_questions
                    .contains(&key)
                {
                    continue;
                }
                crate::directs::confirm_archive_id(self, id);
                if let Some(Dialog::Form(form)) = &mut self.dialog {
                    form.follow_up_archive = Some(key);
                }
                ctx.request_repaint();
                break;
            }
        }
        // Draw last so the image owns the backdrop and Escape, not the dialog below.
        if let Some(mut preview) = self.image_preview.take() {
            if !preview.show(ctx, self) {
                self.image_preview = Some(preview);
            }
        }
    }

    pub(crate) fn accept_task_edit(&mut self, request: u64, edit: TaskEdit) {
        let ticket = edit.ticket;
        let enqueue = match self.dialog {
            Some(Dialog::TaskEditing {
                request: pending,
                enqueue,
                ..
            }) if pending == request => Some(enqueue),
            _ => None,
        };
        let reserved_from = self
            .settings
            .pending
            .iter()
            .find(|r| r.id == request)
            .and_then(|r| r.body["expected_revision"].as_u64());
        let newer = self
            .snapshot
            .as_ref()
            .and_then(|s| {
                s.tickets
                    .iter()
                    .find(|t| t.id == ticket.id && t.revision.0 > ticket.revision.0)
            })
            .cloned();
        if newer
            .as_ref()
            .is_some_and(|t| t.status != TicketState::Draft)
        {
            self.notice(crate::tr!("Aufgabe wurde inzwischen geändert. Bitte den aktuellen Stand prüfen; lokale Entwürfe bleiben erhalten."));
            return;
        }
        if let Some(snapshot) = self.snapshot.as_mut().filter(|_| newer.is_none()) {
            let snapshot = std::sync::Arc::make_mut(snapshot);
            if let Some(current) = snapshot.tickets.iter_mut().find(|t| t.id == ticket.id) {
                *current = ticket.clone();
                if snapshot.payloads_deferred {
                    for image in &mut current.images {
                        image.data.clear();
                    }
                    for file in &mut current.files {
                        file.data.clear();
                    }
                }
            }
            snapshot.editable_tasks.insert(ticket.id, ticket.revision);
        }
        let mut dialog = Dialog::task(self.server.clone(), ticket.project_id, Some(&ticket));
        if let Dialog::Task(task) = &mut dialog {
            use crate::persistence::{DraftQueueResolution, TaskDraftBase};
            task.keep_queued = ticket.status != TicketState::Draft;
            task.draft.edit_token =
                (ticket.status == TicketState::Draft).then_some(edit.edit_token);
            task.draft.local_mcps = Some(edit.local_mcps.clone());
            task.draft.include_project_knowledge = edit.include_project_knowledge;
            task.draft.grill_me = edit.grill_me.then_some(true);
            task.draft.base = Some(TaskDraftBase {
                reasoning: task.draft.reasoning.clone(),
                content: task.draft.content_digest(),
                model_known: false,
                implementer: None,
            });
            let mut keep_local = false;
            if let Some(draft) = self
                .settings
                .task_drafts
                .iter_mut()
                .find(|d| d.server == self.server && d.ticket == Some(ticket.id))
            {
                // Acquiring or renewing our reservation may increment the revision without
                // changing the draft content. Only advance a local draft based on that input.
                if reserved_from == Some(draft.revision.0)
                    && draft.revision.0.checked_add(1) == Some(ticket.revision.0)
                {
                    draft.revision = ticket.revision;
                }
                draft.edit_token = task.draft.edit_token;
                self.settings_dirty = true;
                if draft.queue_resolution != Some(DraftQueueResolution::LocalCopySaved) {
                    if draft.revision != ticket.revision {
                        // Compare with the full server payload (including its model) before
                        // writing anything over this local draft.
                        keep_local = true;
                        task.restoring_draft = enqueue != Some(true);
                    } else {
                        task.draft = draft.clone();
                        if task.draft.local_mcps.is_none() {
                            task.draft.local_mcps = Some(edit.local_mcps.clone());
                        }
                        if task.draft.grill_me.is_none() {
                            task.draft.grill_me = edit.grill_me.then_some(true);
                        }
                    }
                }
            }
            if !keep_local {
                task.persist(self);
            }
        }
        if newer.is_none() {
            self.task_payloads
                .insert(ticket.id, std::sync::Arc::new(ticket));
        }
        if let Some(enqueue) = enqueue {
            self.dialog = Some(if enqueue {
                let Dialog::Task(task) = dialog else {
                    unreachable!()
                };
                Dialog::TaskQueue(task)
            } else {
                dialog
            });
        }
    }

    pub fn take_list(&mut self, key: &str, version: u64) -> CachedList {
        let mut cache = self.lists.remove(key).unwrap_or_else(|| CachedList {
            list: egui_virtual_list::VirtualList::new(),
            version,
        });
        cache.list.hide_on_resize(None);
        if cache.version != version {
            cache.list.reset();
            cache.version = version;
        }
        cache
    }

    pub fn put_list(&mut self, key: String, cache: CachedList) {
        if self.lists.len() >= 64 {
            if let Some(old) = self.lists.keys().next().cloned() {
                self.lists.remove(&old);
            }
        }
        self.lists.insert(key, cache);
    }

    pub(crate) fn transcript_image_size(
        &mut self,
        key: &str,
        image: &PromptImage,
        bounds: egui::Vec2,
    ) -> egui::Vec2 {
        // Read only the header, once per immutable attachment identity. Geometry
        // is known before the asynchronous texture arrives, so rows never reflow.
        let dimensions = *self
            .preview_dimensions
            .entry(key.to_owned())
            .or_insert_with(|| {
                let _span = crate::render_profile::Span::new("image.dimensions");
                use base64::Engine;
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(&image.data)
                    .ok()?;
                let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
                    .with_guessed_format()
                    .ok()?;
                let (width, height) = reader.into_dimensions().ok()?;
                (width > 0 && height > 0).then(|| egui::vec2(width as f32, height as f32))
            });
        dimensions.map_or(bounds, |size| {
            size * (bounds.x / size.x).min(bounds.y / size.y).min(1.0)
        })
    }

    pub(crate) fn image_thumbnail(
        &mut self,
        ui: &mut egui::Ui,
        key: String,
        image: &PromptImage,
        size: egui::Vec2,
    ) -> egui::Response {
        self.show_image_thumbnail(ui, key, image, size, (256, 192))
    }

    pub(crate) fn transcript_thumbnail(
        &mut self,
        ui: &mut egui::Ui,
        key: String,
        image: &PromptImage,
    ) -> egui::Response {
        let resolution = (600, 450);
        let bounds = egui::vec2(
            ui.available_width().clamp(0.0, resolution.0 as f32),
            resolution.1 as f32,
        );
        let size = self.transcript_image_size(&key, image, bounds);
        self.show_image_thumbnail(ui, key, image, size, resolution)
            .on_hover_text(&image.name)
    }

    fn show_image_thumbnail(
        &mut self,
        ui: &mut egui::Ui,
        key: String,
        image: &PromptImage,
        size: egui::Vec2,
        resolution: (u32, u32),
    ) -> egui::Response {
        let response = self.preview_image_surface(ui, key, image, size, resolution);
        if response.clicked() {
            self.image_preview = Some(ImagePreview::new(image.clone()));
        }
        response
    }

    fn preview_image_surface(
        &mut self,
        ui: &mut egui::Ui,
        key: String,
        image: &PromptImage,
        size: egui::Vec2,
        resolution: (u32, u32),
    ) -> egui::Response {
        if !ui.is_rect_visible(egui::Rect::from_min_size(ui.next_widget_position(), size)) {
            return ui.allocate_exact_size(size, egui::Sense::hover()).1;
        }
        if !self.previews.contains_key(&key) {
            let _span = crate::render_profile::Span::new("image.preview_request");
            self.previews.insert(key.clone(), None);
            let max_texture_side = ui.ctx().input(|input| input.max_texture_side);
            self.backend
                .preview(key.clone(), image.clone(), max_texture_side, resolution);
        }
        // Every state reserves the same space. Loading a texture changes pixels,
        // never the measured transcript row or its scroll anchor.
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        match self.previews.get(&key).and_then(Option::as_ref) {
            Some(Ok(texture)) => {
                let fit = texture.size_vec2();
                let scale = (size.x / fit.x).min(size.y / fit.y).min(1.0);
                egui::Image::new(texture)
                    .paint_at(ui, egui::Rect::from_center_size(rect.center(), fit * scale));
            }
            state => {
                if state.is_none() {
                    let _bar = design::image_loading_bar(ui, rect);
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new(("test-image-loading", &key)), _bar)
                    });
                }
                let label = if state.is_some() {
                    crate::tr!("Bildvorschau nicht verfügbar")
                } else {
                    crate::tr!("Bild lädt …")
                };
                // Placeholder text must not expand short or narrow image rows.
                ui.painter()
                    .with_clip_rect(rect.intersect(ui.clip_rect()))
                    .text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        label,
                        egui::TextStyle::Body.resolve(ui.style()),
                        ui.visuals().text_color(),
                    );
            }
        }
        let response = if let Some(Err(error)) = self.previews.peek(&key).and_then(Option::as_ref) {
            response.on_hover_text(error)
        } else {
            response
        };
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::new(("test-image-surface", &key)), response.rect);
            d.insert_temp(
                egui::Id::new(("test-image-click-target", &key)),
                response.interact_rect,
            );
        });
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                ui.is_enabled(),
                crate::tr!("Bild {name} vergrößern", name = image.name),
            )
        });
        response
    }

    pub fn read(&mut self, title: &str, path: String) {
        self.read_with_method(title, "GET", path);
    }

    pub fn read_with_method(&mut self, title: &str, method: &str, path: String) {
        let id = self.next_request;
        self.next_request += 1;
        self.in_flight.insert(id);
        self.backend
            .request(id, method.into(), path.clone(), Value::Null);
        self.dialog = Some(Dialog::read(title.into(), id, path));
    }

    pub(crate) fn publication_notification_status(&self, n: &Notification) -> Option<&'static str> {
        if n.kind != "command.updated" {
            return None;
        }
        let command = self
            .snapshot
            .as_ref()
            .and_then(|s| s.commands.iter().find(|c| Some(c.id) == n.command_id));
        if command.is_some_and(command_publication_blocked)
            || n.title == "Intent: Übernahme blockiert"
        {
            Some(crate::tr!("Übernahme blockiert"))
        } else if n.title == "Intent: Übernahme noch nicht bestätigt" {
            Some(crate::tr!("Agentenlauf abgeschlossen"))
        } else {
            None
        }
    }

    pub(crate) fn notification_label(&self, n: &Notification) -> String {
        let snapshot = self.snapshot.as_deref();
        let project = n
            .project_id
            .and_then(|id| snapshot?.projects.iter().find(|p| p.id == id));
        let project_name = project.map_or("Factory", |p| p.name.as_str());
        let ticket = snapshot.and_then(|s| {
            let mut matches = s.tickets.iter().filter(|t| {
                Some(t.project_id) == n.project_id
                    && n.ticket_id.map_or_else(
                        || n.command_id.is_some() && t.execution_command == n.command_id,
                        |id| t.id == id,
                    )
            });
            let ticket = matches.next()?;
            matches.next().is_none().then_some(ticket)
        });
        let key = ticket.filter(|t| !t.key.is_empty()).map(|t| t.key.as_str());
        if let Some(status) = self.publication_notification_status(n) {
            return format!("{}: {status}", key.unwrap_or(project_name));
        }
        if n.kind == "command.updated" {
            if n.title == "Aufgabe abgeschlossen" {
                return key.map_or_else(
                    || format!("{project_name}: {}", crate::tr!("Intent abgeschlossen")),
                    |key| crate::tr!("{key} abgeschlossen", key = key),
                );
            }
        }
        if n.kind == INTENT_ATTENTION_EVENT {
            return format!(
                "{}: {}",
                key.unwrap_or(project_name),
                crate::tr!("Intent braucht Aufmerksamkeit")
            );
        }
        format!("{project_name}: {}", n.title)
    }

    pub(super) fn notification_needs_attention(&self, n: &Notification) -> bool {
        if n.read {
            return false;
        }
        match n.kind.as_str() {
            INTENT_ATTENTION_EVENT => n.ticket_id.is_some_and(|id| {
                self.snapshot
                    .as_ref()
                    .and_then(|s| s.tickets.iter().find(|t| t.id == id))
                    .is_none_or(|t| {
                        t.status.requires_attention()
                            && t.execution_command == n.command_id
                            && matches!(
                                t.status.lifecycle(),
                                TicketState::RecoveryQueued | TicketState::InProgress
                            )
                            || t.status.requires_attention()
                                && t.execution_command.is_none()
                                && t.requested_session == n.command_id
                                && matches!(
                                    t.status.lifecycle(),
                                    TicketState::Backlog | TicketState::Ready
                                )
                    })
            }),
            "scheduler.blocked" => true,
            "question.created" | "question.updated" => n.question_id.is_some_and(|id| {
                self.snapshot
                    .as_ref()
                    .and_then(|s| s.questions.iter().find(|q| q.id == id))
                    .is_none_or(|q| needs_answer(q) && visible_question(q))
            }),
            _ => false,
        }
    }
}
