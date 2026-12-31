use super::*;

impl App {
    pub fn project(&self) -> Option<&Project> {
        self.available_projects()
            .iter()
            .find(|p| Some(p.id) == self.settings.project)
    }

    pub(crate) fn start_local_factory(&mut self) {
        if self
            .local_startup
            .as_ref()
            .is_some_and(|progress| progress.error.is_none() && progress.connected_at.is_none())
        {
            self.dialog = Some(Dialog::LocalFactory);
            return;
        }
        self.local_startup = Some(Default::default());
        self.dialog = Some(Dialog::LocalFactory);
        if !cfg!(test) {
            if let Err(error) = crate::persistence::save_local_factory_choice() {
                self.record_gui_log(
                    Severity::Error,
                    format!("Could not save local Factory preference: {error:#}"),
                );
                self.notice_error(crate::tr!("Lokale Factory wird gestartet, aber die Auswahl konnte nicht für den nächsten Start gespeichert werden."));
            }
        }
        self.backend.start_local();
    }

    pub(super) fn resume_local_factory(
        &mut self,
        explicit: bool,
        remembered_local: Option<bool>,
    ) -> bool {
        let local = !explicit
            && remembered_local.unwrap_or(
                self.server.trim_end_matches('/') == crate::persistence::LOCAL_FACTORY_URL,
            );
        if local {
            self.start_local_factory();
        }
        local
    }

    pub fn page(&self) -> Page {
        if self.settings.page == Page::Overview
            && !self.online
            && (!self.connecting || self.error.is_some())
        {
            Page::Tasks
        } else {
            self.settings.page
        }
    }

    pub fn navigate(&mut self, target: Target) {
        if !self.online && !matches!(target, Target::Diagnose(_)) {
            self.enter_offline_mode();
            return;
        }
        match target {
            Target::Task(_, task) => self.view_task(task),
            Target::Questions(project, session) => {
                self.set_project(Some(project));
                let root = self
                    .snapshot
                    .as_ref()
                    .and_then(|s| {
                        s.commands.iter().find(|c| {
                            c.session_id() == session && command_project(s, c) == Some(project)
                        })
                    })
                    .map(|c| c.session_root());
                if let Some(root) = root {
                    self.open_question_session(project, root);
                } else {
                    self.notice(crate::tr!("Session ist im aktuellen Serverstand nicht verfügbar. Projekt und Verbindung prüfen."));
                }
            }
            Target::IntentProblem(project, ticket) => {
                self.set_project(Some(project));
                self.open_intent(ticket, None, true);
            }
            Target::Session(project, root) => self.open_session(project, root),
            Target::RunDetails(id) => {
                self.read(crate::tr!("Laufdetails …"), format!("/v1/commands/{id}"))
            }
            Target::Release(project, id) => crate::releases::open(self, project, id),
            Target::Diagnose(project) => {
                if let Some(p) = project {
                    self.set_project(Some(p));
                }
                self.set_page(Page::Diagnostics);
                self.log_source = None;
            }
        }
        self.settings_dirty = true;
    }

    pub fn set_page(&mut self, page: Page) {
        if !self.online && !page.available_offline() {
            return;
        }
        if page == Page::Settings {
            self.dialog = Some(Dialog::FactorySettings);
            return;
        }
        if self.page() == Page::Settings && page != Page::Settings {
            if let Some(settings) = self.factory_settings.take() {
                settings.persist(self);
                self.factory_settings = Some(settings);
            }
        }
        self.remember_view();
        self.settings.page = page;
        self.active_tab = 0;
        self.restore_view();
        self.settings_dirty = true;
        if page == Page::Diagnostics
            && self.online
            && !self.events.initialized
            && !self.events_loading
        {
            self.events_loading = true;
            self.backend.history(None);
        }
    }

    pub(super) fn view_key(&self) -> (Option<ProjectId>, Page) {
        (
            if self.page().global() {
                None
            } else {
                self.settings.project
            },
            self.page(),
        )
    }

