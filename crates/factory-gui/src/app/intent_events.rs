use super::*;

impl App {
    pub(super) fn receive_live_intent(&mut self, event: &factory_protocol::FactoryEvent) {
        let Ok(row) = serde_json::from_value::<factory_protocol::desktop_reads::IntentRow>(
            event.payload["intent"].clone(),
        ) else {
            return;
        };
        if row.id.to_string() != event.aggregate_id {
            return;
        }
        let Some(snapshot) = &mut self.snapshot else {
            return;
        };
        let Some(index) = snapshot.tickets.iter().position(|ticket| {
            ticket.id == row.id
                && ticket.project_id == row.project_id
                && ticket.revision.0 < row.revision.0
        }) else {
            return;
        };
        std::sync::Arc::make_mut(snapshot).tickets[index] = row.list_ticket();
        self.observe_archive_membership(&row);
    }

    pub(super) fn observe_archive_membership(
        &mut self,
        row: &factory_protocol::desktop_reads::IntentRow,
    ) {
        if self.snapshot.as_ref().is_some_and(|s| {
            s.tickets
                .iter()
                .any(|t| t.id == row.id && t.revision.0 > row.revision.0)
        }) {
            return;
        }
        if row.keep_active {
            self.kept_active_intents.insert(row.id, row.revision);
        } else {
            self.kept_active_intents.remove(&row.id);
        }
    }

