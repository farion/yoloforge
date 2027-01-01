use super::*;

impl App {
    pub(super) fn receive_notifications(
        &mut self,
        result: Result<NotificationPage, String>,
        append: bool,
    ) {
        match result {
            Ok(page) => {
                if !append {
                    if self.notifications_initialized {
                        let latest = self.latest_notification;
                        for n in page.entries.iter().rev().filter(|n| n.id > latest) {
                            if !self.notification_needs_attention(n) {
                                continue;
                            }
                            let label = self.notification_label(n);
                            self.project_notice(ToastKind::Action, n.project_id, label);
                        }
                    }
                    self.latest_notification = self
                        .latest_notification
                        .max(page.entries.first().map_or(0, |n| n.id));
                    self.notifications_initialized = true;
                    // Keep already loaded older pages, refresh changed read flags in the head.
                    let min = page.entries.last().map_or(u64::MAX, |n| n.id);
                    self.notifications.retain(|n| n.id < min);
                    self.notifications.splice(0..0, page.entries);
                } else {
                    for n in page.entries {
                        if !self.notifications.iter().any(|v| v.id == n.id) {
                            self.notifications.push(n);
                        }
                    }
                }
                self.unread = page.unread;
                if self.show_unread_notifications && !self.unread_notifications_loading {
                    self.unread_notifications_loading = true;
                    self.backend.unread_notifications(None);
                }
                if append || self.notifications.len() <= 100 {
                    self.notification_before = page.next_before;
                }
                self.notification_error = None;
            }
            Err(e) => {
                if self.notification_error.as_ref() != Some(&e) {
                    self.record_gui_log(Severity::Error, e.clone());
                    self.notice_error(crate::tr!(
                        "Benachrichtigungen konnten nicht geladen werden."
                    ));
                }
                self.notification_error = Some(e);
            }
        }
    }

    pub(super) fn attachment_task(
        &mut self,
        target: RequestId,
    ) -> Option<&mut crate::dialogs::TaskDialog> {
        match &mut self.dialog {
            Some(Dialog::Task(task))
                if !task.read_only && task.id == target && task.request.is_none() =>
            {
                Some(task.as_mut())
            }
            _ => self
                .session_prompts
                .values_mut()
                .find(|task| task.id == target && task.request.is_none())
                .map(|task| task.as_mut()),
        }
    }

    pub(super) fn receive_attachment(
        &mut self,
        target: RequestId,
        result: Result<InputAttachment, String>,
    ) {
        match result {
            Ok(attachment) => {
                let dialog_task = match &mut self.dialog {
                    Some(Dialog::Task(task))
                        if !task.read_only && task.id == target && task.request.is_none() =>
                    {
                        Some(task.as_mut())
                    }
                    _ => None,
                };
                let session_prompt = dialog_task.is_none();
                let task = dialog_task.or_else(|| {
                    self.session_prompts
                        .values_mut()
                        .find(|task| task.id == target && task.request.is_none())
                        .map(|task| task.as_mut())
                });
                if let Some(task) = task {
                    match attachment {
                        InputAttachment::Image(v) => task.draft.images.push(v),
                        InputAttachment::ClipboardImage { jpeg, original } => {
                            task.draft.add_clipboard_image(jpeg, original);
                        }
                        InputAttachment::File(v) => task.draft.files.push(v),
                    }
                    let error = validate_images(&task.draft.images)
                        .and_then(|()| validate_files(&task.draft.files).map_err(str::to_string))
                        .err();
                    let project = task.draft.project;
                    if !session_prompt {
                        task.error = error.clone();
                    }
                    task.dirty = true;
                    task.refocus_prompt();
                    if let Some(error) = error.filter(|_| session_prompt) {
                        self.project_notice(ToastKind::Error, Some(project), error);
                    }
                } else {
                    self.notice(crate::tr!("Anhang gehört zu einem anderen oder bereits gesendeten Entwurf und wurde nicht übernommen."));
                }
            }
            Err(e) => self.notice_error(e),
        }
    }

    pub(super) fn receive_question_clipboard(
        &mut self,
        server: String,
        question: QuestionId,
        jpeg: PromptImage,
        original: PromptImage,
    ) {
        if self.settings.pending.iter().any(|request| {
            request.server == server && request.path == format!("/v1/questions/{question}/answer")
        }) || !self.snapshot.as_ref().is_some_and(|snapshot| {
            snapshot
                .questions
                .iter()
                .any(|item| item.id == question && crate::model::needs_answer(item))
        }) {
            return;
        }
        let Some(draft) = self
            .settings
            .question_drafts
            .iter_mut()
            .find(|draft| draft.server == server && draft.question == question)
        else {
            return;
        };
        draft.images.push(jpeg);
        if let Err(error) = validate_images(&draft.images) {
            draft.images.pop();
            self.notice_error(error);
            return;
        }
        draft
            .clipboard_images
            .push(crate::persistence::ClipboardImageAlternative {
                index: draft.images.len() - 1,
                image: original,
                original_selected: false,
            });
        self.settings_dirty = true;
    }