    pub(super) fn remember_view(&mut self) {
        self.view_states.insert(
            self.view_key(),
            ViewState {
                query: self.query.clone(),
                filter: self.task_filter,
                sessions_closed: self.sessions_closed,
                detail: self.detail,
            },
        );
    }

    pub(super) fn restore_view(&mut self) {
        let state = self
            .view_states
            .get(&self.view_key())
            .cloned()
            .unwrap_or_default();
        self.query = state.query;
        self.task_filter = state.filter;
        self.sessions_closed = state.sessions_closed;
        self.detail = state.detail;
    }

    pub fn set_project(&mut self, project: Option<ProjectId>) {
        if self.settings.project != project {
            self.remember_view();
            self.settings.project = project;
            self.restore_view();
            self.settings_dirty = true;
        }
    }

    pub(crate) fn select_project(&mut self, project: Option<ProjectId>) {
        if self.settings.project == project {
            return;
        }
        if self.native_project_windows {
            self.project_window_request = project;
        } else {
            self.set_project(project);
            self.active_tab = 0;
        }
    }

    pub fn open_session(&mut self, project: ProjectId, root: CommandId) {
        let intent = self
            .snapshot
            .as_ref()
            .filter(|s| server_supports(s, factory_protocol::intent_history::CAPABILITY))
            .and_then(|s| {
                s.commands
                    .iter()
                    .filter(|c| c.session_root() == root)
                    .max_by_key(|c| (c.created_unix_ms, c.id))
                    .and_then(|c| session_last_task(s, c).map(|ticket| (ticket.id, c.id)))
            });
        if let Some((intent, execution)) = intent {
            self.view_intent_run(intent, Some(execution));
            return;
        }
        self.open_session_view(project, root, None);
    }

    pub(crate) fn manual_session_idle(&self, root: CommandId) -> bool {
        // Turn settlement is independent of manual ownership. A failed native
        // handoff tool must not hide a successful Factory turn's fallback.
        self.snapshot.as_ref().is_some_and(|s| {
            s.commands.iter().any(|c| c.session_root() == root)
                && !s
                    .deferred_manual_turns
                    .iter()
                    .any(|c| c.session_root() == root && c.state == CommandState::Pending)
                && !s.commands.iter().any(|c| {
                    c.session_root() == root
                        && matches!(c.state, CommandState::Pending | CommandState::Accepted)
                })
                && !s
                    .questions
                    .iter()
                    .any(|q| q.session_id == agent_session_id(root) && question_blocks_prompt(q))
                && !self.settings.pending.iter().any(|r| {
                    r.server == self.server
                        && (r.path == format!("/v1/commands/{root}/manual")
                            || r.path == format!("/v1/commands/{root}/manual-prompt")
                            || r.path == format!("/v1/commands/{root}/queued-prompt"))
                })
        })
    }

    pub(crate) fn native_prompt_queue(&self, root: CommandId) -> bool {
        self.snapshot.as_ref().is_some_and(|s| {
            server_supports(s, SESSION_PROMPT_QUEUE_CAPABILITY)
                && s.commands.iter().any(|c| {
                    c.session_root() == root
                        && matches!(c.state, CommandState::Pending | CommandState::Accepted)
                        && c.agent_progress.as_ref().is_none_or(|p| {
                            matches!(
                                p.phase,
                                AgentPhase::Starting
                                    | AgentPhase::Running
                                    | AgentPhase::WaitingInput
                            )
                        })
                        && (implementer_needs_review_snapshot(c)
                            || c.agent_spec.as_ref().is_some_and(|spec| {
                                spec.manual_turn
                                    || spec.discussion
                                    || factory_protocol::directs::is_manual_role(&spec.role)
                            }))
                        && s.runners.iter().any(|runner| {
                            runner.id == c.runner_id
                                && runner
                                    .capabilities
                                    .iter()
                                    .any(|cap| cap == SESSION_PROMPT_QUEUE_CAPABILITY)
                        })
                })
        })
    }

