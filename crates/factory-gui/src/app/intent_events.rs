use super::*;

impl App {
    pub(super) fn receive_task_payload(&mut self, id: TicketId, revision: Revision, request: u64, result: Result<Ticket, String>) {
                    if self.task_loading.get(&id) != Some(&request) {
                        return;
                    }
                    self.task_loading.remove(&id);
                    match result {
                        Ok(ticket)
                            if ticket.revision == revision
                                && self.snapshot.as_ref().is_some_and(|s| {
                                    s.tickets
                                        .iter()
                                        .any(|t| t.id == id && t.revision == revision)
                                }) =>
                        {
                            self.task_errors.remove(&id);
                            self.remember_task_payload(ticket);
                        }
                        Ok(_) => {
                            self.task_errors.insert(id, (revision, crate::tr!("Aufgabe während des Ladens geändert. Aktuellen Stand prüfen und erneut laden.").into()));
                        }
                        Err(error) => {
                            self.task_errors.insert(id, (revision, error));
                        }
                    }
                }

    pub(super) fn receive_intent_context(&mut self, id: TicketId, result: Result<factory_protocol::desktop_reads::IntentContext,String>) {
                    self.intent_context_pending.remove(&id);
                    match result {
                        Ok(context) => {
                            self.intent_review_outcomes.entry(id).or_default().extend(context.review_outcomes);
                            if let Some(integration) = context.integration {
                                self.intent_integrations.insert(id,std::sync::Arc::new(integration));
                            }
                            self.offline_restart_revisions.remove(&id);
                            if context.runner_offline { self.offline_restart_revisions.insert(id, context.intent.revision); }
                            let phases=context.commands.clone();
                            self.session_context_loaded.extend(context.commands.iter().map(RunnerCommand::session_root));
                            if let Some(next)=context.next_before { self.intent_context_next.insert(id,next); }
                            else { self.intent_context_next.remove(&id); }
                            if let Some(snapshot)=&mut self.snapshot {
                                let snapshot=std::sync::Arc::make_mut(snapshot);
                                snapshot.intent_problems.retain(|problem| problem.ticket_id != id);
                                snapshot.intent_problems.extend(context.problem);
                                if !snapshot.tickets.iter().any(|t|t.id==context.intent.id && t.revision.0>context.intent.revision.0) {
                                    snapshot.tickets.retain(|t| t.id!=context.intent.id);
                                    snapshot.tickets.push(context.intent.list_ticket());
                                }
                                for command in context.commands {
                                    if snapshot.commands.iter().any(|c|c.id==command.id
                                        && matches!(c.state,CommandState::Succeeded|CommandState::Failed)
                                        && matches!(command.state,CommandState::Pending|CommandState::Accepted)) {continue;}
                                    snapshot.commands.retain(|c| c.id!=command.id);
                                    snapshot.commands.push(command);
                                }
                                snapshot.commands.sort_by_key(|c|(c.created_unix_ms,c.id));
                                for stream in context.streams {
                                    snapshot.streams.retain(|w| w.id!=stream.id);
                                    snapshot.streams.push(stream);
                                }
                                for question in context.questions {
                                    snapshot.questions.retain(|q| q.id!=question.id);
                                    snapshot.questions.push(question);
                                }
                            }
                            self.indexed_contexts.insert(id);
                            if let Some((_,execution,details))=self.opening_indexed_intent.filter(|(ticket,_,_)| *ticket==id) {
                                self.opening_indexed_intent=None;
                                self.finish_open_intent(id,execution,details);
                            }
                            for tab in self.tabs.iter_mut().filter(|tab|tab.intent==Some(id)) {
                                tab.remember_phases(phases.clone());
                            }
                        }
                        Err(error) => {
                            if let Some((_, execution, details)) = self.opening_indexed_intent.filter(|(ticket, _, _)| *ticket == id) {
                                self.opening_indexed_intent=None;
                                // The selected Intent can use the compact view and read its
                                // transcript independently of the additional phase history.
                                let can_open = !self.confirmed_intent_deletions.contains(&id) && self.snapshot.as_ref().is_some_and(|snapshot| {
                                    self.ticket_for_view(snapshot, id).is_some_and(|ticket|
                                        execution.is_none() || Self::intent_tab_command(snapshot, ticket, execution).is_some())
                                });
                                if !can_open || !self.finish_open_intent(id, execution, details) {
                                    self.notice_error(crate::tr!("Intent-Daten konnten nicht geladen werden. Kachel erneut öffnen, um es noch einmal zu versuchen."));
                                }
                            }
                             self.record_gui_log(Severity::Error, format!("Intent context {id}: {error}"));
                        }
                    }
                }

    pub(super) fn receive_intent_phase_refresh(&mut self, id: TicketId, result: Result<Box<factory_protocol::desktop_reads::IntentContext>,String>) {
                    if self.tabs.iter().any(|tab|tab.intent==Some(id)) {
                        match result {
                            Ok(context) => {
                                self.intent_review_outcomes.entry(id).or_default().extend(context.review_outcomes);
                                // Activity and execution detail refreshes read the
                                // snapshot, not only the phase navigation cache.
                                // A finished command cannot become active again
                                // through a delayed context response.
                                let phases = context.commands.into_iter().map(|command| {
                                    let Some(snapshot) = self.snapshot.as_mut() else { return command; };
                                    let snapshot = std::sync::Arc::make_mut(snapshot);
                                    if let Some(current) = snapshot.commands.iter_mut().find(|c| c.id == command.id) {
                                        if matches!(current.state, CommandState::Pending | CommandState::Accepted)
                                            || matches!(command.state, CommandState::Succeeded | CommandState::Failed) {
                                            *current = command;
                                        }
                                        current.clone()
                                    } else {
                                        snapshot.commands.push(command.clone());
                                        command
                                    }
                                }).collect::<Vec<_>>();
                                if let Some(snapshot) = &mut self.snapshot {
                                    std::sync::Arc::make_mut(snapshot).commands.sort_by_key(|c| (c.created_unix_ms, c.id));
                                }
                                for tab in self.tabs.iter_mut().filter(|tab| tab.intent == Some(id)) {
                                    tab.remember_phases(phases.iter().cloned());
                                }
                                if let Some(integration) = context.integration {
                                    self.intent_integrations.insert(id,std::sync::Arc::new(integration));
                                } else {self.intent_integrations.remove(&id);}
                            }
                             Err(error) => self.record_gui_log(Severity::Error, format!("Intent phases {id}: {error}")),
                        }
                    }
                }
}
