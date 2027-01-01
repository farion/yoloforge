use super::*;

#[derive(Clone, Copy)]
pub(crate) enum IntentOrigin {
    Archive(u64),
    Chat(CommandId),
}

impl IntentOrigin {
    pub(super) fn active(self, app: &App, project: ProjectId) -> bool {
        match self {
            Self::Archive(generation) => {
                app.active_tab == 0
                    && app.page() == Page::Tasks
                    && app.task_filter == 2
                    && app.settings.project == Some(project)
                    && app.intent_archive.generation == generation
            }
            Self::Chat(chat) => app
                .active_tab
                .checked_sub(1)
                .and_then(|i| app.tabs.get(i))
                .is_some_and(|tab| tab.direct_id == Some(chat) && tab.project == project),
        }
    }
}

impl App {
    pub fn task_data(&mut self, ticket: &Ticket) -> Option<std::sync::Arc<Ticket>> {
        if let Some(data) = self
            .task_payloads
            .get(&ticket.id)
            .filter(|data| data.revision == ticket.revision)
        {
            return Some(data.clone());
        }
        if self.snapshot.as_ref().is_none_or(|s| !s.payloads_deferred)
            || (ticket.images.is_empty()
                && ticket.files.is_empty()
                && !self.intent_archive_refs.contains(&ticket.id)
                && self.snapshot.as_ref().is_none_or(|s| {
                    !s.server_capabilities
                        .iter()
                        .any(|c| c == factory_protocol::desktop_reads::CAPABILITY)
                }))
        {
            return Some(std::sync::Arc::new(ticket.clone()));
        }
        if self
            .task_errors
            .get(&ticket.id)
            .is_some_and(|(revision, _)| *revision != ticket.revision)
        {
            self.task_errors.remove(&ticket.id);
        }
        if !self.task_errors.contains_key(&ticket.id)
            && self.online
            && !self.task_loading.contains_key(&ticket.id)
        {
            let request = self.next_request;
            self.next_request += 1;
            self.task_loading.insert(ticket.id, request);
            self.backend
                .task_payload(ticket.id, ticket.revision, request);
        }
        None
    }

    pub(super) fn remember_task_payload(&mut self, ticket: Ticket) {
        if self.task_payloads.len() >= 24 {
            if let Some(old) = self
                .task_payloads
                .keys()
                .find(|key| {
                    **key != ticket.id && !self.tabs.iter().any(|tab| tab.intent == Some(**key))
                })
                .copied()
                .or_else(|| {
                    self.task_payloads
                        .keys()
                        .find(|key| **key != ticket.id)
                        .copied()
                })
            {
                self.task_payloads.remove(&old);
            }
        }
        self.task_payloads
            .insert(ticket.id, std::sync::Arc::new(ticket));
    }