    pub(crate) fn session_chat_blocker(&self, root: CommandId) -> Option<&'static str> {
        design::pending(self.settings.pending.iter().any(|r| r.server == self.server
            && (r.path == format!("/v1/commands/{root}/manual") || r.path == format!("/v1/commands/{root}/manual-prompt")
                || r.path == format!("/v1/commands/{root}/queued-prompt"))))
            .or_else(|| self.snapshot.as_ref().and_then(|s| s.deferred_manual_turns.iter().find(|c|
                c.session_root() == root)).map(|turn| if turn.state == CommandState::Failed {
                    crate::tr!("Diese Session kann nicht fortgesetzt werden. Starte den Intent über „Jetzt implementieren“ neu.")
                } else {
                    crate::tr!("Ein Chat-Prompt wartet bereits auf den laufenden Turn.")
                }))
    }

    pub(crate) fn open_question_session(&mut self, project: ProjectId, root: CommandId) {
        self.open_session(project, root);
        if let Some(tab) = self
            .tabs
            .iter_mut()
            .find(|tab| tab.root == root && tab.project == project)
        {
            tab.selected_execution = None;
            tab.scroll_to_end = true;
            tab.follow = true;
        }
    }

    pub(crate) fn open_intent_execution(
        &mut self,
        project: ProjectId,
        root: CommandId,
        execution: CommandId,
    ) {
        self.open_session_view(project, root, Some(execution));
    }

    pub(crate) fn open_intent_session(
        &mut self,
        project: ProjectId,
        root: CommandId,
        execution: CommandId,
        status: TicketState,
    ) {
        if status.completed() {
            self.open_session(project, root);
        } else {
            self.open_intent_execution(project, root, execution);
        }
    }

    pub(crate) fn submitted_session_prompts(
        &mut self,
        index: usize,
    ) -> BTreeMap<u64, (crate::conversation::SubmittedPrompt, Color32)> {
        let tab = &self.tabs[index];
        let mut prompts = BTreeMap::new();
        let archived_messages: BTreeSet<_> = tab
            .archives
            .values()
            .flatten()
            .filter_map(|entry| entry.message["id"].as_str())
            .collect();
        // The delivery ledger is not transcript history. A consumed prompt must
        // not become a new tail placeholder when its native message is outside
        // the loaded history window (including after reopening a session).
        let terminal_prompts: BTreeSet<_> = self
            .snapshot
            .iter()
            .flat_map(|s| &s.prompt_deliveries)
            .filter(|s| s.is_terminal())
            .map(|s| queued_prompt_message_id(s.prompt_request_id))
            .collect();

        for request in self
            .settings
            .pending
            .iter()
            .filter(|r| r.server == self.server && prompt_targets_root(r, tab, tab.root))
        {
            if let Some(mut prompt) =
                crate::conversation::SubmittedPrompt::from_request(&request.body)
            {
                prompt.transferring = self.in_flight.contains(&request.id);
                if request.path.ends_with("/queued-prompt") || request.path.ends_with("/inputs") {
                    prompt.native_message_id =
                        serde_json::from_value(request.body["request_id"].clone())
                            .ok()
                            .map(queued_prompt_message_id);
                }
                if !prompt.native_message_id.as_ref().is_some_and(|id| {
                    archived_messages.contains(id.as_str()) || terminal_prompts.contains(id)
                }) {
                    prompts.insert(
                        request.id,
                        (prompt, crate::conversation::PENDING_PROMPT_MARKER),
                    );
                }
            }
        }
        let mut archived = Vec::new();
        let direct = tab
            .direct_id
            .and_then(|id| self.snapshot.as_ref()?.directs.iter().find(|d| d.id == id));
        let queue = |id| self.queued_session_prompts.range((id, 0)..=(id, u64::MAX));
        for (&key, (ticket_id, execution, prompt)) in queue(tab.root).chain(
            tab.direct_id
                .filter(|id| *id != tab.root)
                .into_iter()
                .flat_map(queue),
        ) {
            let ticket = self
                .snapshot
                .as_ref()
                .and_then(|s| s.tickets.iter().find(|t| Some(t.id) == *ticket_id));
            let preparing_direct = direct.filter(|d| key.0 == d.id && execution.is_none());
            let command = execution
                .or_else(|| ticket.and_then(|t| t.execution_command))
                .or_else(|| preparing_direct.and_then(|d| d.root_command_id));
            let durable_history = !crate::intent_history_view::enabled(self, index)
                && tab.direct_id.is_none()
                && prompt.native_message_id.is_none()
                && command.is_some_and(|id| {
                    self.snapshot.as_ref().is_some_and(|snapshot| {
                        snapshot.commands.iter().any(|command| {
                            command.id == id
                                && matches!(
                                    command.state,
                                    CommandState::Succeeded | CommandState::Failed
                                )
                                && command
                                    .agent_spec
                                    .as_ref()
                                    .is_some_and(|spec| spec.manual_turn)
                        })
                    })
                });
            if prompt.native_message_id.as_ref().is_some_and(|id| {
                archived_messages.contains(id.as_str()) || terminal_prompts.contains(id)
            }) || (prompt.native_message_id.is_none()
                && command
                    .is_some_and(|id| archived_messages.contains(agent_message_id(id).as_str())))
                || durable_history
                || prompt.steering.is_some_and(|(command, prompt)| {
                    self.snapshot.as_ref().is_some_and(|s| {
                        s.prompt_deliveries.iter().any(|d| {
                            d.command_id == command
                                && d.prompt_request_id == prompt
                                && d.is_terminal()
                        })
                    })
                })
            {
                archived.push(key);
                continue;
            }
            let run = command.and_then(|id| {
                self.snapshot.as_ref().and_then(|s| {
                    s.commands
                        .iter()
                        .chain(&s.deferred_manual_turns)
                        .find(|c| c.id == id)
                })
            });
            // An unsent turn never gets its own native archive ID. Retire its
            // local placeholder with the confirmed retry, before removing that
            // retry's queue entry during this same pass.
            if direct.is_some()
                && prompt.native_message_id.is_none()
                && run.is_some_and(|c| c.state == CommandState::Failed)
                && queue(key.0).any(|(&(session, later), (_, retry, input))| {
                    if session != key.0
                        || later <= key.1
                        || input.native_message_id.is_some()
                        || !prompt.same_chat_input(input)
                    {
                        return false;
                    }
                    retry.is_some_and(|id| {
                        Some(id) != command
                            && (archived_messages.contains(agent_message_id(id).as_str())
                                || self.snapshot.as_ref().is_some_and(|s| {
                                    s.commands.iter().any(|c| {
                                        c.id == id
                                            && c.session_root() == tab.root
                                            && crate::directs::prompt_received(c)
                                    })
                                }))
                    })
                })
            {
                archived.push(key);
                continue;
            }
            let color = if ticket.is_some_and(|t| t.status == TicketState::Cancelled)
                || preparing_direct.is_some_and(|d| d.preparation_failed)
                || run.is_some_and(|c| c.state == CommandState::Failed)
            {
                RED
            } else if direct.is_some()
                && prompt.native_message_id.is_none()
                && (run.is_some_and(crate::directs::prompt_received)
                    || command == direct.and_then(|d| d.current_command_id)
                        && crate::tab_activity::session(self, index)
                            == Some(factory_protocol::desktop_reads::TabSessionStatus::Working))
            {
                BLUE
            } else {
                crate::conversation::PENDING_PROMPT_MARKER
            };
            let mut prompt = prompt.clone();
            prompt.execution = command;
            prompts.insert(key.1, (prompt, color));
        }
        for key in archived {
            self.queued_session_prompts.remove(&key);
        }
        if let Some(snapshot) = &self.snapshot {
            for state in &snapshot.prompt_deliveries {
                let id = queued_prompt_message_id(state.prompt_request_id);
                if state.is_terminal()
                    || archived_messages.contains(id.as_str())
                    || !snapshot
                        .commands
                        .iter()
                        .any(|c| c.id == state.command_id && c.session_root() == tab.root)
                    || prompts
                        .values()
                        .any(|(p, _)| p.native_message_id.as_deref() == Some(&id))
                {
                    continue;
                }
                let mut prompt = crate::conversation::SubmittedPrompt::new(
                    &state.prompt,
                    state.attachments.iter().map(String::as_str),
                );
                prompt.native_message_id = Some(id);
                prompt.steering = Some((state.command_id, state.prompt_request_id));
                prompt.execution = Some(state.command_id);
                prompts.insert(
                    u64::MAX - state.sequence,
                    (prompt, crate::conversation::PENDING_PROMPT_MARKER),
                );
            }
        }
        if let Some(deferred) = self
            .snapshot
            .as_ref()
            .and_then(|s| {
                s.deferred_manual_turns
                    .iter()
                    .find(|c| c.session_root() == tab.root)
            })
            .filter(|c| {
                !self
                    .queued_session_prompts
                    .range((tab.root, 0)..=(tab.root, u64::MAX))
                    .any(|(_, (_, execution, _))| *execution == Some(c.id))
            })
        {
            if let Some(spec) = &deferred.agent_spec {
                let color = if deferred.state == CommandState::Failed {
                    RED
                } else {
                    crate::conversation::PENDING_PROMPT_MARKER
                };
                prompts.insert(
                    u64::MAX,
                    (
                        crate::conversation::SubmittedPrompt::from_agent(spec)
                            .with_image_namespace(("command", deferred.id)),
                        color,
                    ),
                );
            }
        }
        prompts
    }

    pub(crate) fn session_prompt_pending(&self, index: usize) -> bool {
        let tab = &self.tabs[index];
        (tab.selected_execution.is_none() || crate::intent_history_view::enabled(self, index))
            && self.tab_prompt_pending(index)
    }

    pub(crate) fn session_prompt_transferring(&self, index: usize) -> bool {
        let tab = &self.tabs[index];
        self.settings.pending.iter().any(|request| {
            request.server == self.server
                && self.in_flight.contains(&request.id)
                && prompt_targets_root(request, tab, tab.root)
        })
    }

    pub(crate) fn tab_prompt_pending(&self, index: usize) -> bool {
        self.tab_prompt_pending_for(index, self.tabs[index].root)
    }

    pub(crate) fn tab_prompt_pending_for(&self, index: usize, root: CommandId) -> bool {
        let tab = &self.tabs[index];
        self.settings
            .pending
            .iter()
            .any(|r| r.server == self.server && prompt_targets_root(r, tab, root))
    }

    pub(crate) fn question_answer_pending(&self, question: &Question) -> bool {
        let path = format!("/v1/questions/{}/answer", question.id);
        self.settings
            .pending
            .iter()
            .any(|r| r.server == self.server && r.method == "POST" && r.path == path)
    }

    pub(super) fn open_session_view(
        &mut self,
        project: ProjectId,
        root: CommandId,
        execution: Option<CommandId>,
    ) {
        if self.snapshot.as_ref().is_some_and(|s| {
            s.server_capabilities
                .iter()
                .any(|c| c == factory_protocol::desktop_reads::CAPABILITY)
        }) && self.session_context_loading.insert(root)
        {
            self.backend.session_context(root, None);
        }
        if !self.online {
            return;
        }
        if let Some(direct) = self
            .snapshot
            .as_ref()
            .and_then(|s| {
                s.directs
                    .iter()
                    .find(|d| d.project_id == project && d.root_command_id == Some(root))
            })
            .cloned()
        {
            self.open_direct(&direct);
            return;
        }
        if self.snapshot.as_ref().is_none_or(|s| {
            !s.commands
                .iter()
                .any(|c| c.session_root() == root && command_project(s, c) == Some(project))
        }) {
            self.notice(crate::tr!("Session ist im aktuellen Serverstand nicht verfügbar. Projekt und Verbindung prüfen."));
            return;
        }
        if let Some(index) = self.tabs.iter().position(|t| t.root == root) {
            let tab = &mut self.tabs[index];
            if tab.selected_execution != execution {
                tab.selected_execution = execution;
                tab.follow = true;
            }
            self.active_tab = index + 1;
            return;
        }
        let title = self
            .snapshot
            .as_ref()
            .and_then(|s| {
                s.commands
                    .iter()
                    .find(|c| c.session_root() == root)
                    .map(|c| session_title(s, c))
            })
            .unwrap_or_else(|| root.to_string());
        self.push_session_tab(project, root, title, None);
        self.tabs.last_mut().unwrap().selected_execution = execution;
    }

    pub(crate) fn open_direct(&mut self, direct: &directs::Direct) {
        let title = self
            .snapshot
            .as_ref()
            .map(|s| crate::directs::title(s, direct))
            .unwrap_or_else(|| crate::tr!("Chat").into());
        self.open_direct_tab(direct.project_id, direct.id, direct.root_command_id, title);
    }

    pub(crate) fn open_direct_tab(
        &mut self,
        project: ProjectId,
        id: CommandId,
        root: Option<CommandId>,
        title: String,
    ) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.direct_id == Some(id)) {
            self.active_tab = index + 1;
        } else if let Some(index) = self.tabs.iter().position(|tab| {
            tab.direct_id.is_none()
                && tab.intent.is_none()
                && !tab.merger
                && tab.project == project
                && root == Some(tab.root)
        }) {
            self.tabs[index].direct_id = Some(id);
            self.active_tab = index + 1;
        } else {
            self.push_session_tab(project, root.unwrap_or(id), title, Some(id));
        }
    }

    pub(crate) fn push_session_tab(
        &mut self,
        project: ProjectId,
        root: CommandId,
        title: String,
        direct_id: Option<CommandId>,
    ) {
        self.tabs
            .push(Self::new_session_tab(project, root, title, direct_id));
        self.active_tab = self.tabs.len();
    }

    pub(crate) fn new_session_tab(
        project: ProjectId,
        root: CommandId,
        title: String,
        direct_id: Option<CommandId>,
    ) -> SessionTab {
        SessionTab {
            merger: false,
            merger_draft: String::new(),
            merger_prompt_request: None,
            merger_sent_prompt: None,
            merger_poll: Instant::now(),
            merger_reading: false,
            merger_read_error: None,
            merger_blocker: None,
            merger_preparing: true,
            merger_git: Vec::new(),
            merger_events: Vec::new(),
            merger_handoffs: Vec::new(),
            merger_validations: Vec::new(),
            merger_integration: None,
            merger_tasks: Vec::new(),
            merger_git_before: None,
            merger_tasks_before: None,
            merger_tasks_next: None,
            merger_cleared_through_ms: None,
            merger_git_next: None,
            execution_details: BTreeMap::new(),
            question_details: BTreeMap::new(),
            question_details_failed: false,
            question_details_loading: BTreeSet::new(),
            execution_details_loading: BTreeSet::new(),
            intent_caption: None,
            intent: None,
            phase_log: None,
            intent_settings: Default::default(),
            intent_history: Default::default(),
            sidebar_visible: false,
            awaiting_session: false,
            intent_context_placeholder: false,
            implementation_after: None,
            discussion_after: None,
            phase_commands: BTreeMap::new(),
            direct_id,
            direct_options: Default::default(),
            scroll_to_end: false,
            selected_execution: None,
            initialized: BTreeSet::new(),
            message_positions: BTreeMap::new(),
            position_observed_at: BTreeMap::new(),
            root,
            project,
            title,
            archives: BTreeMap::new(),
            archive_indices: BTreeMap::new(),
            cursors: BTreeMap::new(),
            older_cursors: BTreeMap::new(),
            older_requested: false,
            history_prepended: false,
            statuses: BTreeMap::new(),
            loading: BTreeMap::new(),
            archive_errors: BTreeMap::new(),
            follow: true,
            show_versions: false,
            archive_refresh: BTreeSet::new(),
            archive_retry: None,
        }
    }
}
