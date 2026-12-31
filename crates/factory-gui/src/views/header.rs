use super::*;

impl App {
    pub(crate) fn handle_file_drop(&mut self, ctx: &egui::Context) {
        // Consume once, including when egui performs multiple layout passes.
        let dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        if self.image_preview.is_some() {
            return;
        }
        let paths = dropped
            .iter()
            .filter_map(|file| file.path.clone())
            .collect::<Vec<_>>();
        if dropped.len() > paths.len() {
            self.notice(crate::tr!("Ein Anhang enthält keinen lokalen Dateipfad. Bitte über „Dateien/Bilder hinzufügen“ auswählen."));
        }
        if !paths.is_empty() {
            if let Some(Dialog::Task(task)) = &self.dialog {
                if task.read_only {
                    self.notice(crate::tr!("Diese Aufgabenansicht ist schreibgeschützt. Zum Anhängen einen bearbeitbaren Auftrag öffnen."));
                } else if task.request.is_none() {
                    self.backend.load_attachments(task.id, paths);
                    self.project_notice(
                        crate::app::ToastKind::Info,
                        Some(task.draft.project),
                        crate::tr!("Anhänge werden geladen …"),
                    );
                } else {
                    self.notice(crate::tr!(
                        "Diese Aufgabe wurde bereits gesendet. Bitte einen neuen Entwurf öffnen."
                    ));
                }
            } else if let Some(target) = self.native_attachment_target() {
                self.backend
                    .load_native_attachments(self.server.clone(), target, paths);
                let project = self
                    .active_tab
                    .checked_sub(1)
                    .and_then(|i| self.tabs.get(i))
                    .map(|tab| tab.project);
                self.project_notice(
                    crate::app::ToastKind::Info,
                    project,
                    crate::tr!("Anhänge werden geladen …"),
                );
            } else {
                self.notice(crate::tr!(
                    "Zum Anhängen bitte einen bearbeitbaren Aufgaben- oder Session-Prompt öffnen."
                ));
            }
        }
    }

    pub(super) fn header_connection_status(&self) -> (String, Color32) {
        if self.online {
            (crate::tr!("Verbunden").into(), GREEN)
        } else if self.connecting {
            let endpoint = url::Url::parse(&self.server).ok();
            let host = endpoint
                .as_ref()
                .and_then(url::Url::host_str)
                .unwrap_or(&self.server);
            (crate::tr!("Verbinde ... {host}", host = host), BLUE)
        } else {
            (crate::tr!("Nicht verbunden").into(), MUTED)
        }
    }

