use super::*;

impl SessionTab {
    pub(crate) fn follow_phase_continuation(&mut self, snapshot: &Snapshot) {
        if self.intent.is_none() || self.phase_log.is_some() {
            return;
        }
        let Some(selected) = self.selected_execution else {
            return;
        };
        let commands = || snapshot.commands.iter().chain(self.phase_commands.values());
        let Some(current) = commands().find(|command| command.id == selected) else {
            return;
        };
        let stage = intent_run_stage(current);
        if !matches!(stage, "Implementer" | "Discussion" | "Reviewer") {
            return;
        }
        // Phase attempts are conversations, not individual turns. Their tabs
        // already display the latest turn per root; the result and composer
        // must use that same execution without resetting the viewport.
        if let Some(latest) = commands()
            .filter(|command| {
                command.kind == CommandKind::RunAgent
                    && command.session_root() == self.root
                    && intent_run_stage(command) == stage
            })
            .max_by_key(|command| (command.created_unix_ms, command.id))
        {
            self.selected_execution = Some(latest.id);
        }
    }

    pub(super) fn remember_phase_refs<'a>(
        &mut self,
        commands: impl IntoIterator<Item = &'a RunnerCommand>,
    ) {
        for command in commands {
            if self.intent_history.commands.get(&command.id) == Some(command)
                && (command.kind != CommandKind::RunAgent
                    || self.phase_commands.get(&command.id) == Some(command))
            {
                continue;
            }
            self.remember_phases([command.clone()]);
        }
    }

    pub(super) fn remember_phases(&mut self, commands: impl IntoIterator<Item = RunnerCommand>) {
        for mut command in commands {
            if let Some(current) = self.intent_history.commands.get(&command.id) {
                if matches!(
                    current.state,
                    CommandState::Succeeded | CommandState::Failed
                ) && matches!(
                    command.state,
                    CommandState::Pending | CommandState::Accepted
                ) {
                    command = current.clone();
                } else if command.state == current.state && command.result.is_none() {
                    // Phase pages contain headers, not the full execution output.
                    command.result = current.result.clone();
                }
            }
            self.intent_history
                .commands
                .insert(command.id, command.clone());
            if command.kind == CommandKind::RunAgent {
                self.phase_commands.insert(command.id, command);
            }
        }
        while self.phase_commands.len() > 50 {
            // Keep at least one run per phase, even when a long-lived Integrator
            // has more turns than the history cache can hold.
            let replaceable = |c: &&RunnerCommand| {
                self.phase_commands
                    .values()
                    .any(|other| other.id != c.id && intent_run_stage(other) == intent_run_stage(c))
            };
            let oldest = self
                .phase_commands
                .values()
                .filter(replaceable)
                .filter(|c| c.session_root() != self.root)
                .min_by_key(|c| (c.created_unix_ms, c.id))
                .map(|c| c.id)
                .or_else(|| {
                    self.phase_commands
                        .values()
                        .filter(replaceable)
                        .filter(|c| Some(c.id) != self.selected_execution)
                        .min_by_key(|c| (c.created_unix_ms, c.id))
                        .map(|c| c.id)
                });
            let Some(id) = oldest else {
                break;
            };
            self.phase_commands.remove(&id);
        }
    }

    pub(crate) fn showing_intent_integrator(&self, snapshot: Option<&Snapshot>) -> bool {
        if self.intent.is_none() {
            return false;
        }
        if let Some(role) = self.phase_log {
            return role == "integrator";
        }
        let id = self.selected_execution.unwrap_or(self.root);
        self.phase_commands
            .get(&id)
            .or_else(|| snapshot?.commands.iter().find(|c| c.id == id))
            .is_some_and(|c| matches!(intent_run_stage(c), "Integrator" | "Git Merge"))
    }

    pub(crate) fn intent_integrator_runs<'a>(
        &'a self,
        snapshot: Option<&'a Snapshot>,
    ) -> Vec<&'a RunnerCommand> {
        let mut runs = self
            .intent
            .zip(snapshot)
            .and_then(|(id, s)| {
                s.tickets
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| intent_runs(s, t))
            })
            .unwrap_or_default();
        for command in self.phase_commands.values() {
            if !runs.iter().any(|c| c.id == command.id) {
                runs.push(command);
            }
        }
        for command in snapshot
            .into_iter()
            .flat_map(|s| &s.commands)
            .filter(|command| {
                self.merger_tasks
                    .iter()
                    .any(|task| task.commands.contains(&command.id))
            })
        {
            if !runs.iter().any(|c| c.id == command.id) {
                runs.push(command);
            }
        }
        if !self.merger_tasks.is_empty() {
            runs.retain(|command| {
                self.merger_tasks
                    .iter()
                    .any(|task| task.commands.contains(&command.id))
            });
        }
        runs.retain(|c| matches!(intent_run_stage(c), "Integrator" | "Git Merge"));
        runs.sort_by_key(|c| (c.created_unix_ms, c.id));
        runs
    }

    pub(crate) fn archive_in_phase(&self, snapshot: Option<&Snapshot>, id: CommandId) -> bool {
        if self.intent.is_some()
            && snapshot
                .is_some_and(|s| server_supports(s, factory_protocol::intent_history::CAPABILITY))
        {
            return self.intent_history.commands.contains_key(&id);
        }
        if self.showing_intent_integrator(snapshot) {
            return self
                .intent_integrator_runs(snapshot)
                .iter()
                .any(|run| run.id == id);
        }
        id == self.root
            || snapshot
                .into_iter()
                .flat_map(|s| &s.commands)
                .chain(self.phase_commands.values())
                .any(|command| command.id == id && command.session_root() == self.root)
    }

    pub(super) fn remember_question(&mut self, question: &Question) {
        if question_metadata_only(question)
            || self
                .question_details
                .get(&question.id)
                .is_some_and(|old| old.update_seq.0 > question.update_seq.0)
        {
            return;
        }
        let mut question = question.clone();
        question.observed_unix_ms = question
            .observed_unix_ms
            .or_else(|| self.question_details.get(&question.id)?.observed_unix_ms);
        let id = question.id;
        self.question_details.insert(id, question);
        if self.question_details.len() > 64 {
            let oldest = self
                .question_details
                .values()
                .filter(|q| q.id != id && !question_blocks_prompt(q))
                .min_by_key(|q| (q.update_seq.0, q.id))
                .map(|q| q.id);
            if let Some(id) = oldest {
                self.question_details.remove(&id);
            }
        }
    }

    pub(crate) fn title_intent<'a>(&self, snapshot: &'a Snapshot) -> Option<&'a Ticket> {
        let tickets = || {
            snapshot
                .tickets
                .iter()
                .filter(|ticket| ticket.project_id == self.project)
        };
        // A tab opened from an Intent keeps that context even when several
        // Intents have run in the same OpenCode session.
        if let Some(id) = self.intent {
            return tickets().find(|ticket| ticket.id == id);
        }
        {
            let commands = || {
                snapshot.commands.iter().filter(|command| {
                    command.kind == CommandKind::RunAgent && command.session_root() == self.root
                })
            };
            let command = self
                .selected_execution
                .and_then(|id| commands().find(|command| command.id == id))
                .or_else(|| commands().next())?;
            merger_ticket(snapshot, command)
                .or_else(|| {
                    tickets()
                        .filter(|ticket| {
                            snapshot.intent_routing_commands.get(&ticket.id) == Some(&command.id)
                        })
                        .max_by_key(|ticket| (ticket.created_unix_ms, ticket.id))
                })
                .or_else(|| session_last_task(snapshot, command))
                .filter(|ticket| ticket.project_id == self.project)
        }
    }

    pub(super) fn intent_title(&self, snapshot: &Snapshot) -> Option<String> {
        let ticket = self.title_intent(snapshot)?;
        let title = task_intent_text(ticket);
        Some(if ticket.key.is_empty() {
            title
        } else {
            format!("{}: {title}", ticket.key)
        })
    }

    pub(crate) fn display_title(&self, snapshot: Option<&Snapshot>) -> Cow<'_, str> {
        if self.merger {
            return Cow::Borrowed(&self.title);
        }
        if let Some(id) = self.direct_id {
            return snapshot
                .and_then(|s| {
                    s.directs
                        .iter()
                        .find(|direct| direct.id == id)
                        .map(|direct| Cow::Owned(crate::directs::title(s, direct)))
                })
                .unwrap_or(Cow::Borrowed(&self.title));
        }
        snapshot
            .and_then(|snapshot| self.intent_title(snapshot))
            .map_or_else(
                || Cow::Borrowed(self.intent_caption.as_deref().unwrap_or(&self.title)),
                Cow::Owned,
            )
    }

    pub(super) fn archive_sources(&self, snapshot: &Snapshot) -> Vec<CommandId> {
        if self.intent.is_some()
            && server_supports(snapshot, factory_protocol::intent_history::CAPABILITY)
        {
            let mut commands = self
                .intent_history
                .commands
                .values()
                .filter(|c| c.kind == CommandKind::RunAgent && c.state != CommandState::Pending)
                .collect::<Vec<_>>();
            commands.sort_by_key(|c| std::cmp::Reverse((c.created_unix_ms, c.id)));
            return commands.into_iter().map(|c| c.id).collect();
        }
        if self.showing_intent_integrator(Some(snapshot)) {
            return self
                .intent_integrator_runs(Some(snapshot))
                .into_iter()
                .rev()
                .filter(|c| c.state != CommandState::Pending)
                .map(|c| c.id)
                .collect();
        }
        // Historical phases can disappear from the compact snapshot before
        // their final native archive has reached this tab. Keep their sources
        // alive independently of that snapshot's current phase.
        let mut sources = self
            .phase_commands
            .iter()
            .map(|(id, c)| (*id, c))
            .collect::<BTreeMap<_, _>>();
        sources.extend(snapshot.commands.iter().map(|c| (c.id, c)));
        let mut commands = sources
            .into_values()
            .filter(|c| {
                c.kind == CommandKind::RunAgent
                    && c.session_root() == self.root
                    && c.state != CommandState::Pending
            })
            .collect::<Vec<_>>();
        commands.sort_by_key(|c| std::cmp::Reverse((c.created_unix_ms, c.id)));
        commands.into_iter().map(|c| c.id).collect()
    }

    pub(crate) fn older_archive(&self, snapshot: &Snapshot) -> Option<(CommandId, Option<u64>)> {
        let sources = self.archive_sources(snapshot);
        if self.intent.is_some()
            && server_supports(snapshot, factory_protocol::intent_history::CAPABILITY)
        {
            let oldest = sources
                .iter()
                .rposition(|id| self.initialized.contains(id))?;
            if let Some(before) = self.older_cursors.get(&sources[oldest]) {
                return Some((sources[oldest], Some(*before)));
            }
            return sources.get(oldest + 1).map(|id| (*id, None));
        }
        if !sources
            .first()
            .is_some_and(|id| self.initialized.contains(id))
        {
            return None;
        }
        sources.into_iter().find_map(|id| {
            if let Some(&cursor) = self.older_cursors.get(&id) {
                Some((id, Some(cursor)))
            } else if !self.initialized.contains(&id) {
                Some((id, None))
            } else {
                None
            }
        })
    }

    pub(crate) fn loading_older(&self) -> bool {
        self.older_requested
            || self
                .loading
                .values()
                .any(|(_, mode)| matches!(mode, ArchiveRead::Older(_)))
    }

    pub(super) fn start_requested_older(
        &mut self,
        snapshot: &Snapshot,
        backend: &Backend,
        next_request: &mut u64,
    ) {
        if !self.older_requested {
            return;
        }
        let Some((id, before)) = self.older_archive(snapshot) else {
            self.older_requested = false;
            return;
        };
        // Let the background read finish before reading the other end of the same archive.
        if self.loading.contains_key(&id) {
            return;
        }
        self.older_requested = false;
        let request = *next_request;
        *next_request += 1;
        let mode = ArchiveRead::Older(before);
        self.loading.insert(id, (request, mode));
        self.follow = false;
        backend.archive(id, mode, request, self.show_versions);
    }

    pub(crate) fn has_question(&self, snapshot: &Snapshot, question: &Question) -> bool {
        if self.intent.is_some()
            && server_supports(snapshot, factory_protocol::intent_history::CAPABILITY)
        {
            return self
                .intent_history
                .commands
                .contains_key(&question.command_id);
        }
        if self.showing_intent_integrator(Some(snapshot)) {
            return self.archive_in_phase(Some(snapshot), question.command_id);
        }
        snapshot
            .commands
            .iter()
            .any(|c| c.id == question.command_id && c.session_root() == self.root)
            || self.direct_id.is_some_and(|id| {
                snapshot.directs.iter().any(|direct| {
                    direct.id == id && direct.current_command_id == Some(question.command_id)
                })
            })
    }

    pub(crate) fn select_intent(&mut self, intent: TicketId, execution: Option<CommandId>) {
        if self.intent.is_some_and(|id| id != intent) {
            self.intent_caption = None;
            self.phase_commands.clear();
            self.intent_history = Default::default();
        }
        if self.intent != Some(intent) || self.selected_execution != execution {
            self.intent = Some(intent);
            self.selected_execution = execution;
            self.follow = true;
        }
    }
}