    pub(crate) fn ticket_for_view<'a>(
        &'a self,
        snapshot: &'a Snapshot,
        id: TicketId,
    ) -> Option<&'a Ticket> {
        let current = snapshot.tickets.iter().find(|ticket| ticket.id == id);
        if current.is_some()
            && !self.intent_archive_refs.contains(&id)
            && !snapshot
                .server_capabilities
                .iter()
                .any(|c| c == desktop_reads::CAPABILITY)
        {
            return current;
        }
        self.task_payloads
            .get(&id)
            .filter(|full| current.is_none_or(|ticket| full.revision.0 >= ticket.revision.0))
            .map(|ticket| ticket.as_ref())
            .or(current)
    }

    pub(crate) fn open_intent_archive_row(&mut self, project: ProjectId, id: TicketId) {
        if !self.online {
            return;
        }
        let request = self.next_request;
        self.next_request += 1;
        if self.backend.open_archived_intent(id, request) {
            let origin = self
                .active_tab
                .checked_sub(1)
                .and_then(|i| self.tabs.get(i)?.direct_id)
                .map(IntentOrigin::Chat)
                .unwrap_or(IntentOrigin::Archive(self.intent_archive.generation));
            self.opening_archived_intent = Some((request, id, project, origin));
        }
    }

    pub fn edit_task(&mut self, id: TicketId) {
        let queued = self.snapshot.as_ref().is_some_and(|s| {
            s.tickets
                .iter()
                .any(|t| t.id == id && t.status != TicketState::Draft)
        });
        self.open_task_for_edit(id, false, queued);
    }

    pub(crate) fn take_out_of_queue(&mut self, id: TicketId) {
        if self.snapshot.as_ref().is_some_and(|s| {
            s.editable_tasks.contains_key(&id)
                && s.tickets
                    .iter()
                    .any(|t| t.id == id && t.status != TicketState::Draft)
        }) {
            self.open_task_for_edit(id, false, false);
        }
    }

    pub(crate) fn enqueue_draft(&mut self, id: TicketId) {
        self.open_task_for_edit(id, true, false);
    }

    pub(super) fn apply_queued_draft(&mut self, submitted: &SaveTask, value: &Value) {
        let (Some(id), Ok(mut ticket), Some(snapshot)) = (
            submitted.id,
            serde_json::from_value::<Ticket>(value.clone()),
            &mut self.snapshot,
        ) else {
            return;
        };
        if ticket.id != id
            || ticket.project_id != submitted.project_id
            || ticket.status == TicketState::Draft
            || ticket.revision.0 <= submitted.expected_revision.0
        {
            return;
        }
        let Some(index) = snapshot.tickets.iter().position(|t| {
            t.id == id && t.status == TicketState::Draft && t.revision.0 < ticket.revision.0
        }) else {
            return;
        };
        if snapshot.payloads_deferred {
            for image in &mut ticket.images {
                image.data.clear();
            }
            for file in &mut ticket.files {
                file.data.clear();
            }
        }
        std::sync::Arc::make_mut(snapshot).tickets[index] = ticket;
    }

    pub(super) fn open_task_for_edit(&mut self, id: TicketId, enqueue: bool, keep_queued: bool) {
        let ticket = self
            .snapshot
            .as_ref()
            .and_then(|s| s.tickets.iter().find(|t| t.id == id))
            .cloned();
        if let Some(ticket) = ticket {
            if !self.online {
                self.notice(if enqueue {
                    crate::tr!(
                        "Zum Einreihen zuerst mit der Factory verbinden und erneut versuchen."
                    )
                } else {
                    crate::tr!("Zum sicheren Bearbeiten zuerst mit der Factory verbinden.")
                });
                return;
            }
            if enqueue && ticket.status != TicketState::Draft {
                return;
            }
            if let Some(pending) = self
                .settings
                .pending
                .iter()
                .find(|p| {
                    p.server == self.server
                        && crate::model_settings::pending_task(&p.path, &p.body)
                            .is_some_and(|task| task["id"] == serde_json::json!(id))
                })
                .cloned()
            {
                if let Some((submitted, implementer, local_mcps)) =
                    crate::model_settings::submitted(&pending.path, &pending.body)
                {
                    if enqueue && submitted.draft {
                        self.retry(pending.id);
                        self.notice(crate::tr!(
                            "Der Entwurf wird noch gespeichert. Bitte danach erneut einreihen."
                        ));
                        return;
                    }
                    let mut dialog = Dialog::task(self.server.clone(), ticket.project_id, None);
                    if let Dialog::Task(task) = &mut dialog {
                        task.draft = crate::persistence::TaskDraft {
                            depends_on: serde_json::from_value(pending.body["depends_on"].clone())
                                .ok(),
                            reasoning: serde_json::from_value(pending.body["reasoning"].clone())
                                .unwrap_or_default(),
                            base: None,
                            queue_resolution: None,
                            edit_token: submitted.edit_token,
                            server: self.server.clone(),
                            project: submitted.task.project_id,
                            ticket: submitted.task.id,
                            revision: submitted.task.expected_revision,
                            prompt: submitted.task.prompt,
                            images: submitted.task.images,
                            files: submitted.files,
                            clipboard_images: Vec::new(),
                            requested_session: submitted.task.requested_session,
                            requested_runner: submitted
                                .runner_selection
                                .and_then(|selection| selection.runner_id),
                            include_project_knowledge: submitted
                                .include_project_knowledge
                                .unwrap_or(false),
                            grill_me: submitted.grill_me,
                            implementer,
                            local_mcps,
                            model_loaded: true,
                        };
                        task.request = Some(pending.id);
                    }
                    self.retry(pending.id);
                    if enqueue {
                        let Dialog::Task(task) = dialog else {
                            unreachable!()
                        };
                        dialog = Dialog::TaskQueue(task);
                    }
                    self.dialog = Some(dialog);
                    return;
                }
            }
            if self.snapshot.as_ref().is_none_or(|s| {
                ticket.status != TicketState::Draft && !s.editable_tasks.contains_key(&id)
            }) {
                self.notice(crate::tr!("Diese Aufgabe kann nicht mehr bearbeitet werden oder der Server benötigt ein Update."));
                return;
            }
            let path = format!("/v1/tasks/{id}/edit");
            let pending = self
                .settings
                .pending
                .iter()
                .find(|p| p.server == self.server && p.path == path);
            if pending
                .is_some_and(|p| p.body["keep_queued"].as_bool().unwrap_or(false) != keep_queued)
            {
                return;
            }
            let request = if let Some(request) = pending.map(|p| p.id) {
                self.retry(request);
                request
            } else {
                let edit_token = (!keep_queued)
                    .then(|| {
                        self.settings
                            .task_drafts
                            .iter()
                            .find(|d| d.server == self.server && d.ticket == Some(id))
                            .and_then(|d| d.edit_token)
                    })
                    .flatten();
                self.write(
                    if enqueue {
                        crate::tr!("Aufgabe einreihen")
                    } else {
                        crate::tr!("Aufgabe zum Bearbeiten sichern")
                    },
                    "POST",
                    path,
                    serde_json::json!(BeginTaskEdit {
                        request_id: RequestId::new(),
                        expected_revision: ticket.revision,
                        edit_token,
                        keep_queued,
                    }),
                )
            };
            self.dialog = Some(Dialog::TaskEditing {
                id,
                request,
                enqueue,
            });
        } else {
            self.notice(crate::tr!("Aufgabe nicht mehr vorhanden."));
        }
    }

    pub fn view_task(&mut self, id: TicketId) {
        let Some(ticket) = self
            .snapshot
            .as_ref()
            .and_then(|s| self.ticket_for_view(s, id))
            .cloned()
        else {
            self.notice(crate::tr!("Aufgabe nicht mehr vorhanden."));
            return;
        };
        let data = self.task_data(&ticket);
        self.dialog = Some(Dialog::task_read_only(
            self.server.clone(),
            ticket.project_id,
            data.as_deref().unwrap_or(&ticket),
            data.is_some(),
        ));
    }

    pub(crate) fn view_intent(&mut self, id: TicketId) {
        self.view_intent_run(id, None);
    }

    pub(super) fn poll_intent_phases(&mut self) {
        let active = self
            .active_tab
            .checked_sub(1)
            .and_then(|i| self.tabs.get(i));
        let Some((id, revision, integration)) = active.and_then(|tab| {
            let snapshot = self.snapshot.as_deref()?;
            if !self.online || !server_supports(snapshot, desktop_reads::CAPABILITY) {
                return None;
            }
            let id = tab.intent?;
            let revision = snapshot.tickets.iter().find(|t| t.id == id)?.revision;
            let run = viewed_execution(snapshot, tab.root, tab.selected_execution).or_else(|| {
                tab.phase_commands
                    .get(&tab.selected_execution.unwrap_or(tab.root))
            });
            let integration = tab.phase_log == Some("integrator")
                || run
                    .is_some_and(|run| matches!(intent_run_stage(run), "Git Merge" | "Integrator"))
                || self
                    .intent_integrations
                    .get(&id)
                    .is_some_and(|data| data.progress.working);
            let integration = integration || self.intent_integration_pending.contains(&id);
            Some((id, revision, integration))
        }) else {
            return;
        };
        if self.intent_phase_poll.get(&id).is_none_or(|(rev, at)| {
            *rev != revision || integration && at.elapsed() >= Duration::from_secs(5)
        }) && self.intent_context_pending.insert(id)
        {
            self.intent_phase_poll
                .insert(id, (revision, Instant::now()));
            if self.indexed_contexts.contains(&id) {
                self.backend.refresh_intent_phases(id);
            } else {
                self.backend.intent_context(id, None);
            }
        }
        if integration && !self.intent_context_pending.contains(&id) {
            if let Some((_, at)) = self.intent_phase_poll.get(&id) {
                self.schedule_tick(*at + Duration::from_secs(5));
            }
        }
    }

    pub(crate) fn retain_indexed_contexts(&mut self) {
        self.indexed_contexts
            .retain(|id| self.tabs.iter().any(|tab| tab.intent == Some(*id)));
        self.intent_phase_poll
            .retain(|id, _| self.tabs.iter().any(|tab| tab.intent == Some(*id)));
        self.kept_active_intents
            .retain(|id, _| self.tabs.iter().any(|tab| tab.intent == Some(*id)));
        self.intent_context_errors
            .retain(|id, _| self.tabs.iter().any(|tab| tab.intent == Some(*id)));
        self.offline_restart_revisions
            .retain(|id, _| self.tabs.iter().any(|tab| tab.intent == Some(*id)));
        self.intent_context_next
            .retain(|id, _| self.tabs.iter().any(|tab| tab.intent == Some(*id)));
        self.intent_integrations
            .retain(|id, _| self.tabs.iter().any(|tab| tab.intent == Some(*id)));
        self.intent_integration_pending
            .retain(|id| self.tabs.iter().any(|tab| tab.intent == Some(*id)));
        self.intent_review_outcomes
            .retain(|id, _| self.tabs.iter().any(|tab| tab.intent == Some(*id)));
        self.session_context_next
            .retain(|root, _| self.tabs.iter().any(|tab| tab.root == *root));
        self.session_context_loaded
            .retain(|root| self.tabs.iter().any(|tab| tab.root == *root));
    }

    pub(crate) fn view_intent_run(&mut self, id: TicketId, execution: Option<CommandId>) {
        self.open_intent(id, execution, false);
    }

    pub(super) fn open_intent(
        &mut self,
        id: TicketId,
        execution: Option<CommandId>,
        details: bool,
    ) {
        // Navigation is local. Metadata and native archive reads can proceed
        // independently after the destination exists, including for archive rows.
        if !self.finish_open_intent(id, execution, details) {
            return;
        }
        if self.snapshot.as_ref().is_some_and(|s| {
            s.server_capabilities
                .iter()
                .any(|c| c == factory_protocol::desktop_reads::CAPABILITY)
        }) && !self.indexed_contexts.contains(&id)
        {
            if self.intent_context_pending.insert(id) {
                self.intent_context_errors.remove(&id);
                if let Some(ticket) = self
                    .snapshot
                    .as_deref()
                    .and_then(|s| self.ticket_for_view(s, id))
                {
                    self.intent_phase_poll
                        .insert(id, (ticket.revision, Instant::now()));
                }
                self.backend.intent_context(id, None);
            }
        }
    }

    pub(super) fn finish_open_intent(
        &mut self,
        id: TicketId,
        execution: Option<CommandId>,
        details: bool,
    ) -> bool {
        if self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.tickets.iter().any(|t| t.id == id && t.draft))
        {
            self.edit_task(id);
            return true;
        }
        if self.select_intent_tab(id, execution) {
            if details {
                self.tabs[self.active_tab - 1].phase_log = Some("intent");
            }
            self.dialog = None;
            true
        } else {
            false
        }
    }

    pub(crate) fn switch_intent_run(
        &mut self,
        index: usize,
        snapshot: &Snapshot,
        intent: TicketId,
        run: &RunnerCommand,
    ) {
        let project = self.tabs[index].project;
        self.tabs[index].phase_log = None;
        self.activate_intent_tab(
            project,
            intent,
            run.session_root(),
            session_title(snapshot, run),
            (intent_run_stage(run) != "Reviewer").then_some(run.id),
            false,
            Some(index),
        );
    }

    pub(crate) fn view_intent_question(
        &mut self,
        snapshot: &Snapshot,
        ticket: &Ticket,
        run: &RunnerCommand,
    ) {
        if !self.online {
            return;
        }
        let index = self.activate_intent_tab(
            ticket.project_id,
            ticket.id,
            run.session_root(),
            session_title(snapshot, run),
            None,
            false,
            None,
        );
        let tab = &mut self.tabs[index];
        tab.scroll_to_end = true;
        tab.follow = true;
    }

    pub(super) fn select_intent_tab(&mut self, id: TicketId, execution: Option<CommandId>) -> bool {
        let Some((project, title, session)) = self.snapshot.as_ref().and_then(|snapshot| {
            let ticket = self.ticket_for_view(snapshot, id)?;
            let command = Self::intent_tab_command(snapshot, ticket, execution);
            let session = command.map(|command| {
                // The default view of a completed Intent is the whole session.
                // A link from the history still points to a specific execution.
                let selected = (execution.is_some()
                    || !ticket.status.completed() && intent_run_stage(command) != "Reviewer")
                    .then_some(command.id);
                (
                    command.session_root(),
                    selected,
                    session_title(snapshot, command),
                    execution.is_none() && intent_run_stage(command) == "Orchestrator",
                )
            });
            Some((ticket.project_id, task_intent_text(ticket), session))
        }) else {
            self.notice(crate::tr!("Aufgabe nicht mehr vorhanden."));
            return false;
        };
        if execution.is_none() {
            if let Some(index) = self.tabs.iter().position(|tab| {
                tab.project == project
                    && tab.intent == Some(id)
                    && (tab.implementation_after.is_some() || tab.discussion_after.is_some())
            }) {
                self.active_tab = index + 1;
                return true;
            }
        }
        let placeholder = session.is_none();
        let index = match session {
            Some((root, execution, title, awaiting)) => {
                self.activate_intent_tab(project, id, root, title, execution, awaiting, None)
            }
            // An Intent without a session still needs a stable key for its prompt draft.
            None => self.activate_intent_tab(
                project,
                id,
                execution.unwrap_or(CommandId(id.0)),
                title,
                execution,
                true,
                None,
            ),
        };
        self.tabs[index].intent_context_placeholder = placeholder;
        true
    }

    pub(super) fn intent_tab_command<'a>(
        snapshot: &'a Snapshot,
        ticket: &Ticket,
        execution: Option<CommandId>,
    ) -> Option<&'a RunnerCommand> {
        match execution {
            Some(id) => snapshot.commands.iter().find(|command| {
                command.id == id
                    && command.kind == CommandKind::RunAgent
                    && command_project(snapshot, command) == Some(ticket.project_id)
            }),
            None => current_intent_run(snapshot, ticket),
        }
    }

    pub(super) fn activate_intent_tab(
        &mut self,
        project: ProjectId,
        intent: TicketId,
        root: CommandId,
        title: String,
        execution: Option<CommandId>,
        awaiting_session: bool,
        source: Option<usize>,
    ) -> usize {
        if !awaiting_session
            && self.snapshot.as_ref().is_some_and(|s| {
                s.server_capabilities
                    .iter()
                    .any(|c| c == desktop_reads::CAPABILITY)
            })
            && !self.session_context_loaded.contains(&root)
            && self.session_context_loading.insert(root)
        {
            self.backend.session_context(root, None);
        }
        let by_intent = self
            .tabs
            .iter()
            .position(|tab| tab.project == project && tab.intent == Some(intent));
        let shared_role = self
            .snapshot
            .as_ref()
            .and_then(|s| {
                s.commands
                    .iter()
                    .find(|c| c.id == execution.unwrap_or(root))
            })
            .is_some_and(|c| matches!(intent_run_stage(c), "Orchestrator" | "Integrator"));
        let by_root = self.tabs.iter().position(|tab| {
            tab.project == project
                && tab.root == root
                && (!shared_role || tab.intent == Some(intent))
        });
        let index = if let Some(existing) = by_root {
            if let Some(old) = by_intent.filter(|&old| old != existing) {
                // Keep the destination session's archive and in-flight reads.
                self.tabs.remove(old);
                existing - usize::from(existing > old)
            } else {
                existing
            }
        } else if let Some(index) = by_intent.or(source) {
            if self.tabs[index].intent == Some(intent) {
                // Native archives remain keyed by their real execution. The
                // viewport filters by root; changing phase must not erase the
                // previously opened discussion or its pagination state.
                self.tabs[index].root = root;
                self.tabs[index].implementation_after = None;
                self.tabs[index].discussion_after = None;
            } else {
                // Archive state belongs to the old root; prompt drafts are stored separately.
                let mut tab = Self::new_session_tab(project, root, title.clone(), None);
                tab.sidebar_visible = self.tabs[index].sidebar_visible;
                self.tabs[index] = tab;
            }
            index
        } else {
            self.push_session_tab(project, root, title.clone(), None);
            self.tabs.len() - 1
        };
        let tab = &mut self.tabs[index];
        if tab.intent != Some(intent) {
            tab.intent_settings = Default::default();
        }
        tab.phase_log = None;
        tab.awaiting_session = awaiting_session;
        tab.intent_context_placeholder = false;
        tab.title = title;
        tab.select_intent(intent, execution);
        tab.intent_caption = self.snapshot.as_deref().and_then(|s| tab.intent_title(s));
        self.active_tab = index + 1;
        index
    }

    pub(super) fn follow_discussion_implementation(&mut self, source: CommandId, ticket: &Ticket) {
        if self.dialog.is_some()
            || !self
                .active_tab
                .checked_sub(1)
                .and_then(|i| self.tabs.get(i))
                .is_some_and(|tab| tab.root == source)
        {
            return; // Don't steal focus if the user left the discussion before the receipt.
        }
        let index = self.active_tab - 1;
        let commands = self
            .snapshot
            .iter()
            .flat_map(|s| &s.commands)
            .filter(|command| command.session_root() == source)
            .cloned()
            .collect::<Vec<_>>();
        let tab = &mut self.tabs[index];
        tab.remember_phases(commands);
        tab.select_intent(ticket.id, None);
        tab.awaiting_session = false;
        tab.implementation_after = Some(ticket.revision);
    }

    pub(crate) fn waiting_for_implementation_followup(&self, index: usize) -> bool {
        let tab = &self.tabs[index];
        tab.implementation_after.is_some()
            && self
                .queued_session_prompts
                .range((tab.root, 0)..=(tab.root, u64::MAX))
                .any(|(_, (intent, _, _))| intent.is_some() && *intent == tab.intent)
    }

    pub(super) fn resolve_discussion_transition(&mut self, index: usize) -> usize {
        let tab = &self.tabs[index];
        let discussion = tab.discussion_after.is_some();
        let followup = self.waiting_for_implementation_followup(index);
        let Some((revision, intent)) = tab
            .implementation_after
            .or(tab.discussion_after)
            .zip(tab.intent)
        else {
            return index;
        };
        if self.snapshot.as_ref().is_some_and(|s| {
            s.tickets.iter().any(|t| {
                t.id == intent && t.revision.0 >= revision.0 && t.status == TicketState::Cancelled
            })
        }) {
            self.tabs[index].discussion_after = None;
            self.tabs[index].implementation_after = None;
            return index;
        }
        let Some((root, execution, title, terminal)) = self.snapshot.as_ref().and_then(|s| {
            // Until the scheduler assigns a RunAgent, the ticket can still point
            // at workspace preparation. Wait for the requested phase.
            let ticket = s
                .tickets
                .iter()
                .find(|t| t.id == intent && t.revision.0 >= revision.0)?;
            let execution = ticket.execution_command?;
            let command = s.commands.iter().find(|c| {
                c.id == execution
                    && c.kind == CommandKind::RunAgent
                    && if discussion {
                        c.agent_spec.as_ref().is_some_and(|spec| spec.discussion)
                    } else {
                        (followup || c.state != CommandState::Pending)
                            && intent_run_stage(c) == "Implementer"
                    }
            })?;
            Some((
                command.session_root(),
                execution,
                session_title(s, command),
                !matches!(
                    command.state,
                    CommandState::Pending | CommandState::Accepted
                ),
            ))
        }) else {
            return index;
        };
        if !discussion
            && !followup
            && root != tab.root
            && !terminal
            && tab.archives.get(&execution).is_none_or(Vec::is_empty)
        {
            // Acceptance is not native content. Read the new phase separately
            // while the completed discussion stays visible in the viewport.
            if !tab.loading.contains_key(&execution)
                && (!tab.initialized.contains(&execution)
                    || tab.archive_refresh.contains(&execution))
            {
                let request = self.next_request;
                self.next_request += 1;
                let tab = &mut self.tabs[index];
                tab.archive_refresh.remove(&execution);
                let mode = if tab.initialized.contains(&execution) {
                    ArchiveRead::Newer(tab.cursors.get(&execution).copied().unwrap_or(0))
                } else {
                    ArchiveRead::Latest
                };
                tab.loading.insert(execution, (request, mode));
                self.backend
                    .archive(execution, mode, request, tab.show_versions);
            }
            return index;
        }
        let placeholder = tab.root;
        let active = self.active_tab == index + 1;
        let index = if let Some(existing) = self
            .tabs
            .iter()
            .enumerate()
            .find_map(|(i, tab)| (i != index && tab.root == root).then_some(i))
        {
            self.tabs.remove(index);
            if self.active_tab > index + 1 {
                self.active_tab -= 1;
            }
            let existing = existing - usize::from(existing > index);
            if active {
                self.active_tab = existing + 1;
            }
            existing
        } else {
            index
        };
        if root != placeholder {
            let queued: Vec<_> = self
                .queued_session_prompts
                .range((placeholder, 0)..=(placeholder, u64::MAX))
                .filter_map(|(&key, (ticket, _, _))| (*ticket == Some(intent)).then_some(key))
                .collect();
            for key in queued {
                if let Some(mut prompt) = self.queued_session_prompts.remove(&key) {
                    prompt.1 = Some(execution);
                    self.queued_session_prompts.insert((root, key.1), prompt);
                }
            }
        }
        let tab = &mut self.tabs[index];
        tab.root = root;
        tab.title = title;
        tab.awaiting_session = false;
        tab.implementation_after = None;
        tab.discussion_after = None;
        if followup {
            tab.scroll_to_end = true;
            tab.remember_phases(
                self.snapshot
                    .iter()
                    .flat_map(|s| &s.commands)
                    .filter(|command| {
                        command.session_root() == placeholder || command.id == execution
                    })
                    .cloned(),
            );
        }
        tab.select_intent(intent, (!discussion).then_some(execution));
        index
    }
}