    pub(super) fn receive_task_payload(
        &mut self,
        id: TicketId,
        revision: Revision,
        request: u64,
        result: Result<Ticket, String>,
    ) {
        if self.confirmed_intent_deletions.contains(&id) {
            return;
        }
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

    pub(crate) fn receive_intent_context(
        &mut self,
        id: TicketId,
        result: Result<factory_protocol::desktop_reads::IntentContext, String>,
    ) {
        if self.confirmed_intent_deletions.contains(&id) {
            return;
        }
        self.intent_context_pending.remove(&id);
        match result {
            Ok(context) => {
                self.observe_archive_membership(&context.intent);
                self.session_workspaces.extend(context.workspaces);
                if context.integration_pending {
                    self.intent_integration_pending.insert(id);
                } else if context.integration.is_some() {
                    self.intent_integration_pending.remove(&id);
                }
                self.intent_context_errors.remove(&id);
                // Count the first context as a phase refresh too. Start
                // the interval at completion, not at request dispatch.
                self.intent_phase_poll
                    .insert(id, (context.intent.revision, Instant::now()));
                self.intent_review_outcomes
                    .entry(id)
                    .or_default()
                    .extend(context.review_outcomes);
                if let Some(integration) = context.integration {
                    self.intent_integrations
                        .insert(id, std::sync::Arc::new(integration));
                }
                self.offline_restart_revisions.remove(&id);
                if context.runner_offline {
                    self.offline_restart_revisions
                        .insert(id, context.intent.revision);
                }
                let phases = context.commands.clone();
                if let Some(next) = context.next_before {
                    self.intent_context_next.insert(id, next);
                } else {
                    self.intent_context_next.remove(&id);
                }
                if let Some(snapshot) = &mut self.snapshot {
                    let snapshot = std::sync::Arc::make_mut(snapshot);
                    snapshot
                        .intent_problems
                        .retain(|problem| problem.ticket_id != id);
                    snapshot.intent_problems.extend(context.problem);
                    if !snapshot.tickets.iter().any(|t| {
                        t.id == context.intent.id && t.revision.0 > context.intent.revision.0
                    }) {
                        snapshot.tickets.retain(|t| t.id != context.intent.id);
                        snapshot.tickets.push(context.intent.list_ticket());
                    }
                    for command in context.commands {
                        if snapshot.commands.iter().any(|c| {
                            c.id == command.id
                                && matches!(c.state, CommandState::Succeeded | CommandState::Failed)
                                && matches!(
                                    command.state,
                                    CommandState::Pending | CommandState::Accepted
                                )
                        }) {
                            continue;
                        }
                        snapshot.commands.retain(|c| c.id != command.id);
                        snapshot.commands.push(command);
                    }
                    snapshot.commands.sort_by_key(|c| (c.created_unix_ms, c.id));
                    for stream in context.streams {
                        snapshot.streams.retain(|w| w.id != stream.id);
                        snapshot.streams.push(stream);
                    }
                    for question in context.questions {
                        snapshot.questions.retain(|q| q.id != question.id);
                        snapshot.questions.push(question);
                    }
                }
                self.indexed_contexts.insert(id);
                if let Some(tab) = self
                    .tabs
                    .iter()
                    .find(|tab| tab.intent == Some(id) && tab.intent_context_placeholder)
                {
                    let execution = tab.selected_execution;
                    let details = tab.phase_log == Some("intent");
                    let active = self
                        .active_tab
                        .checked_sub(1)
                        .and_then(|i| self.tabs.get(i))
                        .map(|tab| (tab.project, tab.root, tab.intent));
                    self.finish_open_intent(id, execution, details);
                    if let Some(key) = active.filter(|(_, _, intent)| *intent != Some(id)) {
                        if let Some(index) = self
                            .tabs
                            .iter()
                            .position(|tab| (tab.project, tab.root, tab.intent) == key)
                        {
                            self.active_tab = index + 1;
                        }
                    } else if active.is_none() {
                        self.active_tab = 0;
                    }
                }
                for tab in self.tabs.iter_mut().filter(|tab| tab.intent == Some(id)) {
                    tab.remember_phases(phases.clone());
                }
            }
            Err(error) => {
                self.intent_context_errors.insert(id, error.clone());
                self.record_gui_log(Severity::Error, format!("Intent context {id}: {error}"));
            }
        }
    }

    pub(super) fn receive_intent_phase_refresh(
        &mut self,
        id: TicketId,
        result: Result<Box<factory_protocol::desktop_reads::IntentContext>, String>,
    ) {
        if self.confirmed_intent_deletions.contains(&id) {
            return;
        }
        self.intent_context_pending.remove(&id);
        // The initial read can also be started by restored tabs.
        if !self.indexed_contexts.contains(&id) {
            self.receive_intent_context(id, result.map(|context| *context));
            return;
        }
        if let Some((_, at)) = self.intent_phase_poll.get_mut(&id) {
            *at = Instant::now();
        }
        if self.tabs.iter().any(|tab| tab.intent == Some(id)) {
            match result {
                Ok(context) => {
                    if let Some(snapshot) = &mut self.snapshot {
                        let snapshot = std::sync::Arc::make_mut(snapshot);
                        if let Some(ticket) =
                            snapshot.tickets.iter_mut().find(|ticket| ticket.id == id)
                        {
                            if ticket.revision.0 <= context.intent.revision.0 {
                                *ticket = context.intent.list_ticket();
                            }
                        } else {
                            snapshot.tickets.push(context.intent.list_ticket());
                        }
                    }
                    self.session_workspaces.extend(context.workspaces);
                    if context.integration_pending {
                        self.intent_integration_pending.insert(id);
                    } else {
                        self.intent_integration_pending.remove(&id);
                    }
                    self.intent_review_outcomes
                        .entry(id)
                        .or_default()
                        .extend(context.review_outcomes);
                    // Activity and execution detail refreshes read the
                    // snapshot, not only the phase navigation cache.
                    // A finished command cannot become active again
                    // through a delayed context response.
                    let phases = context
                        .commands
                        .into_iter()
                        .map(|command| {
                            let Some(snapshot) = self.snapshot.as_mut() else {
                                return command;
                            };
                            let snapshot = std::sync::Arc::make_mut(snapshot);
                            if let Some(current) =
                                snapshot.commands.iter_mut().find(|c| c.id == command.id)
                            {
                                if matches!(
                                    current.state,
                                    CommandState::Pending | CommandState::Accepted
                                ) || matches!(
                                    command.state,
                                    CommandState::Succeeded | CommandState::Failed
                                ) {
                                    *current = command;
                                }
                                current.clone()
                            } else {
                                snapshot.commands.push(command.clone());
                                command
                            }
                        })
                        .collect::<Vec<_>>();
                    if let Some(snapshot) = &mut self.snapshot {
                        std::sync::Arc::make_mut(snapshot)
                            .commands
                            .sort_by_key(|c| (c.created_unix_ms, c.id));
                    }
                    for tab in self.tabs.iter_mut().filter(|tab| tab.intent == Some(id)) {
                        tab.remember_phases(phases.iter().cloned());
                    }
                    if let Some(integration) = context.integration {
                        self.intent_integrations
                            .insert(id, std::sync::Arc::new(integration));
                    } else {
                        self.intent_integrations.remove(&id);
                    }
                }
                Err(error) => {
                    self.record_gui_log(Severity::Error, format!("Intent phases {id}: {error}"))
                }
            }
        }
    }
}
