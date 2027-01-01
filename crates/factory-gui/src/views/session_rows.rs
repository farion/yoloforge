use super::*;

impl App {
    pub(super) fn active_session_questions(&self, index: usize) -> Vec<Question> {
        self.snapshot
            .as_ref()
            .map(|s| {
                s.questions
                    .iter()
                    .filter(|q| {
                        question_blocks_prompt(q)
                            && self.tabs[index].has_question(s, q)
                            && !s.tickets.iter().any(|ticket| {
                                Some(ticket.id) == self.tabs[index].intent
                                    && intent_clarification(q, ticket)
                            })
                    })
                    .map(|q| {
                        self.tabs[index]
                            .question_details
                            .get(&q.id)
                            .filter(|full| full.update_seq == q.update_seq && full.state == q.state)
                            .unwrap_or(q)
                            .clone()
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    }
    pub(super) fn session_execution_outcome(
        &self,
        index: usize,
        command: &RunnerCommand,
        published: bool,
        integration_without_run: bool,
    ) -> Option<(CommandId, conversation::ExecutionOutcome)> {
        if integration_without_run {
            return None;
        }
        let delivery = self.snapshot.as_deref().and_then(|s| {
            s.tickets
                .iter()
                .filter_map(|t| t.execution_command)
                .filter_map(|id| s.commands.iter().find(|c| c.id == id))
                .find(|c| {
                    c.id != command.id
                        && command_publication_blocked(c)
                        && publication_session_source(s, c)
                            .is_some_and(|source| source.id == command.id)
                })
        });
        let shown = delivery.unwrap_or(command);
        let detail = self.tabs[index].execution_details.get(&shown.id);
        let indexed = self
            .snapshot
            .as_ref()
            .is_some_and(|s| server_supports(s, factory_protocol::desktop_reads::CAPABILITY));
        // Metadata previews are never an assistant answer. Until details
        // arrive, the native archive alone is authoritative.
        if indexed && detail.is_none() {
            return None;
        }
        let shown = detail.map_or(shown, |detail| detail.as_ref());
        if matches!(shown.state, CommandState::Pending | CommandState::Accepted) {
            return None;
        }
        let tab = &self.tabs[index];
        let archived = tab
            .archives
            .iter()
            .filter(|(id, _)| tab.archive_in_phase(self.snapshot.as_deref(), **id))
            .flat_map(|(_, entries)| entries)
            .cloned()
            .collect::<Vec<_>>();
        conversation::execution_outcome(shown, &archived, published)
            .map(|outcome| (shown.id, outcome))
    }
    pub(super) fn prepare_session_rows(
        &self,
        index: usize,
        integrator: Option<TicketId>,
        engineer_tab: bool,
        active_questions: &[Question],
    ) -> Vec<conversation::TranscriptRow> {
        let tab = &self.tabs[index];
        let root = tab.root;
        let project = tab.project;
        let merger_tab = tab.merger;
        let show_versions = tab.show_versions;
        let mut entries = conversation::ordered_messages(
            tab.archives
                .iter()
                .filter(|(id, _)| tab.archive_in_phase(self.snapshot.as_deref(), **id))
                .flat_map(|(id, values)| values.iter().map(move |entry| (*id, entry.clone()))),
            tab.show_versions,
            Some(&tab.message_positions),
        );
        if !tab.show_versions {
            conversation::fold_turn_outcomes(&mut entries);
            conversation::fold_publication_into_footer(&mut entries, self.snapshot.as_deref());
            if let Some(snapshot) = self.snapshot.as_deref().filter(|_| integrator.is_none()) {
                conversation::restore_manual_prompt_history(&mut entries, snapshot, root);
            }
        }
        if let Some((command, ticket)) = self
            .snapshot
            .as_ref()
            .and_then(|s| {
                let command = viewed_execution(s, root, tab.selected_execution)?;
                let ticket = s.tickets.iter().find(|t| {
                    t.execution_command == Some(command.id) || tab.intent == Some(t.id)
                })?;
                Some((command, ticket))
            })
            .filter(|(c, _)| {
                integrator.is_none()
                    && c.state == CommandState::Failed
                    && c.agent_spec
                        .as_ref()
                        .is_none_or(|spec| spec.continuation.is_none())
            })
        {
            let id = agent_message_id(command.id);
            if !entries.iter().any(|(cmd, entry)| {
                *cmd == command.id
                    && (entry.message["id"] == id
                        || entry.message["type"] == "user"
                        || entry.message["role"] == "user")
            }) {
                entries.push(initial_prompt_row(
                    command.id,
                    id,
                    command.created_unix_ms,
                    task_intent_source(ticket),
                    ticket
                        .images
                        .iter()
                        .map(|i| i.name.as_str())
                        .chain(ticket.files.iter().map(|f| f.name.as_str())),
                ));
            }
        }
        // Native archive positions define conversation order. Message clocks
        // are only used to insert Factory steps, never to reorder native rows.
        let native_scripts = if (merger_tab || engineer_tab) && !show_versions {
            conversation::project_script_steps(&entries)
        } else {
            Vec::new()
        };
        let sources = integrator.map(|_| {
            tab.intent_integrator_runs(self.snapshot.as_deref())
                .iter()
                .map(|run| run.id)
                .collect()
        });
        let mut rows = conversation::transcript_rows_for_sources(
            entries,
            self.snapshot.as_deref(),
            root,
            None,
            &tab.question_details,
            sources.as_ref(),
        );
        rows.retain(|row| !matches!(row, conversation::TranscriptRow::Question(q) if question_blocks_prompt(q)));
        if merger_tab {
            rows.extend(
                active_questions
                    .iter()
                    .map(|q| conversation::TranscriptRow::Question((*q).clone())),
            );
            let mut steps = crate::project_merger_view::timeline_steps(tab);
            if tab.merger_tasks.is_empty() {
                if let Some(progress) = &tab.merger_integration {
                    steps.push(crate::project_merger_view::TimelineStep::Progress(
                        progress.clone(),
                    ));
                }
            }
            rows = conversation::interleave_factory_steps(rows, steps);
        } else if engineer_tab {
            let mut steps = crate::releases::engineer_steps(self, project);
            steps.extend(native_scripts);
            rows = conversation::interleave_factory_steps(rows, steps);
        }
        if integrator.is_some() {
            rows = conversation::interleave_factory_steps(
                rows,
                crate::project_merger_view::timeline_steps(tab),
            );
        }
        rows
    }
}
