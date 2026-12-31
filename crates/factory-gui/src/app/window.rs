use super::*;

impl App {
    pub(crate) fn native_attachment_target(&self) -> Option<crate::backend::AttachmentTarget> {
        if let Some(target) = self.clipboard_image_target() {
            return Some(crate::backend::AttachmentTarget::Prompt(target));
        }
        if !self.online || self.dialog.is_some() || self.image_preview.is_some() {
            return None;
        }
        let (root, question) = self.question_attachment_target?;
        let index = self.active_tab.checked_sub(1)?;
        let tab = self.tabs.get(index)?;
        let current = self
            .snapshot
            .as_ref()?
            .questions
            .iter()
            .find(|q| q.id == question && crate::model::needs_answer(q))?;
        let visible = if crate::intent_history_view::enabled(self, index) {
            tab.intent_history
                .commands
                .get(&current.command_id)
                .map(RunnerCommand::session_root)
                .or_else(|| tab.intent.map(|intent| CommandId(intent.0)))?
        } else {
            tab.direct_id.unwrap_or(tab.root)
        };
        if root != visible
            || self.settings.pending.iter().any(|r| {
                r.server == self.server && r.path == format!("/v1/questions/{question}/answer")
            })
        {
            return None;
        }
        Some(crate::backend::AttachmentTarget::Question(question))
    }

    pub fn on_exit(&mut self, reopen: bool) {
        if let Some((language, ack)) = self.language_save.take() {
            if matches!(ack.recv_timeout(Duration::from_secs(5)), Ok(Ok(()))) {
                self.settings.language = language;
            }
        }
        self.persist_window_drafts();
        self.remember_workspace(reopen);
        if let Err(error) = self.backend.flush(self.settings.clone()) {
            eprintln!(
                "{}",
                crate::tr!(
                    "YoloForge: Desktop-Settings beim Beenden: {error:#}",
                    error = error
                )
            );
        }
    }

    /// Window teardown saves local input only; chat/Intent lifecycle belongs to
    /// explicit user actions, not to the lifetime of a native window.
    pub(crate) fn persist_window_drafts(&mut self) {
        self.remember_workspace(true);
        for (_, composer) in std::mem::take(&mut self.session_prompts) {
            composer.persist(self);
        }
        if let Some(settings) = self.factory_settings.take() {
            settings.persist(self);
        }
        if let Some(dialog) = self.dialog.take() {
            dialog.persist_drafts(self);
        }
    }

    pub fn clipboard_image_target(&self) -> Option<RequestId> {
        if self.image_preview.is_some() {
            return None;
        }
        let tab = match &self.dialog {
            Some(Dialog::Task(task)) if !task.read_only && task.request.is_none() => {
                return Some(task.id)
            }
            Some(_) => None,
            None => self
                .active_tab
                .checked_sub(1)
                .and_then(|index| self.tabs.get(index)),
        }?;
        // The rendered composer already accounts for the current phase, questions,
        // session capabilities, and completed Intent follow-ups.
        let (root, target) = self.session_attachment_target?;
        let visible = tab
            .intent
            .filter(|_| {
                self.active_tab
                    .checked_sub(1)
                    .is_some_and(|index| crate::intent_history_view::enabled(self, index))
            })
            .map(|intent| CommandId(intent.0))
            .unwrap_or(tab.direct_id.unwrap_or(tab.root));
        if !self.online || root != visible {
            return None;
        }
        self.session_prompts
            .get(&root)
            .filter(|composer| composer.id == target && composer.request.is_none())
            .map(|composer| composer.id)
    }

    pub(crate) fn poll_language_save(&mut self) {
        use std::sync::mpsc::TryRecvError;
        let result = self
            .language_save
            .as_ref()
            .and_then(|(_, rx)| match rx.try_recv() {
                Ok(result) => Some(result.is_ok()),
                Err(TryRecvError::Disconnected) => Some(false),
                Err(TryRecvError::Empty) => None,
            });
        if let Some(saved) = result {
            let (language, _) = self.language_save.take().unwrap();
            if saved {
                self.settings.language = language;
                crate::i18n::set_language(language);
                // Persist the latest drafts too, in case another write was queued while saving.
                self.settings_dirty = true;
                self.notice_success(crate::tr!("Language saved."));
            } else {
                self.notice_error(crate::tr!("Could not save language. Please try again."));
            }
        }
    }