    pub(super) fn receive_preview(
        &mut self,
        key: String,
        result: Result<egui::ColorImage, String>,
    ) {
        let _span = crate::render_profile::Span::new("image.texture_upload");
        // A completion must not resurrect an evicted request or
        // evict a currently visible texture. Fixed preview geometry
        // also means no virtual-list invalidation is necessary.
        let Some(slot) = self.previews.peek_mut(&key) else {
            return;
        };
        let max_texture_side = self.backend.context().input(|input| input.max_texture_side);
        let result = result.and_then(|pixels| {
            if pixels.width() <= max_texture_side && pixels.height() <= max_texture_side {
                Ok(pixels)
            } else {
                Err(
                    crate::tr!("Bildvorschau überschreitet die maximale Texturgröße des Geräts.")
                        .into(),
                )
            }
        });
        *slot = Some(result.map(|pixels| {
            self.backend
                .context()
                .load_texture(key, pixels, egui::TextureOptions::LINEAR)
        }));
    }

    pub(super) fn receive_local_runners(&mut self, report: crate::local_runners::Report) {
        use crate::local_runners::{Outcome, Report};
        let Report { runners, outcome } = report;
        crate::model_settings::claude_runner_result(self, &outcome);
        self.local_runners_busy = false;
        let restart = self.restarting_runner.take();
        self.restoring_local_runners = false;
        if let Some(mut runners) = runners {
            for runner in &mut runners {
                if runner.removing || runner.removed {
                    continue;
                }
                if runner.startup.is_none() && restart != Some(runner.id) {
                    runner.startup = self
                        .local_runners
                        .iter()
                        .find(|old| old.id == runner.id && old.server == runner.server)
                        .and_then(|old| old.startup.clone());
                }
                if let Some(crate::local_runners::Startup::Waiting { previous_seen, .. }) =
                    &mut runner.startup
                {
                    *previous_seen = self
                        .snapshot
                        .iter()
                        .flat_map(|s| &s.runners)
                        .find(|r| r.id == runner.id)
                        .map(|r| r.last_seen_unix_ms);
                }
            }
            self.local_runners = runners;
        }
        if let (Some(id), Outcome::Failed { diagnostic, .. }) = (restart, &outcome) {
            if let Some(runner) = self.local_runners.iter_mut().find(|r| r.id == id) {
                runner.startup = Some(crate::local_runners::Startup::Failed(diagnostic.clone()));
            }
        }
        if let Some(snapshot) = self.snapshot.as_ref().filter(|_| self.online) {
            crate::local_runners::reconcile(
                &mut self.local_runners,
                &self.server,
                &snapshot.runners,
            );
        }
        match outcome {
            Outcome::ClaudeConsentSaved(message) => {
                self.restore_local_runners_at = Some(Instant::now());
                self.notice(message);
            }
            Outcome::Finished(Some(message)) | Outcome::Waiting(message) => self.notice(message),
            Outcome::Finished(None) => {}
            Outcome::RetryRestore { server } => {
                if self.server == server && self.backend.is_connected() {
                    self.restore_local_runners_at = Some(Instant::now() + Duration::from_secs(5));
                }
            }
            Outcome::Failed {
                diagnostic,
                message,
            } => {
                let message = message.unwrap_or_else(|| diagnostic.clone());
                self.action_errors
                    .push((crate::overview::now_ms(), diagnostic));
                if self.action_errors.len() > 50 {
                    self.action_errors.remove(0);
                }
                self.notice_error(message);
            }
        }
    }

    pub(super) fn receive_local(
        &mut self,
        result: Result<crate::persistence::LocalConnection, String>,
    ) {
        match result {
            Ok(c) => {
                let runner_error = c.runner_error;
                if let Some(progress) = &mut self.local_startup {
                    progress.advance(crate::local_startup::Step::Connection);
                    progress.runner_warning = runner_error
                        .as_ref()
                        .map(|error| {
                            crate::local_runners::local_factory_runner_notice(error).to_owned()
                        })
                        .or_else(|| {
                            (!c.runner_ready).then(|| {
                                crate::tr!(
                                    "Runner wird nach der Verbindung automatisch weiter gestartet."
                                )
                                .into()
                            })
                        });
                }
                if let Err(e) =
                    self.connect_with_credential(c.server, c.token, Some(c.credential_file))
                {
                    if let Some(progress) = &mut self.local_startup {
                        progress.fail(e.clone());
                    }
                    self.notice_error(e);
                } else {
                    if self.local_startup.is_none() {
                        self.dialog = None;
                    }
                    if let Some(error) = runner_error {
                        let message = crate::local_runners::local_factory_runner_notice(&error);
                        self.action_errors.push((crate::overview::now_ms(), error));
                        if self.action_errors.len() > 50 {
                            self.action_errors.remove(0);
                        }
                        self.notice_error(message);
                    }
                }
            }
            Err(e) => {
                self.local_startup
                    .get_or_insert_with(Default::default)
                    .fail(e.clone());
                self.notice_error(e);
            }
        }
    }
}