    pub(super) fn header_actions(&mut self, ui: &mut egui::Ui, budget: f32) {
        use crate::connection_info::{
            header_factory, header_personal, header_project, header_runners, HeaderItem,
        };
        let project = header_project(self);
        let project_id = project.map(|project| project.id);
        let gap = ui.spacing().item_spacing.x;
        let local_width = if project.is_some() {
            HeaderItem::MIN_WIDTH
        } else {
            0.0
        };
        let local_gap = if project.is_some() { gap } else { 0.0 };
        let available = (budget - local_gap).max(HeaderItem::MIN_WIDTH + local_width);
        let (status, color) = self.header_connection_status();
        let factory = header_factory(
            ui,
            self,
            project_id,
            &status,
            color,
            (available - local_width).min(320.0),
        );
        let personal = project.map(|project| {
            header_personal(ui, self, project, (available - factory.width()).min(155.0))
        });
        let mut width =
            factory.width() + local_gap + personal.as_ref().map_or(0.0, HeaderItem::width);
        let runners = header_runners(ui, self, project_id);
        let runner_width = runners
            .iter()
            .map(|(_, item)| item.width() + gap)
            .sum::<f32>();
        let show_runners = width + runner_width <= budget;
        if show_runners {
            width += runner_width;
        }
        let rect = ui.available_rect_before_wrap();
        let left = rect.right() - width;
        let mut actions = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("header-actions")
                .max_rect(egui::Rect::from_min_size(
                    egui::pos2(left, rect.top()),
                    egui::vec2(width, design::ICON_BUTTON_SIZE),
                ))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        let local =
            personal.map(|personal| actions.push_id("local-copy", |ui| personal.show(ui)).inner);
        let mut runner_clicked = None;
        if show_runners {
            for (id, runner) in runners.iter().rev() {
                let response = actions.push_id(id, |ui| runner.show(ui)).inner;
                if response.clicked() {
                    runner_clicked = Some(*id);
                }
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new(("test-header-runner", *id)), response.rect)
                });
            }
        }
        let connection = actions.push_id("factory", |ui| factory.show(ui)).inner;
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::new("test-header-connect"), connection.rect);
            d.insert_temp(
                egui::Id::new("test-header-local-copy"),
                local.as_ref().map(|local| local.rect),
            );
        });
        if connection.clicked() {
            self.dialog = Some(if self.connection_active() {
                Dialog::ConnectionInfo
            } else {
                Dialog::Onboarding
            });
        } else if let Some(id) = runner_clicked {
            if let Some((name, metadata)) = crate::connection_info::runner_identity(self, id) {
                crate::dialogs::RunnerEditor::open(self, id, name, metadata);
            }
        } else if let Some(project) =
            project_id.filter(|_| local.is_some_and(|local| local.clicked()))
        {
            self.dialog = Some(Dialog::local_copy(project));
        }
    }

    pub(super) fn header_logo_and_status(&mut self, ui: &mut egui::Ui) {
        let (logo_size, logo_uri, logo_bytes) = if self.settings.sidebar_collapsed {
            (
                egui::Vec2::splat(36.0),
                "bytes://yolosquarelogo.png",
                include_bytes!("../../../../assets/icons/yolosquarelogo.png").as_slice(),
            )
        } else {
            (
                egui::vec2(HEADER_LOGO_HEIGHT * (1540.0 / 558.0), HEADER_LOGO_HEIGHT).round_ui(),
                "bytes://yoloforgelogo.png",
                include_bytes!("../../../../yoloforgelogo.png").as_slice(),
            )
        };
        // The logo sits over the sidebar, so it can extend beside the tabs
        // without making the action row taller than the buttons.
        let logo_rect = egui::Rect::from_min_size(ui.available_rect_before_wrap().min, logo_size);
        self.header_actions(ui, ui.available_width() - logo_size.x.ceil() - 8.0);
        let logo = ui.interact(
            logo_rect,
            ui.make_persistent_id("header-logo"),
            egui::Sense::click(),
        );
        egui::Image::from_bytes(logo_uri, logo_bytes).paint_at(ui, logo_rect);
        logo.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                crate::tr!("Zurück zur Factory"),
            )
        });
        if logo
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(crate::tr!("Zurück zur Factory"))
            .clicked()
        {
            self.active_tab = 0;
        }
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::new("test-header-logo"), logo_rect);
            d.insert_temp(egui::Id::new("test-header-logo-uri"), logo_uri);
        });
    }

    pub(super) fn header_tabs(&mut self, ui: &mut egui::Ui) {
        use egui_phosphor::regular::{CARET_LEFT, CARET_RIGHT};

        const TAB_WIDTH: f32 = 188.0;
        type TabKey = (ProjectId, Option<TicketId>, Option<CommandId>);
        let tab_key = |tab: &crate::app::SessionTab| -> TabKey {
            (
                tab.project,
                tab.intent,
                tab.direct_id
                    .or_else(|| tab.intent.is_none().then_some(tab.root)),
            )
        };
        let state_id = ui.id().with("session-tab-strip-state");
        let delta_id = state_id.with("pending-scroll");
        ui.add_enabled_ui(self.online, |ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Max), |ui| {
                let gap = ui.spacing().item_spacing.x;
                let remaining = ui.available_width();
                let content_width = (self.tabs.len() as f32 * (TAB_WIDTH + gap) - gap).max(0.0);
                let overflow = content_width > remaining;
                let viewport_width = (remaining
                    - if overflow {
                        2.0 * (design::ICON_BUTTON_SIZE + gap)
                    } else {
                        0.0
                    })
                .max(1.0);
                let active_index = self
                    .active_tab
                    .checked_sub(1)
                    .filter(|&i| i < self.tabs.len());
                let active_key = active_index.map(|i| tab_key(&self.tabs[i]));
                let (previous_offset, previous_active, previous_width) = ui.ctx().data_mut(|d| {
                    d.get_temp::<(f32, Option<TabKey>, f32)>(state_id)
                        .unwrap_or_default()
                });
                let reveal_active =
                    active_key != previous_active || (viewport_width - previous_width).abs() > 1.0;
                // Pixel scrolling deliberately does not snap to tab boundaries. Partial
                // tabs at the edges make the strip's continuation visible.
                let step = (viewport_width * 0.65).max(40.0);
                let mut delta = ui
                    .ctx()
                    .data_mut(|d| d.remove_temp::<f32>(delta_id))
                    .unwrap_or(0.0);
                if overflow
                    && design::icon_button(
                        ui,
                        CARET_LEFT,
                        crate::tr!("Tabs nach links"),
                        design::offline(self.online).or((previous_offset <= 0.5)
                            .then_some(crate::tr!("Keine weiteren Tabs links."))),
                    )
                    .clicked()
                {
                    delta += step;
                }
                let mut close = None;
                let scroll = ui
                    .allocate_ui_with_layout(
                        egui::vec2(viewport_width, design::SECTION_TAB_HEIGHT),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            // Use the normal vertical wheel as well as horizontal trackpad gestures.
                            ui.style_mut().always_scroll_the_only_direction = true;
                            egui::ScrollArea::horizontal()
                                .id_salt("session-tab-strip")
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .auto_shrink([false, true])
                                .max_width(viewport_width)
                                .show(ui, |ui| {
                                    if delta != 0.0 {
                                        ui.scroll_with_delta(egui::vec2(delta, 0.0));
                                    }
                                    ui.horizontal(|ui| {
                                        for (index, tab) in self.tabs.iter().enumerate() {
                                            let status = self.top_tab_status(index);
                                            ui.push_id(tab_key(tab), |ui| {
                                                let title =
                                                    tab.display_title(self.snapshot.as_deref());
                                                let (response, closed) = design::session_tab(
                                                    ui,
                                                    status,
                                                    &title,
                                                    self.active_tab == index + 1,
                                                    TAB_WIDTH,
                                                    design::offline(self.online),
                                                    self.factory_flow.animations_enabled(),
                                                );
                                                #[cfg(test)]
                                                ui.ctx().data_mut(|d| {
                                                    d.insert_temp(
                                                        egui::Id::new((
                                                            "test-header-tab",
                                                            index + 1,
                                                        )),
                                                        (
                                                            response.rect,
                                                            self.active_tab == index + 1,
                                                        ),
                                                    )
                                                });
                                                if reveal_active && Some(index) == active_index {
                                                    response.scroll_to_me(None);
                                                }
                                                if response.clicked() {
                                                    self.active_tab = index + 1;
                                                }
                                                if closed {
                                                    close = Some(index);
                                                }
                                            });
                                        }
                                    });
                                })
                        },
                    )
                    .inner;
                let max_offset = (scroll.content_size.x - scroll.inner_rect.width()).max(0.0);
                if overflow
                    && design::icon_button(
                        ui,
                        CARET_RIGHT,
                        crate::tr!("Tabs nach rechts"),
                        design::offline(self.online)
                            .or((scroll.state.offset.x >= max_offset - 0.5)
                                .then_some(crate::tr!("Keine weiteren Tabs rechts."))),
                    )
                    .clicked()
                {
                    // The right control is painted after the strip; apply its request
                    // inside the scroll area on the next frame.
                    ui.ctx().data_mut(|d| d.insert_temp(delta_id, -step));
                    ui.ctx().request_repaint();
                }
                if let Some(index) = close {
                    self.close_tab(index);
                }
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        state_id,
                        (scroll.state.offset.x, active_key, viewport_width),
                    )
                });
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new("test-header-tab-scroll"),
                        (
                            scroll.inner_rect,
                            scroll.content_size.x,
                            scroll.state.offset.x,
                        ),
                    )
                });
            })
        });
    }

    pub(crate) fn top_tab_status(&self, index: usize) -> design::SessionTabStatus {
        if self.tabs[index].direct_id.is_some() {
            return self.direct_tab_status(index);
        }
        let status = crate::tab_activity::status(self, index)
            .unwrap_or_else(|| self.header_tab_status(index));
        crate::tab_activity::offline(self, index, &status).tab(status)
    }

    pub(super) fn intent_header_status(
        &self,
        snapshot: &Snapshot,
        ticket: &Ticket,
        run: Option<&RunnerCommand>,
    ) -> design::SessionTabStatus {
        use design::RunTabStatus::*;
        let label = task_display_status(snapshot, ticket);
        let color = intent_wait_color(ticket.status, ticket.state_changed_unix_ms);
        if ticket.status.pill_status() != "working" {
            return design::SessionTabStatus {
                label: Some(label.into()),
                glyph: design::labeled_status_icon(label, color),
                color,
                working: false,
            };
        }
        use factory_protocol::desktop_reads::TabSessionStatus;
        if !self.online {
            return crate::tab_activity::session_status(TabSessionStatus::Working, false);
        }
        if let Some(step) = implementation_startup_label(snapshot, ticket) {
            return crate::directs::activity(step, BLUE, true);
        }
        let phase = run.map_or(Idle, |run| {
            self.run_tab_status(snapshot, ticket, run, &[run])
        });
        match phase {
            Working(color) => design::SessionTabStatus {
                label: Some(label.into()),
                glyph: design::status_icon(color),
                color,
                working: true,
            },
            // A completed phase is history while the Intent workflow is active.
            Glyph(_, color, _) if color == GREEN => crate::directs::activity(label, BLUE, true),
            Glyph(glyph, color, label) => design::SessionTabStatus {
                label: Some(label.into()),
                glyph,
                color,
                working: false,
            },
            Promptable | Idle => crate::directs::activity(label, BLUE, true),
        }
    }

    /// Directs (including the Project Engineer) show the same current-turn
    /// status in the tab and at the composer. The archive marker tracks prompt
    /// delivery, not whether the session is executing a turn.
    pub(super) fn direct_tab_status(&self, index: usize) -> design::SessionTabStatus {
        let status = self.direct_tab_activity(index);
        crate::tab_activity::offline(self, index, &status).tab(status)
    }

    fn direct_tab_activity(&self, index: usize) -> design::SessionTabStatus {
        use crate::directs::activity;
        use factory_protocol::desktop_reads::TabSessionStatus::*;
        let tab = &self.tabs[index];
        if !self.online {
            return activity(crate::tr!("Keine Verbindung zur Factory."), AMBER, false);
        }
        if self.tab_prompt_pending(index) {
            return activity(crate::tr!("Wird gesendet …"), BLUE, true);
        }
        if let Some(status) = crate::tab_activity::direct_status(self, index) {
            return status;
        }
        let Some((s, direct)) = self
            .snapshot
            .as_deref()
            .and_then(|s| Some((s, s.directs.iter().find(|d| Some(d.id) == tab.direct_id)?)))
        else {
            return match crate::tab_activity::session(self, index) {
                Some(Queued) => activity(crate::tr!("Antwort wird vorbereitet …"), BLUE, true),
                Some(Working) => activity(crate::tr!("Antwort entsteht …"), BLUE, true),
                Some(Idle | Done) => activity(crate::tr!("Bereit"), crate::app::PURPLE, false),
                Some(NeedsAnswer) => activity(
                    crate::tr!("Deine Antwort erforderlich"),
                    crate::app::PURPLE,
                    false,
                ),
                Some(other) => crate::tab_activity::session_status(other, self.online),
                None => activity(crate::tr!("Session wird geladen …"), MUTED, false),
            };
        };
        self.direct_current_activity(s, direct, Some(index))
    }

    pub(crate) fn direct_current_activity(
        &self,
        s: &Snapshot,
        direct: &factory_protocol::directs::Direct,
        index: Option<usize>,
    ) -> design::SessionTabStatus {
        self.direct_current_activity_status(s, direct, index)
    }

    pub(super) fn direct_current_activity_status(
        &self,
        s: &Snapshot,
        direct: &factory_protocol::directs::Direct,
        index: Option<usize>,
    ) -> design::SessionTabStatus {
        let sending = index.is_some_and(|index| self.tab_prompt_pending(index));
        if self.online && !sending {
            if let Some(status) =
                index.and_then(|index| crate::tab_activity::direct_status(self, index))
            {
                return status;
            }
        }
        // Legacy server fallback uses command/queue facts, never whichever
        // transcript happens to be loaded in the active view.
        let current = crate::directs::status(s, direct, self.online, sending, false);
        if self.online
            && !sending
            && current.color == GREEN
            && self
                .queued_session_prompts
                .iter()
                .any(|((root, _), (_, execution, _))| {
                    (*root == direct.id || Some(*root) == direct.root_command_id)
                        && (execution.is_none() || *execution != direct.current_command_id)
                })
        {
            return crate::directs::activity(crate::tr!("Antwort wird vorbereitet …"), BLUE, true);
        }
        current
    }

    pub(super) fn header_tab_status(&self, index: usize) -> design::SessionTabStatus {
        use egui_phosphor::regular::{
            ARROW_RIGHT, CHECK, CLOCK, QUESTION, TERMINAL_WINDOW, WARNING,
        };

        let tab = &self.tabs[index];
        let mut status = design::SessionTabStatus {
            label: None,
            glyph: TERMINAL_WINDOW,
            color: MUTED,
            working: false,
        };
        let Some(s) = self.snapshot.as_deref() else {
            return status;
        };
        if let Some(ticket) = tab.title_intent(s).filter(|_| tab.intent.is_some()) {
            return self.intent_header_status(
                s,
                ticket,
                crate::tab_activity::current_run(s, ticket),
            );
        }
        let execution = viewed_execution(s, tab.root, tab.selected_execution);
        let execution_status = execution.map(|command| session_status(s, command));
        let label = tab
            .title_intent(s)
            .map(|ticket| task_display_status(s, ticket))
            .or(execution_status);
        status.label = label.map(Into::into);
        status.color = tab.title_intent(s).map_or_else(
            || label.map_or(MUTED, pill_status_color),
            |ticket| intent_wait_color(ticket.status, ticket.state_changed_unix_ms),
        );
        status.working = self.online
            && execution.is_some_and(|command| crate::overview::agent_running(s, command))
            && self.session_working(
                index,
                s.questions
                    .iter()
                    .filter(|q| question_blocks_prompt(q) && tab.has_question(s, q)),
            );
        if let Some(ticket) = tab.title_intent(s) {
            status.working &= ticket.status.pill_status() == "working";
            status.glyph = design::labeled_status_icon(label.unwrap_or_default(), status.color);
            return status;
        }
        let question = [
            crate::tr!("Braucht Antwort"),
            crate::tr!("Diskussion: Antwort benötigt"),
        ];
        status.glyph = if !status.working
            && (label.is_some_and(|s| question.contains(&s))
                || execution_status.is_some_and(|s| question.contains(&s)))
        {
            if !label.is_some_and(|s| question.contains(&s)) {
                status.label = execution_status.map(Into::into);
            }
            status.color = crate::app::PURPLE;
            QUESTION
        } else if label == Some(crate::tr!("Diskussion: Entscheidung benötigt")) {
            ARROW_RIGHT
        } else if status.color == RED || status.color == AMBER {
            WARNING
        } else if label
            .is_some_and(|s| [crate::tr!("Abgeschlossen"), crate::tr!("Fertig")].contains(&s))
        {
            CHECK
        } else if execution.is_some_and(|c| c.state == CommandState::Pending) {
            CLOCK
        } else {
            TERMINAL_WINDOW
        };
        status
    }
}