    pub(crate) fn window_title(&self) -> Cow<'static, str> {
        let tab = self
            .active_tab
            .checked_sub(1)
            .and_then(|index| self.tabs.get(index));
        let caption = tab
            .and_then(|tab| {
                self.snapshot
                    .as_deref()
                    .and_then(|s| tab.intent_title(s))
                    .or_else(|| tab.intent_caption.clone())
            })
            .unwrap_or_else(|| WINDOW_TITLE.to_owned());
        self.settings
            .project
            .and_then(|id| self.available_projects().iter().find(|p| p.id == id))
            .map_or_else(
                || Cow::Owned(caption.clone()),
                |project| Cow::Owned(format!("{} — {caption}", project.name)),
            )
    }

    pub(crate) fn schedule_tick(&mut self, at: Instant) {
        self.next_tick = Some(self.next_tick.map_or(at, |old| old.min(at)));
    }

    pub(crate) fn next_update(&self, visible: bool) -> Option<Instant> {
        let exit = self
            .exit_after_ms
            .and_then(|ms| self.started.checked_add(Duration::from_millis(ms)));
        let screenshot = (visible && self.screenshot.is_some() && !self.screenshot_requested)
            .then(|| self.started + Duration::from_secs(3));
        let diagnostics = (self.online
            && self.active_tab == 0
            && self.page() == Page::Diagnostics
            && !self.events_loading)
            .then_some(self.next_events_poll);
        let retry = self
            .tabs
            .iter()
            .filter(|tab| self.online && self.snapshot.is_some() && !tab.awaiting_session)
            .filter_map(|tab| tab.archive_retry)
            .min();
        let delivery = self
            .settings
            .pending
            .iter()
            .filter(|r| {
                self.online
                    && r.server == self.server
                    && !self.in_flight.contains(&r.id)
                    && crate::backend::journal_reconcilable(&r.method, &r.path, &r.body)
            })
            .filter_map(|r| self.delivery_retry_after.get(&r.id).copied())
            .min();
        let toast = self
            .notices
            .iter()
            .filter(|_| visible)
            .map(|t| t.1 + Duration::from_secs(12))
            .min();
        [
            self.next_tick,
            self.settings_dirty.then_some(self.next_save),
            exit,
            screenshot,
            diagnostics,
            retry,
            delivery,
            toast,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// State progression is independent of native visibility. In particular,
    /// receiving live data and persisting drafts never require a GPU frame.
    fn tick(&mut self) {
        self.next_tick = None;
        crate::directs::leave_unused_chat(self);
        crate::i18n::set_language(self.settings.language);
        if self.local_copy_generation != self.backend.generation {
            self.local_copy_generation = self.backend.generation;
            self.local_copy_status.clear();
            for project in self
                .local_copy_error_toasts
                .keys()
                .copied()
                .collect::<Vec<_>>()
            {
                self.clear_local_copy_error(project);
            }
        }
        {
            let _span = crate::render_profile::Span::new("app.receive");
            self.receive();
        }
        // The confirmation channel shares the mailbox wake. Read it after
        // receive has rearmed notifications, so a concurrent ack cannot be lost.
        self.poll_language_save();
        crate::mcp_settings::tick(self);
        crate::project_merger_view::tick(self);
        self.load_active_workspace_context();
        self.poll_intent_phases();
        if self.snapshot.as_ref().is_some_and(|s| {
            crate::model::server_supports(s, factory_protocol::project_sync::TARGETS_CAPABILITY)
        }) {
            crate::project_sync_view::migrate_local_copy(self);
            self.backend
                .configure_local_copies(&self.server, &self.settings.local_copies);
        }
        // Delivery recovery must not depend on snapshot events: a timed-out
        // write may produce no event at all, especially on a quiet Factory.
        self.reconcile_deliveries(Instant::now(), false);
        crate::model_settings::tick(self);
        if let Some(snapshot) = &self.snapshot {
            for tab in &mut self.tabs {
                if tab.merger {
                    continue;
                }
                if let Some(caption) = tab.intent_title(snapshot) {
                    tab.intent_caption = Some(caption);
                }
                if let Some(direct) = snapshot.directs.iter().find(|direct| match tab.direct_id {
                    Some(id) => direct.id == id,
                    None => {
                        tab.intent.is_none()
                            && tab.project == direct.project_id
                            && direct.root_command_id == Some(tab.root)
                    }
                }) {
                    tab.direct_id = Some(direct.id);
                    tab.root = direct.root_command_id.unwrap_or(direct.id);
                    tab.title = crate::directs::title(snapshot, direct);
                } else if let Some(command) = snapshot
                    .commands
                    .iter()
                    .find(|c| c.session_root() == tab.root)
                {
                    tab.title = session_title(snapshot, command);
                }
            }
        }
        self.poll_tabs();
        crate::releases::poll(self);
        if self.page() == Page::Diagnostics
            && self.active_tab == 0
            && self.online
            && !self.events_loading
            && Instant::now() >= self.next_events_poll
        {
            self.events_loading = true;
            self.next_events_poll = Instant::now() + Duration::from_secs(2);
            if !self.events.initialized {
                self.backend.history(None);
            } else {
                self.backend.events(self.event_cursor);
            }
        }
    }

    fn persist_view_state(&mut self) {
        self.remember_workspace(true);
        if self.settings_dirty && Instant::now() >= self.next_save {
            self.backend.persist(self.settings.clone());
            self.settings_dirty = false;
            self.next_save = Instant::now() + Duration::from_millis(500);
        }
        self.notices
            .retain(|toast| toast.1.elapsed() < Duration::from_secs(12));
        crate::directs::leave_unused_chat(self);
    }

    pub(crate) fn update_hidden(&mut self) {
        let _span = crate::render_profile::Span::new("app.background");
        self.tick();
        self.persist_view_state();
    }

    pub fn update(&mut self, ctx: &egui::Context) {
        let preparation = crate::render_profile::Span::new("app.prepare");
        // Tiling compositors can ignore the requested minimum size. Keep controls
        // reachable even when native DPI scaling leaves fewer than 820 points.
        let native_size = ctx.content_rect().size() * ctx.zoom_factor();
        let zoom = (native_size.x / 820.0)
            .min(native_size.y / 560.0)
            .clamp(0.5, 1.0);
        if (ctx.zoom_factor() - zoom).abs() > 0.01 {
            ctx.set_zoom_factor(zoom);
        }
        self.tick();
        crate::session_interrupt::input(ctx, self);
        drop(preparation);
        {
            let _span = crate::render_profile::Span::new("app.shell");
            self.draw_shell(ctx);
        }
        let _overlays = crate::render_profile::Span::new("app.overlays");
        self.handle_file_drop(ctx);
        self.draw_dialog(ctx);
        crate::statistics::show(ctx, self);
        if self.dialog.is_none() && self.image_preview.is_none() {
            crate::releases::show_dialog(ctx, self);
        }
        if self.dialog.is_none() && self.image_preview.is_none() {
            crate::project_merger_view::load_intent_validation_log(ctx, self);
            crate::project_merger_view::load_git_log(ctx, self);
            crate::project_merger_view::show_script_dialog(ctx, self);
            crate::conversation::show_transcript_dialog(ctx);
            crate::conversation::show_file_preview(ctx, self);
        }
        crate::design::file_drop_overlay(ctx, self.native_attachment_target().is_some());
        self.persist_view_state();
        self.draw_toasts(ctx);
        if self.screenshot.is_some()
            && !self.screenshot_requested
            && self.started.elapsed() >= Duration::from_secs(3)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            self.screenshot_requested = true;
        }
        for event in ctx.input(|i| i.events.clone()) {
            if let egui::Event::Screenshot { image, .. } = event {
                if let Some(path) = self.screenshot.take() {
                    self.backend.save_screenshot(path, image);
                }
            }
        }
        if self
            .exit_after_ms
            .is_some_and(|ms| self.started.elapsed() >= Duration::from_millis(ms))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        crate::directs::leave_unused_chat(self);
    }
}

