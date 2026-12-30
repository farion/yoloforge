use super::*;

impl App {
    pub(super) fn session_tab(&mut self, ui: &mut egui::Ui) {
        let index = self.active_tab - 1;
        if index >= self.tabs.len() {
            self.active_tab = 0;
            return;
        }
        let intent=self.tabs[index].intent;
        if self.session_subagents(ui,index,ui.available_height()) {return;}
        if crate::intent_history_view::enabled(self,index) {
            conversation::session_surface(ui, ui.available_height(), |ui| {
                crate::intent_history_view::show(self,ui,index);
            });
            return;
        }
        let show_details = self.session_shows_intent_details(index);
        if self.tabs[index].showing_intent_integrator(self.snapshot.as_deref()) {
            crate::project_merger_view::prepare_intent(self,index);
        }
        if let Some((id, snapshot)) = intent.zip(self.snapshot.clone()) {
            if let Some(ticket) = snapshot.tickets.iter().find(|ticket| ticket.id == id).filter(|_| show_details) {
                for question in snapshot.questions.iter().filter(|q| intent_clarification(q, ticket)) {
                    ui.push_id(("intent-clarification", question.id), |ui| {
                        if let Some(title) = question.external.payload["title"].as_str() { ui.strong(title); }
                        crate::dialogs::inline_question_answer(ui, self, question);
                    });
                }
            }
        }
        if let Some(id) = intent.filter(|_| show_details) {
            self.intent_overview_tab(ui, index, id);
        } else if !crate::project_agents::intent_log(self, ui, index) {
            self.session_body(ui, index, ui.available_height());
        }
    }

    pub(super) fn session_shows_intent_details(&self, index: usize) -> bool {
        let tab = &self.tabs[index];
        tab.phase_log == Some("intent") || tab.intent.is_some_and(|id|
            self.snapshot.as_ref().and_then(|s| self.ticket_for_view(s, id)).is_some_and(|ticket| ticket.draft))
    }

