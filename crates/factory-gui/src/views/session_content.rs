use super::*;

#[cfg(test)]
#[path = "../../tests/unit/views/session_loading.rs"]
mod loading_tests;

impl App {
    pub(super) fn session_content(&mut self, ui: &mut egui::Ui, index: usize) {
        let context_root = self.tabs[index].root;
        if let Some(id)=self.tabs[index].intent.filter(|id|
            self.tabs[index].intent_context_placeholder && !self.indexed_contexts.contains(id)
                && (self.intent_context_pending.contains(id) || self.intent_context_errors.contains_key(id))) {
            if self.intent_context_errors.contains_key(&id) {crate::intent_details_view::context_read(ui,self,id);}
            else {crate::skeleton::show(ui,crate::skeleton::Kind::Conversation);}
            return;
        }
        if self.session_context_loading.contains(&context_root)
            && !self.session_context_loaded.contains(&context_root) {
            crate::skeleton::show(ui, crate::skeleton::Kind::Conversation);
            return;
        }
        if !self.session_context_loaded.contains(&context_root) {
            if let Some(error) = self.session_context_errors.get(&context_root) {
                ui.colored_label(RED, error);
                if design::button(ui, egui::Button::new(crate::tr!("Erneut versuchen")), design::offline(self.online)).clicked() {
                    self.session_context_loading.insert(context_root);
                    self.backend.session_context(context_root, None);
                }
                return;
            }
        }
        let integrator = self.tabs[index].intent.filter(|_| self.tabs[index].showing_intent_integrator(self.snapshot.as_deref()));
        let integration_without_run = integrator.is_some() && self.tabs[index].phase_log == Some("integrator");
        let root = self.tabs[index].root;
        let project = self.tabs[index].project;
        let direct_id = self.tabs[index].direct_id;
        let direct = direct_id.and_then(|id|
            self.snapshot.as_ref()?.directs.iter().find(|d| d.id == id)).cloned();
        let active_questions = self.snapshot.as_ref().map(|s| s.questions.iter().filter(|q|
            question_blocks_prompt(q) && self.tabs[index].has_question(s, q)
                && !s.tickets.iter().any(|ticket| Some(ticket.id) == self.tabs[index].intent && intent_clarification(q, ticket))
        ).map(|q| self.tabs[index].question_details.get(&q.id)
            .filter(|full| full.update_seq == q.update_seq && full.state == q.state)
            .unwrap_or(q).clone()).collect::<Vec<_>>()).unwrap_or_default();
        // The single composer answers one question at a time; don't let a queued
        // answer prevent the user from answering the next open question.
        let composer_question = active_questions.iter()
            .filter(|q| crate::dialogs::session_question_fields(q).is_some())
            .min_by_key(|q| (!needs_answer(q), q.id));
        let prompt_blocked = !active_questions.is_empty() || self.snapshot.as_ref().is_some_and(|s|
            s.tickets.iter().find(|t| Some(t.id) == self.tabs[index].intent)
                .is_some_and(|t| s.questions.iter().any(|q| intent_clarification(q, t))));
        let awaiting_session = self.tabs[index].awaiting_session && integrator.is_none();
        let implementation_wait=self.tabs[index].implementation_after.is_some() && integrator.is_none();
        let waiting_intent = self.tabs[index].intent.filter(|_| awaiting_session||implementation_wait).and_then(|id| {
            let s = self.snapshot.as_deref()?;
            Some((s, self.ticket_for_view(s, id)?))
        });
        let target_started=implementation_wait&&waiting_intent.is_some_and(|(s,ticket)|
            ticket.execution_command.and_then(|id|s.commands.iter().find(|c|c.id==id))
                .is_some_and(|c|c.kind==CommandKind::RunAgent&&c.state==CommandState::Accepted));
        let implementation_followup = self.waiting_for_implementation_followup(index);
        let transition_note=if implementation_followup {
            crate::tr!("Folgeprompt eingereiht. Warte auf die Implementer-Session …")
        } else if target_started {
            crate::tr!("Der Implementierungsverlauf wird geladen. Die Diskussion bleibt sichtbar.")
        } else {crate::tr!("Die Umsetzung wird vorbereitet. Der Diskussionsverlauf bleibt sichtbar.")};
        let followup_status = waiting_intent.filter(|(_, ticket)|
            implementation_followup && ticket.status != TicketState::ImplementationQueued).map(|(s, ticket)| {
            let note = (!ticket.routing_note.is_empty() && ticket.routing_note != "Folgeprompt zur Umsetzung eingereiht.")
                .then(|| ticket.routing_note.clone());
            (task_status(s, ticket), note)
        });
        let starting = self.online && waiting_intent.is_some_and(|(s, ticket)| {
            // After a discussion handoff, task_status can still see the completed
            // discussion as the most recent command until a new one is assigned.
            let implementation_queued = self.tabs[index].implementation_after.is_some()
                && ticket.status == TicketState::ImplementationQueued && ticket.execution_command.is_none()
                && !s.scheduler_policies.iter().any(|p| p.project_id == project && !p.enabled)
                && s.runners.iter().any(|r| r.connection == ConnectionState::Online);
            matches!(ticket.status.lifecycle(), TicketState::Backlog | TicketState::Ready | TicketState::InProgress | TicketState::ReworkQueued)
                && ticket.status != TicketState::Draft && !s.projects.iter().any(|p| p.id == project && p.paused)
                && task_command(s, ticket).is_none_or(|c| !runner_offline_for_command(s, c))
                && (implementation_queued || target_started || [crate::tr!("Eingereiht"), crate::tr!("Wird vorbereitet"), crate::tr!("Wartet auf Start"),
                        crate::tr!("Orchestrator prüft"), crate::tr!("Wird gestartet")].contains(&task_status(s, ticket)))
        });
        let initial_prompt = waiting_intent.filter(|_|awaiting_session).map(|(_, ticket)| conversation::SubmittedPrompt::from_inputs(
            task_intent_source(ticket), &ticket.images, &ticket.files));
        let SessionPromptState { show_composer, send_blocked, finishing_factory_turn } =
            self.session_prompt_state(project, root, prompt_blocked);
        // Keep the draft visible but read-only when the session cannot accept prompts.
        let send_blocked = send_blocked.or(implementation_wait.then_some(transition_note))
            .or_else(|| (!show_composer).then_some(
            crate::tr!("Diese Session kann nicht fortgesetzt werden. Starte den Intent über „Jetzt implementieren“ neu.")))
            .or_else(||self.discussion_ticket(root).and_then(|ticket|design::pending(
                self.settings.pending.iter().any(|r|r.server==self.server
                    && r.path==format!("/v1/tasks/{ticket}/discussion")))));
        if finishing_factory_turn && composer_question.is_none() {
            ui.colored_label(MUTED, crate::tr!("Der laufende Factory-Prompt wird noch abgeschlossen."));
        }
        let selected = self.tabs[index].selected_execution;
        let (execution, published) = self.snapshot.as_ref().map_or((None, false), |s| {
            let execution = viewed_execution(s, root, selected);
            (execution, selected.is_none() && execution.is_some_and(|c| execution_was_published(s, c)))
        });
        let outcome = execution.and_then(|command| {
            if integration_without_run { return None; }
            let delivery = self.snapshot.as_deref().and_then(|s| s.tickets.iter()
                .filter_map(|t| t.execution_command)
                .filter_map(|id| s.commands.iter().find(|c| c.id == id))
                .find(|c| c.id != command.id && command_publication_blocked(c)
                    && publication_session_source(s, c).is_some_and(|source| source.id == command.id)));
            let shown = delivery.unwrap_or(command);
            let detail = self.tabs[index].execution_details.get(&shown.id);
            let indexed = self.snapshot.as_ref().is_some_and(|s|
                server_supports(s, factory_protocol::desktop_reads::CAPABILITY));
            // Metadata previews are never an assistant answer. Until details
            // arrive, the native archive alone is authoritative.
            if indexed && detail.is_none() { return None; }
            let shown = detail.unwrap_or(shown);
            if matches!(shown.state, CommandState::Pending | CommandState::Accepted) { return None; }
            let tab=&self.tabs[index];
            let archived = tab.archives.iter().filter(|(id,_)|tab.archive_in_phase(self.snapshot.as_deref(),**id))
                .flat_map(|(_,entries)|entries).cloned().collect::<Vec<_>>();
            conversation::execution_outcome(shown, &archived, published).map(|outcome|(shown.id,outcome))
        });
        let integration_run = integrator.filter(|_| !integration_without_run).and_then(|intent|
            execution.or_else(||self.tabs[index].phase_commands.get(&selected.unwrap_or(root)))
                .filter(|run| matches!(intent_run_stage(run),"Git Merge" | "Integrator"))
                .map(|run|(intent,run.state,intent_run_stage(run)=="Git Merge")));
        let intent_integration = integrator.and_then(|intent|self.intent_integrations.get(&intent).cloned());
        let integration_result = integrator.and_then(|intent| {
            let state = self.snapshot.as_deref().and_then(|s| self.ticket_for_view(s, intent)).map(|t| t.status);
            crate::project_merger_view::intent_result(state, intent_integration.as_deref())
        });
        let mut footer = crate::dialogs::SessionPromptFooter::default();
        footer.navigation_root=self.navigation_command(index);
        let discussion_decision=self.discussion_ticket(root).filter(|id| integrator.is_none() &&
            self.snapshot.as_ref().is_some_and(|s| s.tickets.iter().any(|t|
                t.id == *id && crate::model::discussion_turn_needs_decision(t)
                    && selected.is_none_or(|selected| t.execution_command == Some(selected)))));
        if let Some(ticket)=discussion_decision {
            let has_draft=self.session_prompts.get(&root).is_some_and(|p|
                !p.draft.prompt.trim().is_empty() || !p.draft.images.is_empty() || !p.draft.files.is_empty());
            footer.discussion=Some((root,self.discussion_blocker(root,ticket).or(
                has_draft.then_some(crate::tr!("Sende deinen Entwurf zuerst oder leere das Eingabefeld.")))));
        }
        let starting_execution = waiting_intent.and_then(|(s, ticket)| {
            let id = ticket.execution_command?;
            s.commands.iter().find(|c| c.id == id)
        });
        footer.sync_status=direct.as_ref().and_then(|d|d.checkout_sync.as_ref()).map(crate::chat_sync_view::label);
        if direct_id.is_some() {
            let status = self.direct_tab_status(index);
            footer.status = status.label.map(|label| (label, status.color));
        } else if let Some((snapshot, ticket)) = self.snapshot.as_deref().and_then(|snapshot|
            self.tabs[index].intent.and_then(|id| snapshot.tickets.iter().find(|t| t.id == id)).map(|t| (snapshot, t))) {
            if self.online && (execution.or(starting_execution)).is_some_and(|c| Some(c.id) == ticket.execution_command) {
                footer.status = implementation_startup_label(snapshot, ticket).map(|label| (label.into(), BLUE));
            }
        }
        footer.details = self.session_footer_details(execution.or(starting_execution),
            direct.as_ref().and_then(|d| d.selection.as_ref()), project, footer.status.as_ref().map(|(label, _)| label.as_ref()));
        let current = self.top_tab_status(index);
        crate::tab_activity::offline(self, index, &current).footer(&mut footer);
        // A second layout pass must not replay interaction with the question or composer.
        let passive_frame = ui.input(|input| !input.pointer.any_down()
            && input.smooth_scroll_delta == egui::Vec2::ZERO
            && input.events.iter().all(|e| matches!(e, egui::Event::PointerMoved(_) | egui::Event::MouseMoved(_))));
        let merger_tab=self.tabs[index].merger;
        let factory_agent = if merger_tab || integrator.is_some() { Some("Integrator") } else {
            execution.or_else(|| self.tabs[index].phase_commands.get(&selected.unwrap_or(root)))
                .and_then(|command| command.agent_spec.as_ref())
                .and_then(|spec| factory_core::factory_agent_name(&spec.role))
        };
        let panel_id = ui.make_persistent_id(("session-prompt", root));
        footer.interrupt_hint = crate::session_interrupt::hint(ui.ctx());
        let footer_height = crate::dialogs::SessionPromptFooter::ROW_HEIGHT + conversation::SURFACE_INSET.sum().y + 8.0;
        let previous_height = egui::containers::panel::PanelState::load(ui.ctx(), panel_id)
            .map_or(footer_height, |state| state.rect.height());
        let _panel = design::session_prompt_panel(panel_id)
                .default_height(footer_height)
                .show_inside(ui, |ui| {
                      let direct_queue = direct.as_ref().is_some_and(|d| self.snapshot.as_deref().is_some_and(|s|
                          crate::directs::durable_prompt_queue(s, d)));
                      let mut answering = composer_question.is_some();
                      if let Some(question) = composer_question.filter(|_| direct_queue) {
                          let mode = panel_id.with((question.id, "queue-while-answering"));
                          answering = !ui.ctx().data(|d| d.get_temp::<bool>(mode).unwrap_or_default());
                          let label = if answering { crate::tr!("Prompt schreiben") } else { crate::tr!("Zur Frage") };
                          if design::button(ui, egui::Button::new(label), None).clicked() {
                              answering = !answering;
                              ui.ctx().data_mut(|d| d.insert_temp(mode, !answering));
                          }
                      }
                      let direct_prompt = direct.as_ref().and_then(|direct| {
                           crate::directs::tab_controls(ui, self, index, direct,
                               if direct_queue { answering } else { prompt_blocked }, &mut footer)
                      });
                        let submitted = if let Some(question) = composer_question.filter(|_| answering) {
                           ui.push_id(root, |ui| crate::dialogs::session_question_prompt(ui, self, root, question, &mut footer));
                           direct_prompt
                       } else if let Some(agent) = factory_agent {
                          if !merger_tab {
                            egui::Frame::new().fill(design::HOVER_FILL)
                               .inner_margin(egui::Margin::symmetric(13, 11)).show(ui, |ui| {
                                   ui.set_width(ui.available_width());
                                   ui.colored_label(MUTED, crate::tr!("Der {} ist ein Factory-Agent und kann nicht direkt gesteuert werden.", agent));
                                });
                           }
                           direct_prompt
                       } else if awaiting_session && !show_composer {
                         let blocked = design::offline(self.online)
                             .unwrap_or(crate::tr!("Senden ist erst nach dem Start der OpenCode-Session möglich."));
                          ui.push_id(root, |ui| crate::dialogs::waiting_session_prompt(ui, root, &mut footer, blocked));
                          direct_prompt
                      } else if direct_id.is_none() {
                        let mut composer = self.session_prompts.remove(&root)
                            .unwrap_or_else(|| crate::dialogs::TaskDialog::session(self, project, root));
                        let submitted = ui.push_id(root, |ui| composer.show_session_prompt(ui, self, send_blocked, &mut footer)).inner;
                        self.session_prompts.insert(root, composer);
                        submitted
                    } else { direct_prompt };
                      if !merger_tab {footer.ensure_visible(ui);}
                    submitted
                });
        let new_prompt = _panel.inner;
        if let Some(action)=footer.discussion_action.take() {
            if let Some(ticket)=discussion_decision.filter(|ticket|
                self.discussion_blocker(root,*ticket).is_none() && self.session_prompts.get(&root).is_none_or(|p|
                    p.draft.prompt.trim().is_empty() && p.draft.images.is_empty() && p.draft.files.is_empty())) {
                let label=if matches!(action,DiscussionAction::Implement) {crate::tr!("Umsetzen")}
                    else {crate::tr!("Abschließen")};
                self.set_discussion_exit(root,ticket,label,action);
            }
        }
        if (previous_height - _panel.response.rect.height()).abs() > 0.5 {
            if passive_frame { ui.ctx().request_discard("keep the OpenCode composer anchored to the bottom"); }
            if !ui.ctx().will_discard() { ui.ctx().request_repaint(); }
        }
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-session-prompt-panel", root)), _panel.response.rect));
        let working = if direct_id.is_some() {
            self.direct_tab_status(index).working || self.online && (self.session_prompt_pending(index)
                || active_questions.iter().any(|q| self.question_answer_pending(q)))
        } else {
            starting || self.session_working(index, &active_questions)
                || self.tabs[index].merger && self.tabs[index].merger_prompt_request.is_some()
        };
        let mut submitted = if integrator.is_none() { self.submitted_session_prompts(index) } else { Default::default() };
        let tab = &self.tabs[index];
        if implementation_wait {
            if let Some((status, note)) = followup_status {
                ui.colored_label(MUTED, status);
                if let Some(note) = note { ui.colored_label(MUTED, note); }
            } else {
                ui.colored_label(MUTED, transition_note);
            }
        }
        let follow = tab.follow && !awaiting_session;
        let show_versions = tab.show_versions;
        let archive_loading = tab.loading.values().any(|(_, mode)| *mode == crate::backend::ArchiveRead::Latest);
        // A chat can display local delivery receipts before its first archive
        // response. Keep archive readiness independent of those rows.
        let archive_ready = tab.initialized.iter().any(|id| tab.archive_in_phase(self.snapshot.as_deref(), *id));
        let archive_failed = !tab.archive_errors.is_empty();
        let initial_read = if direct_id.is_some() {
            submitted.is_empty() && direct.as_ref().is_none_or(|d| d.root_command_id.is_some())
        } else {
            archive_loading || !awaiting_session
        };
        let history_loading = self.online && !archive_ready && !archive_failed && initial_read;
        // Initial loading replaces the document. Painting a skeleton after the
        // transcript leaves cached rows visible and interactive between its bars.
        // Keep scroll requests intact until the document can actually be shown.
        if history_loading {
            egui::Frame::new().inner_margin(conversation::SURFACE_INSET).show(ui, |ui| {
                if let Some((_, error)) = self.desktop_view_error.as_ref()
                    .filter(|(query, _)| self.backend.desktop_query_is_current(query)) {
                    ui.colored_label(RED, error);
                } else {
                    crate::skeleton::show(ui, crate::skeleton::Kind::History);
                }
            });
            if !merger_tab {footer.paint(working);}
            return;
        }
        let jump_to_end = std::mem::take(&mut self.tabs[index].scroll_to_end);
        let history_prepended = std::mem::take(&mut self.tabs[index].history_prepended);
        let tab = &self.tabs[index];
        let loading_older = tab.loading_older();
        let older = self.snapshot.as_ref().and_then(|s| tab.older_archive(s));
        let older_blocked = design::offline(self.online);
        let engineer_tab=direct.as_ref().is_some_and(|d|d.release_agent);
        let transcript_cache_id = egui::Id::new("active-prepared-transcript");
        let mut transcript_cache = ui.data_mut(|data|
            data.remove_temp::<conversation::TranscriptCache>(transcript_cache_id)).unwrap_or_default();
        let prepare_rows = || {
        let mut entries = conversation::ordered_messages(tab.archives.iter()
            .filter(|(id,_)|tab.archive_in_phase(self.snapshot.as_deref(),**id))
            .flat_map(|(id, values)| values.iter().map(move |entry| (*id, entry.clone()))),
            tab.show_versions, Some(&tab.message_positions));
        if !tab.show_versions {
            conversation::fold_turn_outcomes(&mut entries);
            conversation::fold_publication_into_footer(&mut entries, self.snapshot.as_deref());
            if let Some(snapshot) = self.snapshot.as_deref().filter(|_| integrator.is_none()) {
                conversation::restore_manual_prompt_history(&mut entries, snapshot, root);
            }
        }
        if let Some((command, ticket)) = self.snapshot.as_ref().and_then(|s| {
            let command = viewed_execution(s, root, tab.selected_execution)?;
            let ticket = s.tickets.iter().find(|t| t.execution_command == Some(command.id)
                || tab.intent == Some(t.id))?;
            Some((command, ticket))
        }).filter(|(c, _)| integrator.is_none() && c.state == CommandState::Failed
            && c.agent_spec.as_ref().is_none_or(|spec| spec.continuation.is_none())) {
            let id = agent_message_id(command.id);
            if !entries.iter().any(|(cmd, entry)| *cmd == command.id
                && (entry.message["id"] == id || entry.message["type"] == "user" || entry.message["role"] == "user"))
            {
                entries.push(initial_prompt_row(command.id, id, command.created_unix_ms,
                    task_intent_source(ticket), ticket.images.iter().map(|i| i.name.as_str())
                        .chain(ticket.files.iter().map(|f| f.name.as_str()))));
            }
        }
        // Native archive positions define conversation order. Message clocks
        // are only used to insert Factory steps, never to reorder native rows.
        let native_scripts=if (merger_tab || engineer_tab) && !show_versions {conversation::project_script_steps(&entries)} else {Vec::new()};
        let sources = integrator.map(|_| tab.intent_integrator_runs(self.snapshot.as_deref()).iter()
            .map(|run| run.id).collect());
        let mut rows = conversation::transcript_rows_for_sources(entries, self.snapshot.as_deref(), root, None,
            &tab.question_details, sources.as_ref());
        rows.retain(|row| !matches!(row, conversation::TranscriptRow::Question(q) if question_blocks_prompt(q)));
        if merger_tab {
            rows.extend(active_questions.iter().map(|q|conversation::TranscriptRow::Question((*q).clone())));
            let mut steps=crate::project_merger_view::timeline_steps(tab);
            if tab.merger_tasks.is_empty() {
                if let Some(progress)=&tab.merger_integration {steps.push(crate::project_merger_view::TimelineStep::Progress(progress.clone()));}
            }
            rows=conversation::interleave_factory_steps(rows,steps);
        } else if engineer_tab {
            let mut steps=crate::releases::engineer_steps(self,project);
            steps.extend(native_scripts);
            rows=conversation::interleave_factory_steps(rows,steps);
        }
        if integrator.is_some() {
            rows=conversation::interleave_factory_steps(rows,crate::project_merger_view::timeline_steps(tab));
        }
        rows
        };
        // Factory timelines have additional live inputs; native session rows
        // depend only on these immutable sources and presentation metadata.
        let rows = if merger_tab || engineer_tab || integrator.is_some() {
            transcript_cache = Default::default();
            std::sync::Arc::new(prepare_rows())
        } else {
            let sources = tab.archives.iter()
                .filter(|(id, _)| tab.archive_in_phase(self.snapshot.as_deref(), **id))
                .flat_map(|(id, entries)| entries.iter().map(move |entry| (*id, entry.clone())))
                .collect();
            transcript_cache.prepare(self.snapshot.as_ref(), sources, &tab.message_positions,
                &tab.question_details, (root, selected, tab.intent, tab.show_versions), prepare_rows)
        };
        let projection = transcript_cache.project(&rows, show_versions, self.snapshot.as_deref());
        ui.data_mut(|data| data.insert_temp(transcript_cache_id, transcript_cache));
        // A newly assigned Intent phase can initially contain just the queued
        // follow-up. Start at its text, not at the bottom of its attachments.
        // Resume normal end-following as soon as the phase has transcript rows.
        let show_followup_start = rows.is_empty() && active_questions.is_empty() && new_prompt.is_none()
            && self.tabs[index].intent.is_some_and(|intent| submitted.keys().any(|id|
                self.queued_session_prompts.get(&(root, *id)).is_some_and(|(ticket, execution, _)|
                    *ticket == Some(intent) && execution.is_some())));
        let follow = follow && !show_followup_start;
        let jump_to_end = jump_to_end && !show_followup_start;
        if self.tabs[index].merger {submitted.extend(crate::project_merger_view::pending_entries(self,index));}
        let restored = if submitted.is_empty() && integrator.is_none() {
            self.queued_session_entries(index)
        } else {
            vec![]
        };
        let empty = !awaiting_session && self.online && !prompt_blocked && rows.is_empty() && !working
            && (direct_id.is_none() || direct.as_ref().is_some_and(|d| d.state == factory_protocol::directs::DirectState::Open))
            && outcome.is_none() && submitted.is_empty() && restored.is_empty() && intent_integration.is_none() && integration_result.is_none()
            && integration_run.is_none();
        let list_key = integrator.map_or_else(|| format!("archive/{root}"), |ticket| format!("intent-integrator/{ticket}"));
        // VirtualList handles viewport width changes and preserves the user's
        // offset. A panel resize is not a content change requiring re-anchoring.
        let content_revision = hash_of((projection.revision, show_versions,
            ui.ctx().pixels_per_point().to_bits(), &ui.style().text_styles));
        let mut list = self.take_list(
            &list_key,
            content_revision,
        );
        // A solid scrollbar animates the available width and makes the virtual
        // list remeasure and restore its scroll position on successive frames.
        // Keep the scrollbar in the transcript's existing right inset instead.
        let scrollbar = &mut ui.style_mut().spacing.scroll;
        scrollbar.floating = true;
        scrollbar.floating_allocated_width = 0.0;
        scrollbar.floating_width = scrollbar.bar_width;
        scrollbar.dormant_handle_opacity = scrollbar.active_handle_opacity;
        let selection_id = ui.make_persistent_id(("session-transcript-selection", root, selected, show_versions));
        let mut selection = conversation::TranscriptSelection::load(ui, selection_id);
        let selecting = selection.is_some() && ui.input(|i| i.pointer.primary_down());
        let activity_layout_id = selection_id.with("activity-layout");
        let activity_layout = ui.data_mut(|d| d.remove_temp::<bool>(activity_layout_id)).unwrap_or_default();
        let scroll = conversation::transcript_scroll_area()
            .id_salt(("session-archive", root, integrator))
            .scroll_source(egui::scroll_area::ScrollSource {
                drag:false,mouse_wheel:!history_prepended,..Default::default()
            })
            .animated(!history_prepended && !jump_to_end && !selecting && !activity_layout)
            .stick_to_bottom(follow && !selecting);
        let display_rows = projection.display();
        let live_tail = projection.live_tail(&rows);
        let anchor_id = ui.make_persistent_id(("session-history-anchor", root));
        let layout_revision = content_revision;
        let layout_changed = ui.data_mut(|data| {
            let previous = data.get_temp::<u64>(anchor_id.with("layout-revision"));
            data.insert_temp(anchor_id.with("layout-revision"), layout_revision);
            previous.is_some_and(|previous| previous != layout_revision)
        });
        let prior_anchor = if (history_prepended || layout_changed && !follow && passive_frame) && !jump_to_end && !activity_layout {
            ui.data(|data| data.get_temp::<Option<(egui::Id, f32)>>(anchor_id)).flatten()
        } else { None };
        let scroll = if prior_anchor.is_some() { scroll.animated(false) } else { scroll };
        let mut next_anchor = None;
        #[cfg(test)]
        let mut row_positions = Vec::new();
        let mut load_older = false;
        let mut toggled_activity = false;
        let mut selection_delta = 0.0;
        let scroll = scroll.show_viewport(ui, |ui, viewport| {
            let visible = viewport.translate(ui.max_rect().min.to_vec2()).intersect(ui.clip_rect());
            let offset = viewport.top();
            let (retained, delta) = conversation::TranscriptSelection::update(&mut selection, ui, visible, offset);
            selection_delta = delta;
            conversation::transcript_surface(ui, visible, retained, |ui| {
            if loading_older || older.is_some() {
                load_older = conversation::older_history_control(ui, loading_older,
                    older_blocked);
            }
            if merger_tab {
                if self.snapshot.as_ref().is_some_and(|s| server_supports(s,factory_protocol::project_sync::FACTORY_MERGER_CAPABILITY)
                    && !server_supports(s,factory_protocol::project_sync::MERGER_TIMELINE_CAPABILITY)) {
                    ui.colored_label(MUTED,crate::tr!("Factory aktualisieren, um Integrationsschritte im Verlauf zu sehen."));
                }
                crate::project_merger_view::page_controls(ui,self,index);
            }
            if let Some(anchor) = prior_anchor {
                conversation::restore_history_anchor(ui, self, display_rows, show_versions, visible.top(), anchor);
            }
            if let Some(prompt) = &initial_prompt {
                prompt.show(ui, self, conversation::PENDING_PROMPT_MARKER);
                let height = conversation::line_height(ui);
                ui.add_space(height);
            }
            if merger_tab || integrator.is_some() {
                if let Some(id)=integrator {crate::intent_details_view::context_read(ui,self,id);}
                toggled_activity|=crate::project_merger_view::show_tasks(ui,self,index,&rows);
            } else {
            // The virtual list reserves unpainted history through min_height,
            // not by advancing the cursor. Give it its own layout so questions
            // and other live tail rows start after the entire reserved history.
            let _history = ui.scope(|ui| {
            list.list.ui_custom_layout(ui, display_rows.len(), |ui, index| {
                let top = ui.next_widget_position().y;
                let row = live_tail.as_ref().filter(|_| index + 1 == display_rows.len())
                    .unwrap_or(&display_rows[index]);
                #[cfg(test)]
                if let conversation::DisplayRow::Original(conversation::TranscriptRow::Message(_, entry)) = row {
                    if let Some(text) = entry.message["text"].as_str() {
                        if top >= visible.top() && top < visible.bottom() {
                            row_positions.push((text.to_owned(), top));
                        }
                    }
                }
                toggled_activity |= conversation::show_display_row(ui, self, row, show_versions, false);
                let height = conversation::line_height(ui);
                ui.add_space(height);
                if next_anchor.is_none() && ui.next_widget_position().y > visible.top() && top < visible.bottom() {
                    next_anchor = Some(conversation::history_row_anchor(ui, row, show_versions, top, visible));
                }
                1
            });
            });
            #[cfg(test)]
            ui.data_mut(|data| data.insert_temp(egui::Id::new(("test-session-history-layout", root)), _history.response.rect));
            }
            let has_tail = outcome.is_some() || !submitted.is_empty() || !restored.is_empty();
            // `execution_outcome` already requires a terminal execution. A
            // later queued prompt may animate the composer, but cannot hide
            // the preceding completed reply while its archive is arriving.
            let outcome = outcome.filter(|_| !prompt_blocked);
            // A result belongs AFTER its own provisional input, but BEFORE
            // later inputs. Snapshot and archive responses can arrive in either
            // order; never use arrival order as conversation chronology.
            let answered=outcome.as_ref().map(|(command,_)|*command);
            let preceding=submitted.iter().filter_map(|(id,(prompt,_))|
                (answered.is_some() && prompt.execution==answered).then_some(*id)).collect::<Vec<_>>();
            for id in preceding {
                let (prompt,color)=submitted.remove(&id).unwrap();
                let height=conversation::line_height(ui);
                ui.add_space(height);
                let response=ui.push_id(("submitted-prompt",id),|ui|prompt.show(ui,self,color)).inner;
                if Some(id)==new_prompt {response.scroll_to_me(Some(egui::Align::BOTTOM));}
            }
            if let Some((_,outcome)) = outcome {
                outcome.show(ui, self);
            }
            for (id, (prompt, color)) in submitted {
                let height = conversation::line_height(ui);
                ui.add_space(height);
                let response = ui.push_id(("submitted-prompt", id), |ui| prompt.show(ui, self, color)).inner;
                if Some(id) == new_prompt { response.scroll_to_me(Some(egui::Align::BOTTOM)); }
            }
            for (prompt, color) in restored {
                let height = conversation::line_height(ui);
                ui.add_space(height);
                prompt.show(ui, self, color);
            }
            for question in active_questions.iter().filter(|_|!merger_tab) {
                let height = conversation::line_height(ui);
                ui.add_space(height);
                ui.push_id(("active-question", question.id), |ui| {
                    if let Some(intent) = factory_protocol::directs::DirectIntent::from_permission(&question.external)
                        .filter(|_| needs_answer(question)) {
                        crate::directs::intent_approval(ui, self, question, &intent);
                    } else {
                        let composer = composer_question.map(|active| (root, (active.id != question.id)
                            .then_some(crate::tr!("Beantworte zuerst die andere offene Rückfrage."))));
                        conversation::question_with_composer(ui, question, Some(self), composer);
                    }
                });
            }
            let created = self.snapshot.as_ref().map(|s| s.questions.iter()
                .filter(|q| q.external.kind == QuestionKind::Permission && self.tabs[index].has_question(s, q))
                .filter_map(|q| factory_protocol::directs::DirectIntent::saved_result(&q.external))
                .collect::<Vec<_>>()).unwrap_or_default();
            for (ticket, draft) in created {
                crate::directs::saved_intent_link(ui, self, ticket, draft);
            }
            // Virtual rows already end with a blank line. The content after them
            // needs the same clearance, inside the scroll area so it follows the end.
            if has_tail || prompt_blocked {
                let height = conversation::line_height(ui);
                ui.add_space(height);
            }
            if new_prompt.is_some() || jump_to_end {
                ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
            }
            });
            if selection.is_none() {
                selection = conversation::TranscriptSelection::start(ui, visible, offset);
            }
            if selection_delta != 0.0 {
                ui.scroll_with_delta(egui::vec2(0.0, -selection_delta));
            }
            viewport.top()
        });
        if !merger_tab {footer.paint(working);}
        // Status lives inside the empty viewport without reserving layout space.
        // Background polls must not move the transcript or change its height.
        // After a failure the toast reports the retry. Don't flash the initial
        // loading indicator on and off on each automatic retry.
        if empty && !archive_failed {
            let mut status = ui.new_child(egui::UiBuilder::new()
                .max_rect(scroll.inner_rect.shrink(12.0)));
            status.set_clip_rect(ui.clip_rect().intersect(scroll.inner_rect));
            if let Some(direct) = direct.as_ref().filter(|d| d.selection.is_none() && d.state == factory_protocol::directs::DirectState::Open) {
                crate::directs::show_initial_choices(&mut status, self, index, direct);
            } else if factory_agent.is_some() || !archive_ready {
                if archive_ready {
                    status.centered_and_justified(|ui| { ui.colored_label(MUTED, crate::tr!("Noch keine Einträge.")); });
                } else {
                    conversation::loading_spinner(&status, scroll.inner_rect);
                }
            } else {
                status.centered_and_justified(|ui| { ui.colored_label(MUTED, crate::tr!("Starte mit prompten ...")); });
            }
        }
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new("test-opencode-scroll"), (scroll.id, scroll.inner_rect)));
        if toggled_activity {
            // Let the expanded group reveal its own end instead of following the transcript tail.
            self.tabs[index].follow = false;
            ui.data_mut(|d| d.insert_temp(activity_layout_id, true));
            list.list.reset();
        }
        if selection_delta != 0.0 && (scroll.state.offset.y - scroll.inner).abs() > 0.0 {
            self.tabs[index].follow = false;
            ui.ctx().request_repaint();
        }
        if history_prepended || toggled_activity || jump_to_end { selection = None; }
        ui.data_mut(|d| d.insert_temp(selection_id, selection));
        let wheel = ui.input(|input| input.raw_scroll_delta.y);
        let over_transcript = ui.ctx().pointer_hover_pos().is_some_and(|pos| scroll.inner_rect.contains(pos));
        if over_transcript && wheel>0.0 && scroll.state.offset.y<=96.0
            && older.is_some() && older_blocked.is_none() && !loading_older {
            // Read one older page on an actual upward scroll, not a background
            // frame. The existing prepend anchor keeps native rows in place.
            load_older=true;
        }
        if !awaiting_session && !toggled_activity && over_transcript
            && (wheel != 0.0 || ui.input(|input| input.pointer.any_down())) {
            self.tabs[index].follow = scroll.state.offset.y + scroll.inner_rect.height()
                >= scroll.content_size.y - 0.5;
        }
        conversation::settle_transcript_end(ui.ctx(), &scroll, self.tabs[index].follow && follow,
            passive_frame && !history_prepended && !toggled_activity && new_prompt.is_none());
        self.put_list(list_key, list);
        let next_anchor = next_anchor.map(|(key, y)| (key, y - (scroll.state.offset.y - scroll.inner)));
        ui.data_mut(|data| data.insert_temp(anchor_id, next_anchor));
        #[cfg(test)]
        ui.data_mut(|data| data.insert_temp(egui::Id::new("test-opencode-row-positions"), row_positions));
        if load_older {
            self.load_older_archive(index);
        }
        conversation::show_tool_dialog(ui.ctx(), &rows, self.online);
    }
}