pub(crate) fn configure_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "factory-bold".into(),
        egui::FontData::from_static(include_bytes!("../../assets/DejaVuSans-Bold.ttf")).into(),
    );
    fonts.families.insert(
        egui::FontFamily::Name("factory-bold".into()),
        vec!["factory-bold".into()],
    );
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .push("phosphor".into());
    ctx.set_fonts(fonts);
    ctx.set_visuals(egui::Visuals::dark());
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(14.0, 9.0);
    style.spacing.interact_size.y = 36.0;
    style.spacing.icon_spacing = 12.0;
    // Let popup placement and the viewport limit dropdowns, not an arbitrary
    // number of rows. ComboBox's ScrollArea still handles actual overflow.
    style.spacing.combo_height = f32::INFINITY;
    // Popup Areas otherwise start at 400 pt and their ScrollArea cannot grow
    // beyond that initial size. Areas constrain this to the actual viewport.
    style.spacing.default_area_size.y = f32::INFINITY;
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    style.visuals.panel_fill = Color32::from_rgb(22, 25, 31);
    style.visuals.window_fill = Color32::from_rgb(30, 34, 42);
    style.visuals.extreme_bg_color = Color32::from_rgb(18, 21, 27);
    style.visuals.faint_bg_color = Color32::from_rgb(32, 37, 46);
    style.visuals.selection.bg_fill = Color32::from_rgb(35, 86, 142);
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(42, 48, 59);
    style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(42, 48, 59);
    style.visuals.widgets.hovered.bg_fill = crate::design::HOVER_FILL;
    style.visuals.widgets.hovered.weak_bg_fill = crate::design::HOVER_FILL;
    style.visuals.widgets.active.bg_fill = crate::design::SELECTED_FILL;
    style.visuals.widgets.active.weak_bg_fill = crate::design::SELECTED_FILL;
    style.visuals.widgets.open.bg_fill = crate::design::HOVER_FILL;
    style.visuals.widgets.open.weak_bg_fill = crate::design::HOVER_FILL;
    for widget in [
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
        &mut style.visuals.widgets.open,
    ] {
        widget.bg_stroke = egui::Stroke::NONE;
        widget.expansion = 0.0;
    }
    let divider = egui::Stroke::new(1.0_f32, crate::design::SEPARATOR_COLOR);
    style.visuals.widgets.noninteractive.bg_stroke = divider;
    style.visuals.window_stroke = divider;
    style.visuals.override_text_color = Some(Color32::from_rgb(231, 234, 240));
    style.visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(16.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(16.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, egui::FontId::proportional(27.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(13.0));
    ctx.set_style(style);
    crate::design::install_interact_cursor(ctx);
}

pub fn badge(ui: &mut egui::Ui, text: impl Into<String>, color: Color32) {
    crate::design::badge_frame(crate::design::pill_fill(color)).show(ui, |ui| {
        ui.label(RichText::new(text.into()).color(Color32::WHITE).strong());
    });
}

pub fn status_badge(ui: &mut egui::Ui, text: impl Into<String>, color: Color32) {
    crate::design::status_badge(ui, text.into(), color, true);
}

pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgb(29, 33, 41))
        .stroke(egui::Stroke::new(1.0_f32, crate::design::SEPARATOR_COLOR))
        .corner_radius(10)
        .inner_margin(20)
        .outer_margin(egui::Margin::symmetric(0, 6))
}