    pub(super) fn intent_overview_tab(&mut self, ui: &mut egui::Ui, index: usize, id: TicketId) {
        let Some(snapshot) = self.snapshot.clone() else { return; };
        let Some(ticket) = self.ticket_for_view(&snapshot, id).cloned() else { return; };
        let payload = self.task_data(&ticket);
        conversation::session_surface(ui, ui.available_height(), |ui| {
            egui::ScrollArea::vertical().id_salt(("intent-overview", id)).auto_shrink([false, false])
                .scroll_source(egui::scroll_area::ScrollSource { drag: false, ..Default::default() })
                .show_viewport(ui, |ui, viewport| {
                    let visible = viewport.translate(ui.max_rect().min.to_vec2()).intersect(ui.clip_rect());
                    conversation::transcript_surface(ui, visible, None, |ui| {
                        crate::intent_details_view::problems(ui,self,&snapshot,&ticket);
                        conversation::transcript_text(ui, |ui| {
                            ui.strong(crate::tr!("Prompt"));
                            let line_height = conversation::line_height(ui);
                            ui.add_space(line_height);
                            if let Some(payload) = payload.as_deref() {
                                if !payload.images.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                                        for (i, image) in payload.images.iter().enumerate() {
                                            ui.push_id(i, |ui| {
                                                let detail = design::attachment_details(&image.mime, &image.data);
                                                design::attachment_preview_tile(ui, &image.name, &detail, |ui| {
                                                    self.image_thumbnail(ui, format!("intent/{id}/{}/{i}", payload.revision.0),
                                                        image, design::ATTACHMENT_SIZE - egui::Vec2::splat(8.0))
                                                });
                                            });
                                        }
                                    });
                                    ui.add_space(8.0);
                                }
                                conversation::SubmittedPrompt::new(task_intent_source(payload),
                                    payload.files.iter().map(|f| f.name.as_str()))
                                    .show(ui, self, BLUE);
                            } else if let Some((_, error)) = self.task_errors.get(&id) {
                                ui.colored_label(RED, error);
                                if self.online && ui.button(crate::tr!("Erneut versuchen")).clicked() {
                                    self.task_errors.remove(&id);
                                }
                            } else {
                                ui.colored_label(MUTED, if self.online { crate::tr!("Wird geladen …") } else { crate::tr!("Offline") });
                            }
                            ui.add_space(line_height);
                        });
                        crate::intent_details_view::settings(ui,self,index,&ticket);
                    });
                });
        });
    }

    pub(super) fn session_header(&mut self, ui: &mut egui::Ui, index: usize) {
        if let Some(snapshot) = self.snapshot.as_deref() {
            self.tabs[index].follow_phase_continuation(snapshot);
        }
        let agent_actions = crate::project_agents::session_actions(self, ui, index);
        let tab = &self.tabs[index];
        let snapshot = self.snapshot.clone();
        let full_intent = tab.intent.and_then(|id| self.task_payloads.get(&id)).cloned();
        let intent = snapshot.as_deref().and_then(|s| {
            let id = tab.intent?;
            let current = s.tickets.iter().find(|ticket| ticket.id == id);
            let ticket = full_intent.as_deref().filter(|full| current.is_none_or(|t| t.revision == full.revision)).or(current)?;
            Some((s, ticket))
        });
        let status = if self.session_prompt_transferring(index) {
            Some((std::borrow::Cow::Borrowed(crate::tr!("Nachricht wird übertragen …")), BLUE))
        } else if tab.merger {
            crate::project_sync_view::integrator_status(self, tab.project).map(|(label,color)| {
                (std::borrow::Cow::Borrowed(label),color)
            })
        } else {
            intent.map(|(s, ticket)| (
                crate::overview::intent_status_label(s, ticket), intent_wait_color(ticket.status, ticket.state_changed_unix_ms),
            ))
        };
        let status = status.as_ref().map(|(label, color)| (label.as_ref(), *color));
        let offline = intent.map(|(s,t)| crate::runner_status::Offline::intent(s,t)).unwrap_or_default();
        let accept = intent.and_then(|(s, ticket)| self.intent_accept_control(s, ticket));
        let more_action = (egui_phosphor::regular::DOTS_THREE, crate::tr!("Weitere OpenCode-Aktionen"));
        let direct = tab.direct_id.and_then(|id| snapshot.as_ref()?.directs.iter().find(|d| d.id == id)).filter(|d| !d.release_agent);
        let delete_blocked = direct.and_then(|direct| crate::directs::delete_blocker(self, snapshot.as_deref()?, direct));
        let title = tab.display_title(snapshot.as_deref()).into_owned();
        let project = snapshot.as_ref().and_then(|s| s.projects.iter().find(|p| p.id == tab.project));
        let mut go_back = false;
        let statistics_target = tab.intent.map(|id|crate::statistics::Target {kind:"intent",id:id.to_string()})
            .or_else(||tab.direct_id.map(|id|crate::statistics::Target {kind:"chat",id:id.to_string()}));
        let is_intent = tab.intent.is_some();
        let mut open_statistics = false;
        let workspace=workspace::path(self,index).map(str::to_owned);
        let mut workspace_error=None;
        let controls = page_header_row(ui, |ui| {
                let back = design::flat_icon_button(ui, egui_phosphor::regular::ARROW_LEFT, crate::tr!("Zurück"), None);
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-session-back"), back.rect));
                go_back = back.clicked();
                workspace_error=workspace::button(ui,workspace.as_deref());
                if statistics_target.is_some() && !is_intent && direct.is_none() {
                    let statistics=design::flat_icon_button(ui,egui_phosphor::regular::CHART_BAR,
                        crate::tr!("Statistik"),(!self.online).then_some(crate::tr!("Offline")));
                    open_statistics=statistics.clicked();
                    #[cfg(test)]
                    ui.data_mut(|d|d.insert_temp(egui::Id::new("test-statistics-button"),statistics.rect));
                }
                if let Some(project) = project {
                    crate::project_logo::show_logo(ui, project.logo.as_ref(), &project.name, 24.0);
                    ui.label(RichText::new(egui_phosphor::regular::CARET_RIGHT).color(MUTED));
                }
                if let Some(role) = agent_actions {
                    let [more, delete, choose] = design::session_content_header(ui, &title, [
                        (more_action.0, more_action.1, None),
                        (egui_phosphor::regular::TRASH,
                            crate::project_agents::cleanup_title(role), (!self.online).then_some(crate::tr!("Offline"))),
                        (egui_phosphor::regular::LIST_CHECKS, crate::tr!("Sessions auswählen"), None),
                    ], status, offline);
                    crate::project_agents::show_session_actions(self, ui, index, role, Some(choose), delete);
                    Some((more, None, false, false))
                } else if let Some(direct) = direct.filter(|d| d.state != factory_protocol::directs::DirectState::Archived) {
                    let archive_blocked = snapshot.as_ref().and_then(|s| crate::directs::archive_blocker(self, s, direct));
                    let [more, statistics, archive, trash] = design::session_content_header(ui, &title, [
                        (more_action.0, more_action.1, None),
                        (egui_phosphor::regular::CHART_BAR, crate::tr!("Statistik"),
                            (!self.online).then_some(crate::tr!("Offline"))),
                        (egui_phosphor::regular::BOOK, crate::tr!("Chat archivieren"), archive_blocked),
                        (egui_phosphor::regular::TRASH, crate::tr!("Chat löschen"), delete_blocked),
                    ], status, crate::tab_activity::offline(self, index, &self.direct_tab_status(index)));
                    open_statistics = statistics.clicked();
                    #[cfg(test)]
                    ui.data_mut(|d| {
                        d.insert_temp(egui::Id::new("test-statistics-button"), statistics.rect);
                        d.insert_temp(egui::Id::new("test-direct-trash"), trash.rect);
                        d.insert_temp(egui::Id::new("test-direct-archive"), (archive.rect, archive.enabled()));
                    });
                    Some((more, None, trash.clicked(), archive.clicked()))
                } else if direct.is_some() {
                    let [more, statistics, trash] = design::session_content_header(ui, &title, [
                        (more_action.0, more_action.1, None),
                        (egui_phosphor::regular::CHART_BAR, crate::tr!("Statistik"),
                            (!self.online).then_some(crate::tr!("Offline"))),
                        (egui_phosphor::regular::TRASH, crate::tr!("Chat löschen"), delete_blocked),
                    ], status, Default::default());
                    open_statistics = statistics.clicked();
                    #[cfg(test)]
                    ui.data_mut(|d| {
                        d.insert_temp(egui::Id::new("test-statistics-button"), statistics.rect);
                        d.insert_temp(egui::Id::new("test-direct-trash"), trash.rect);
                    });
                    Some((more, None, trash.clicked(), false))
                } else if is_intent && crate::intent_history_view::enabled(self,index) {
                     let ([more, statistics, jump], accept) = design::intent_history_content_header(ui, &title, [
                        (more_action.0, more_action.1, None),
                        (egui_phosphor::regular::CHART_BAR, crate::tr!("Statistik"),
                            (!self.online).then_some(crate::tr!("Offline"))),
                        (egui_phosphor::regular::LIST, crate::tr!("Zu Abschnitt springen"), None),
                    ], status, accept, offline);
                     crate::intent_history_view::navigation(self,ui,index,&jump);
                    open_statistics = statistics.clicked();
                    #[cfg(test)]
                    ui.data_mut(|d| d.insert_temp(egui::Id::new("test-statistics-button"), statistics.rect));
                    Some((more, accept, false, false))
                } else if is_intent {
                    let ([more, statistics], accept) = design::intent_content_header(ui, &title, [
                        (more_action.0, more_action.1, None),
                        (egui_phosphor::regular::CHART_BAR, crate::tr!("Statistik"),
                            (!self.online).then_some(crate::tr!("Offline"))),
                    ], status, accept, offline);
                    open_statistics = statistics.clicked();
                    #[cfg(test)]
                    ui.data_mut(|d| d.insert_temp(egui::Id::new("test-statistics-button"), statistics.rect));
                    Some((more, accept, false, false))
                } else {
                    let (_, [more], accept) = design::content_header(ui, &title, [more_action], status, accept, true, false);
                    Some((more, accept, false, false))
                }
            });
        if let Some(error)=workspace_error {
            self.project_notice(crate::app::ToastKind::Error,Some(self.tabs[index].project),error);
        }
        if go_back {
            self.active_tab = 0;
            ui.ctx().request_repaint();
            return;
        }
        if let Some((more, accept, delete, archive)) = controls {
            if let Some(direct) = direct.filter(|_| delete) {
                crate::directs::confirm_delete(self, direct);
            }
            if let Some(direct) = direct.filter(|_| archive) {
                crate::directs::confirm_archive(self, direct);
            }
            if let (Some(response), Some((_, ticket))) = (accept, intent) {
                self.handle_intent_accept(ui, ticket, response);
            }
            #[cfg(test)]
            ui.data_mut(|data| data.insert_temp(egui::Id::new("test-session-more"), more.rect));
            let menu = egui::Popup::menu(&more).show(|ui| {
                ui.set_min_width(220.0);
                self.session_more_menu(ui, index, intent)
            });
            if menu.is_some_and(|menu| menu.inner) { return; }
        }
        if let Some(target)=statistics_target.filter(|_|open_statistics) {crate::statistics::open(self,target);}
        if let Some(error) = agent_actions.and_then(|role|
            crate::project_agents::cleanup_error(self, self.tabs[index].project, role)) {
            ui.add(egui::Label::new(RichText::new(error).color(RED)).wrap());
        }
        let tab = &self.tabs[index];
        if let Some((s, ticket)) = intent.filter(|(s,_)|!server_supports(s,factory_protocol::intent_history::CAPABILITY)) {
            let mut runs = intent_runs(s, ticket);
            for command in tab.phase_commands.values() {
                if !runs.iter().any(|c|c.id==command.id) {runs.push(command);}
            }
            runs.sort_by_key(|c|(c.created_unix_ms,c.id));
            let (run, log) = self.session_run_controls(ui, s, ticket, &runs, index);
            if let Some(run) = run.cloned() {
                self.switch_intent_run(index, s, ticket.id, &run);
            }
            if let Some(log) = log { self.tabs[index].phase_log = Some(log); }
            return;
        }
        // A rendered phase row already reaches the frame edge, even if it wraps.
        ui.expand_to_include_y(ui.min_rect().bottom() + f32::from(PAGE_HEADER_PADDING));
    }

    pub(super) fn intent_details_control(&self, ui: &mut egui::Ui, ticket: TicketId, active: bool) -> bool {
        let button = ui.push_id(("intent-stage-tab", ticket, "Intent"), |ui|
            design::tab_with_icon(ui, Some(egui_phosphor::regular::LIGHTBULB),
                crate::tr!("Intent"), active, 96.0, false).0).inner;
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new(("test-session-role", "Intent")), button.rect));
        button.clicked()
    }

    pub(super) fn session_run_controls<'a>(&self, ui: &mut egui::Ui, snapshot: &Snapshot, ticket: &Ticket,
        runs: &[&'a RunnerCommand], tab_index: usize,
    ) -> (Option<&'a RunnerCommand>, Option<&'static str>) {
        let tab = &self.tabs[tab_index];
        let (root, selected) = (tab.root, tab.selected_execution);
        let mut choice = None;
        let mut log = None;
        ui.horizontal_wrapped(|ui| {
            let offline = crate::runner_status::Offline::intent(snapshot, ticket);
            let details = ticket.draft || tab.phase_log == Some("intent");
            if self.intent_details_control(ui, ticket.id, details) && !details { log = Some("intent"); }
            for role in ["Orchestrator", "Discussion", "Implementer", "Reviewer", "Integrator"] {
                let group: Vec<_> = runs.iter().copied().filter(|run| intent_run_stage(run) == role
                    || role == "Integrator" && intent_run_stage(run) == "Git Merge").collect();
                if matches!(role, "Orchestrator" | "Integrator") {
                    let enabled = !ticket.draft && (role == "Orchestrator" || !group.is_empty()
                        || self.intent_integrations.contains_key(&ticket.id)
                        || tab.showing_intent_integrator(Some(snapshot)));
                    let key = if role == "Orchestrator" { "orchestrator" } else { "integrator" };
                    let active = if role == "Integrator" { tab.showing_intent_integrator(Some(snapshot)) }
                        else { crate::project_agents::log_role(self, tab_index) == Some(key) };
                    let status = group.last().map_or_else(|| if role == "Integrator" {
                        self.integration_tab_status(ticket).unwrap_or(design::RunTabStatus::Idle)
                    } else { design::RunTabStatus::Idle }, |run|
                        self.run_tab_status(snapshot, ticket, run, &group));
                    let id = ui.make_persistent_id(("intent-stage-tab", ticket.id, role));
                     let (button, _) = ui.add_enabled_ui(enabled, |ui|
                         design::run_tab(ui, id, role, active, offline.phase(status), false, self.factory_flow.animations_enabled())).inner;
                    #[cfg(test)]
                    ui.data_mut(|data| {
                        data.insert_temp(egui::Id::new(("test-session-role", role)), button.rect);
                        data.insert_temp(egui::Id::new(("test-session-role-enabled", role)), button.enabled());
                    });
                    if button.clicked() && !active || log.is_none() && choice.is_none()
                        && role == "Integrator" && tab.phase_log == Some(key) && !group.is_empty() {
                        if let Some(run) = group.last().filter(|_| role == "Integrator") { choice = Some(*run); }
                        else { log = Some(key); }
                    }
                    continue;
                }
                let Some(latest) = group.last() else {
                    let title = match role {
                        "Discussion" => crate::tr!("Diskussion"),
                        "Implementer" => crate::tr!("Implementierung"),
                        _ => role,
                    };
                    let id = ui.make_persistent_id(("intent-stage-tab", ticket.id, role));
                    let (_button, _) = ui.add_enabled_ui(false, |ui|
                        design::run_tab(ui, id, title, false, design::RunTabStatus::Idle, false,
                            self.factory_flow.animations_enabled())).inner;
                    #[cfg(test)]
                    ui.data_mut(|data| {
                        data.insert_temp(egui::Id::new(("test-session-role", role)), _button.rect);
                        data.insert_temp(egui::Id::new(("test-session-role-enabled", role)), _button.enabled());
                    });
                    continue;
                };
                let active = tab.phase_log.is_none() && group.iter().any(|run| Some(run.id) == selected
                    || (selected.is_none() && run.session_root() == root));
                let mut attempts: Vec<&RunnerCommand> = Vec::new();
                let key = RunnerCommand::session_root;
                for run in group.iter().copied() {
                    if let Some(slot) = attempts.iter_mut().find(|prior| key(prior) == key(run)) {
                        *slot = run;
                    } else {
                        attempts.push(run);
                    }
                }
                let selected_key = group.iter().rev().find(|run| Some(run.id) == selected
                    || (selected.is_none() && run.session_root() == root)).map(|run| key(run));
                let index = attempts.iter().position(|run| Some(key(run)) == selected_key)
                    .unwrap_or_else(|| attempts.iter().position(|run| key(run) == key(latest)).unwrap());
                let label = |index: usize| match role {
                    "Discussion" => format!("{} · {}", crate::tr!("Diskussion"), timestamp(attempts[index].created_unix_ms)),
                    "Implementer" => crate::tr!("Implementierung").into(),
                    "Reviewer" => "Reviewer".into(),
                    _ => crate::tr!("Versuch {}", index + 1),
                };
                let run = attempts[index];
                let title = match role {
                    "Discussion" => crate::tr!("Diskussion").into(),
                    "Implementer" => label(index),
                    _ => role.into(),
                };
                let status = self.run_tab_status(snapshot, ticket, run, &attempts);
                let id = ui.make_persistent_id(("intent-stage-tab", ticket.id, role));
                let (tab, menu) = design::run_tab(ui, id, &title, active, offline.phase(status),
                     attempts.len() > 1, self.factory_flow.animations_enabled());
                #[cfg(test)]
                ui.data_mut(|data| {
                    data.insert_temp(egui::Id::new(("test-session-role", role)), tab.rect);
                    data.insert_temp(egui::Id::new(("test-session-role-enabled", role)), tab.enabled());
                });
                if tab.clicked() && !active {
                    choice = Some(run);
                }
                if let Some(menu) = menu {
                    let popup = egui::Popup::menu(&menu).show(|ui| {
                            for (option_index, run) in attempts.iter().copied().enumerate() {
                                let title = if matches!(role, "Implementer" | "Reviewer") {
                                    format!("{} · {}", label(option_index), timestamp(run.created_unix_ms))
                                } else {
                                    label(option_index)
                                };
                                let option = ui.selectable_label(active && option_index == index, title)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                #[cfg(test)]
                                ui.data_mut(|data| data.insert_temp(egui::Id::new(("test-session-attempt", run.id)), option.rect));
                                if option.clicked() {
                                    choice = Some(run);
                                    ui.close();
                                }
                            }
                        });
                    if let Some(popup) = popup.filter(|popup| menu.layer_id.order == popup.response.layer_id.order) {
                        ui.memory_mut(|memory| memory.areas_mut().set_sublayer(menu.layer_id, popup.response.layer_id));
                    }
                    #[cfg(test)]
                    if active {
                        ui.data_mut(|data| data.insert_temp(egui::Id::new("test-session-attempt-menu"), menu.rect));
                    }
                }
            }
        });
        (choice, log)
    }

    pub(crate) fn integration_tab_status(&self, ticket: &Ticket) -> Option<design::RunTabStatus> {
        use design::RunTabStatus::*;
        use egui_phosphor::regular::{CHECK, WARNING};
        use factory_protocol::project_sync::IntegrationStatus;
        // The Intent owns the current workflow state. A separately polled
        // integration receipt must not keep an accepted/queued Intent running.
        use factory_core::TicketState::*;
        if matches!(ticket.status, IntegrationQueued | IntegrationRetry | IntegrationAgentMerge | IntegrationCheckoutBlocked
            | IntegrationCheckoutResume | TargetMainPending | TargetMainConfirmed | WaitingAcceptance
            | Accepted | Done | MergerExhausted | LegacyFactoryConfirmed | Cancelled) {
            let color = intent_wait_color(ticket.status, ticket.state_changed_unix_ms);
            return Some(if ticket.status.pill_status() == "working" {
                if self.online { Working(BLUE) } else { Idle }
            } else {
                let label = crate::model::intent_status_label(ticket.status);
                Glyph(design::labeled_status_icon(label, color), color, label)
            });
        }
        let progress = &self.intent_integrations.get(&ticket.id)?.progress;
        Some(if progress.status == IntegrationStatus::Integrated {
            Glyph(CHECK, GREEN, crate::tr!("Abgeschlossen"))
        } else if self.online && progress.working {
            Working(BLUE)
        } else if progress.blocker.is_some() {
            Glyph(WARNING, RED, crate::tr!("Übernahme blockiert"))
        } else {
            // A finished repair is only a candidate, not an integrated result.
            design::RunTabStatus::waiting(crate::tr!("Wartet auf Übernahme"))
        })
    }

    pub(super) fn run_tab_status(&self, snapshot: &Snapshot, ticket: &Ticket, run: &RunnerCommand,
        attempts: &[&RunnerCommand]) -> design::RunTabStatus {
        use design::RunTabStatus::*;
        use crate::app::PURPLE;
        use egui_phosphor::regular::{CHECK, PAUSE, QUESTION, WARNING, X};
        let stage = intent_run_stage(run);
        let current_phase = match ticket.status.overview() {
            factory_core::IntentOverviewColumn::Orchestrator => stage == "Orchestrator",
            factory_core::IntentOverviewColumn::Implementer => matches!(stage, "Implementer" | "Discussion"),
            factory_core::IntentOverviewColumn::Validation => matches!(stage, "Reviewer" | "Integrator" | "Git Merge"),
            _ => false,
        };
        if current_phase && ticket.status.pill_status() == "technical" {
            return Glyph(egui_phosphor::regular::CLOCK,
                intent_wait_color(ticket.status, ticket.state_changed_unix_ms),
                crate::model::intent_status_label(ticket.status));
        }
        let status = session_status(snapshot, run);
        if stage == "Implementer" && status == crate::tr!("Braucht Antwort") {
            return Glyph(QUESTION, PURPLE, status);
        }
        if self.online && stage == "Implementer" && run.state == CommandState::Accepted
            && !runner_offline_for_command(snapshot,run)
            && ![crate::tr!("Pausiert"),crate::tr!("OpenCode-Turn pausiert")].contains(&status) {
            if let Some(state)=snapshot.session_states.get(&run.id) {
                use factory_protocol::interactive::InteractiveState as I;
                return match state {
                    I::NeedsInput=>Glyph(QUESTION,PURPLE,crate::tr!("Braucht Antwort")),
                    I::Delivering=>design::RunTabStatus::waiting(crate::tr!("Wartet auf Zustellung")),
                    I::WaitingTurn=>design::RunTabStatus::waiting(crate::tr!("In Warteschlange")),
                    I::Retry(_)=>design::RunTabStatus::waiting(crate::tr!("Wartet auf Runner-Rückmeldung")),
                    I::Failed=>Glyph(WARNING,RED,crate::tr!("Fehlgeschlagen")),
                    I::Idle=>Idle,
                    I::Paused=>Glyph(PAUSE,AMBER,crate::tr!("Projekt pausiert")),
                    _=>Working(BLUE),
                };
            }
        }
        if matches!(stage, "Integrator" | "Git Merge") {
            if let Some(status) = self.integration_tab_status(ticket) {
                return status;
            }
        }
        // A live attempt still belongs to this phase while an older attempt is being read.
        if self.online && attempts.iter().any(|c| {
            let matching_tabs = || self.tabs.iter().enumerate().filter(|(_, tab)| tab.intent == Some(ticket.id));
            !runner_offline_for_command(snapshot, c) && (
                matching_tabs().any(|(index, _)| self.tab_prompt_pending_for(index, c.session_root()))
                || crate::overview::agent_running(snapshot, c)
                    && c.agent_progress.as_ref().is_none_or(|p|
                        matches!(p.phase, AgentPhase::Starting | AgentPhase::Running | AgentPhase::Finalizing))
                    && (c.agent_progress.as_ref().is_some_and(|p| p.phase == AgentPhase::Finalizing)
                        || !matching_tabs().any(|(index, _)| self.session_turn_has_ended(index, c, true))))
        })
        {
            return Working(BLUE);
        }
        if stage != "Discussion" {
            if stage == "Reviewer" {
                use factory_protocol::desktop_reads::ReviewOutcome::*;
                return match self.intent_review_outcomes.get(&ticket.id).and_then(|outcomes| outcomes.get(&run.id)) {
                    Some(Approved) => Glyph(CHECK, GREEN, crate::tr!("Freigegeben")),
                    Some(NotApproved) => Glyph(X, RED, crate::tr!("Nicht freigegeben")),
                    None if run.state == CommandState::Failed => Glyph(X, RED, crate::tr!("Fehlgeschlagen")),
                    None if run.state == CommandState::Succeeded => design::RunTabStatus::waiting(crate::tr!("Wartet auf Review-Entscheidung")),
                    _ => Idle,
                };
            }
            if command_publication_blocked(run) && !review_snapshot_retry_pending(run) {
                return Glyph(WARNING, RED, crate::tr!("Übernahme blockiert"));
            }
            match run.state {
                CommandState::Succeeded => return Glyph(CHECK, GREEN, crate::tr!("Abgeschlossen")),
                CommandState::Failed => return Glyph(X, RED, crate::tr!("Fehlgeschlagen")),
                _ => {}
            }
            if stage == "Implementer" {
                if [crate::tr!("Pausiert"), crate::tr!("OpenCode-Turn pausiert"), crate::tr!("Unterbrochen")].contains(&status) {
                    return Glyph(PAUSE, AMBER, status);
                }
                if runner_offline_for_command(snapshot, run) {
                    return design::RunTabStatus::waiting(crate::tr!("Wartet auf Runner-Rückmeldung"));
                }
                if run.state == CommandState::Pending {
                    return design::RunTabStatus::waiting(status);
                }
            } else {
                return Idle;
            }
        }
        if !self.online { return Idle; }
        let root = run.session_root();
        let prompt_blocked = snapshot.questions.iter().any(|q| question_blocks_prompt(q)
            && snapshot.commands.iter().any(|c| c.id == q.command_id && c.session_root() == root));
        let prompt = self.session_prompt_state(ticket.project_id, root, prompt_blocked);
        if prompt.show_composer && prompt.send_blocked.is_none() { Promptable } else { Idle }
    }
}
