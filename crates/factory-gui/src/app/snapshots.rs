use super::*;

impl App {
    pub(super) fn receive_snapshot(&mut self, mut s: Snapshot) {
        // A delayed poll from this boot is not a server reset and
        // must not resurrect the Engineer's pre-clear native root.
        if self
            .snapshot
            .as_ref()
            .is_some_and(|old| old.boot_id == s.boot_id && old.event_cursor > s.event_cursor)
        {
            return;
        }
        if let Some(old) = &self.snapshot {
            if old.boot_id != s.boot_id {
                self.header_presence = None;
            } else {
                // A live row may have overtaken the view request or a cached scroll page.
                let known = old
                    .tickets
                    .iter()
                    .map(|t| (t.id, t))
                    .collect::<std::collections::HashMap<_, _>>();
                for ticket in &mut s.tickets {
                    if let Some(newer) = known
                        .get(&ticket.id)
                        .filter(|t| t.revision.0 > ticket.revision.0)
                    {
                        ticket.clone_from(newer);
                    }
                }
            }
        }
        // Question receipts can update the current snapshot before
        // the next compact poll drops all answered-question rows.
        // Preserve that full revision in the selected session, not
        // the older version from its initial context read.
        for tab in &mut self.tabs {
            for source in self
                .snapshot
                .iter()
                .map(|s| s.as_ref())
                .chain(std::iter::once(&s))
            {
                let questions = source
                    .questions
                    .iter()
                    .filter(|q| tab.has_question(source, q))
                    .cloned()
                    .collect::<Vec<_>>();
                for question in questions {
                    tab.remember_question(&question);
                }
            }
        }
        if s.server_capabilities
            .iter()
            .any(|c| c == factory_protocol::desktop_reads::CAPABILITY)
        {
            // Compact snapshots describe current work, not the membership
            // of an already open conversation. Retain every observed turn
            // before replacing the snapshot, including background tabs.
            for tab in &mut self.tabs {
                let turns = self
                    .snapshot
                    .iter()
                    .map(|old| old.as_ref())
                    .chain(std::iter::once(&s))
                    .flat_map(|source| source.commands.iter())
                    .filter(|command| {
                        command.kind == CommandKind::RunAgent && command.session_root() == tab.root
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                tab.remember_phases(turns);
            }
            if let Some(tab) = self
                .active_tab
                .checked_sub(1)
                .and_then(|i| self.tabs.get_mut(i))
            {
                let refreshed = s
                    .commands
                    .iter()
                    .filter(|c| {
                        tab.phase_commands.contains_key(&c.id)
                            || tab.intent.is_some_and(|id| {
                                c.agent_spec.as_ref().is_some_and(|spec| {
                                    spec.role == "reviewer" && spec.review_of == Some(id)
                                })
                            })
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                tab.remember_phases(refreshed);
                for command in tab.phase_commands.values() {
                    if !s.commands.iter().any(|c| c.id == command.id) {
                        s.commands.push(command.clone());
                    }
                }
                s.commands.sort_by_key(|c| (c.created_unix_ms, c.id));
            }
            if let Some(tab) = self
                .active_tab
                .checked_sub(1)
                .and_then(|i| self.tabs.get(i))
            {
                if let Some(old) = &self.snapshot {
                    for ticket in old.tickets.iter().filter(|t| Some(t.id) == tab.intent) {
                        if !s.tickets.iter().any(|t| t.id == ticket.id) {
                            s.tickets.push(ticket.clone());
                        }
                    }
                    for command in old.commands.iter().filter(|c| c.session_root() == tab.root) {
                        if !s.commands.iter().any(|c| c.id == command.id) {
                            s.commands.push(command.clone());
                        }
                    }
                    for stream in old
                        .streams
                        .iter()
                        .filter(|stream| s.commands.iter().any(|c| c.stream_id == stream.id))
                    {
                        if !s.streams.iter().any(|w| w.id == stream.id) {
                            s.streams.push(stream.clone());
                        }
                    }
                    for question in &mut s.questions {
                        if let Some(full) = tab
                            .question_details
                            .get(&question.id)
                            .filter(|q| {
                                q.update_seq == question.update_seq
                                    && q.state == question.state
                                    && !question_metadata_only(q)
                            })
                            .or_else(|| {
                                old.questions.iter().find(|q| {
                                    q.id == question.id
                                        && q.update_seq == question.update_seq
                                        && q.state == question.state
                                        && !question_metadata_only(q)
                                })
                            })
                        {
                            *question = full.clone();
                        }
                    }
                    if old.questions.iter().any(|q| {
                        q.state != QuestionState::Answered
                            && old
                                .commands
                                .iter()
                                .any(|c| c.id == q.command_id && c.session_root() == tab.root)
                            && !s.questions.iter().any(|new| new.id == q.id)
                    }) && !tab.question_details_failed
                        && self.session_context_loading.insert(tab.root)
                    {
                        self.backend.session_context(tab.root, None);
                    }
                }
            }
        }
        s.intent_archive_context
            .retain(|ticket| !self.confirmed_intent_deletions.contains(&ticket.id));
        self.intent_archive_refs = s
            .intent_archive_context
            .iter()
            .map(|ticket| ticket.id)
            .collect();
        s.tickets.append(&mut s.intent_archive_context);
        if let Some(old) = &self.snapshot {
            let previous = old.event_cursor;
            let project = self.settings.project;
            for failure in s.release_failures.iter().filter(|f| {
                Some(f.project) == project && f.sequence > previous && f.sequence <= s.event_cursor
            }) {
                self.push_scoped_toast(
                    ToastKind::Error,
                    self.toast_logo(Some(failure.project)),
                    crate::tr!("Release fehlgeschlagen. Details stehen im Release-Log.").into(),
                    Some(failure.project),
                );
            }
        }
        // A poll started before a successful DELETE can arrive
        // after its receipt. It must not resurrect the intent.
        s.tickets
            .retain(|ticket| !self.confirmed_intent_deletions.contains(&ticket.id));
        if let Some(previous) = &self.snapshot {
            let offline: Vec<_> = s
                .runners
                .iter()
                .filter(|runner| {
                    runner.connection == ConnectionState::Unreachable
                        && previous.runners.iter().any(|old| {
                            old.id == runner.id && old.connection != ConnectionState::Unreachable
                        })
                })
                .map(|runner| runner.name.clone())
                .collect();
            for name in offline {
                self.project_notice(
                    ToastKind::Warning,
                    None,
                    crate::tr!("Runner offline: {name}", name = name),
                );
            }
        }
        if let Some(previous) = &self.snapshot {
            for runner in &s.runners {
                if previous
                    .runners
                    .iter()
                    .any(|old| old.id == runner.id && old.connection != runner.connection)
                {
                    if self.runner_log.len() >= 200 {
                        self.runner_log.pop_front();
                    }
                    let severity = if runner.connection == ConnectionState::Online {
                        crate::diagnostics::Severity::Info
                    } else {
                        crate::diagnostics::Severity::Warn
                    };
                    self.runner_log.push_back((
                        crate::overview::now_ms(),
                        runner.id,
                        severity,
                        format!("Runner connection state: {:?}", runner.connection),
                    ));
                }
            }
        }
        let direct_preparation_failed = self.snapshot.as_ref().is_some_and(|old| {
            s.directs.iter().any(|direct| {
                direct.preparation_failed
                    && old
                        .directs
                        .iter()
                        .any(|previous| previous.id == direct.id && !previous.preparation_failed)
            })
        });
        if let Some(old) = &self.snapshot {
            for direct in &s.directs {
                if let Some(command) = s.commands.iter().find(|c| {
                    Some(c.id) == direct.current_command_id
                        && c.kind == CommandKind::RunAgent
                        && crate::directs::prompt_received(c)
                }) {
                    if !old
                        .commands
                        .iter()
                        .any(|c| c.id == command.id && crate::directs::prompt_received(c))
                    {
                        eprintln!(
                            "direct_start event=marker_blue client=desktop command={} at_ms={}",
                            command.id,
                            crate::overview::now_ms()
                        );
                    }
                }
            }
        }
        // Acceptance of a prompt is not confirmation that OpenCode received it.
        // Report later Runner failures too, once, without replaying historical errors.
        let failed_prompts: Vec<_> = s.commands.iter().chain(&s.deferred_manual_turns)
                        .filter(|command| command.state == CommandState::Failed
                            && command.agent_spec.as_ref().is_some_and(|spec| spec.manual_turn)
                            && !self.reported_session_failures.contains(&command.id)
                            && (self.queued_session_prompts.values().any(|(_, execution, _)|
                                *execution == Some(command.id))
                                || self.snapshot.as_ref().is_some_and(|old|
                                    old.boot_id == s.boot_id && old.commands.iter().chain(&old.deferred_manual_turns)
                                        .any(|previous| previous.id == command.id && previous.state != CommandState::Failed))))
                        .map(|command| {
                            let project = s.streams.iter().find(|stream| stream.id == command.stream_id).map(|stream| stream.project_id);
                            let progress = match &command.result {
                                Some(CommandOutput::Agent { agent }) => Some(agent),
                                _ => command.agent_progress.as_ref(),
                            };
                            let summary = progress.map_or("", |progress| progress.summary.as_str());
                            let message = match summary {
                                _ if summary.starts_with(factory_protocol::releases::CONTINUATION_NOT_SENT) => crate::tr!(
                                    "Der Folgeprompt wurde nicht gesendet."),
                                WORKSPACE_IDENTITY_FAILURE => crate::tr!(
                                    "Worktree konnte nicht verifiziert werden. Der Prompt wurde nicht gesendet. Runner-Zuordnung und Worktree prüfen."),
                                WORKSPACE_SCRATCH_WRITE_FAILURE => crate::tr!(
                                    "Workspace-Prüfung konnte nicht schreiben. Der Prompt wurde nicht gesendet. Speicherplatz und Schreiblimit des Runners prüfen."),
                                _ => crate::tr!("Session-Prompt fehlgeschlagen. Details stehen im Log."),
                            };
                            (command.id, project, message, summary.to_owned())
                        }).collect();
        for (id, project, message, summary) in failed_prompts {
            self.reported_session_failures.insert(id);
            self.project_notice(ToastKind::Error, project, message);
            self.action_errors.push((
                crate::overview::now_ms(),
                format!("Session-Prompt ({id}): {summary}"),
            ));
            if self.action_errors.len() > 50 {
                self.action_errors.remove(0);
            }
        }
        if self
            .snapshot
            .as_ref()
            .is_some_and(|old| old.event_cursor > s.event_cursor)
        {
            self.intent_archive = Default::default();
            self.opening_archived_intent = None;
            self.task_payloads.clear();
            self.events.clear();
            self.log_view = Default::default();
            self.event_cursor = 0;
            self.event_before = None;
            self.events_loading = false;
            self.notifications.clear();
            self.notifications_initialized = false;
            self.latest_notification = 0;
            self.factory_flow.clear_activity();
            for tab in &mut self.tabs {
                tab.archives.clear();
                tab.archive_indices.clear();
                tab.phase_commands.clear();
                tab.question_details.clear();
                tab.question_details_loading.clear();
                tab.question_details_failed = false;
                tab.initialized.clear();
                tab.message_positions.clear();
                tab.position_observed_at.clear();
                tab.cursors.clear();
                tab.older_cursors.clear();
                tab.older_requested = false;
                tab.history_prepended = false;
                tab.follow = true;
                tab.statuses.clear();
                tab.loading.clear();
                tab.archive_errors.clear();
                tab.discussion_after = None;
            }
            self.notice(crate::tr!("Serverstand zurückgesetzt. Verlaufsdaten werden neu abgeglichen; offene Anfragen bleiben zur Prüfung erhalten."));
        }
        if self
            .settings
            .project
            .is_none_or(|p| !s.projects.iter().any(|v| v.id == p))
        {
            self.settings.project = s.projects.first().map(|p| p.id);
        }
        if let Some(old) = self
            .snapshot
            .as_ref()
            .filter(|old| old.boot_id == s.boot_id)
        {
            // Scoped snapshots may omit the Engineer; omission is
            // not deletion of its persistent project entry.
            for direct in old.directs.iter().filter(|d| d.release_agent) {
                if !s.directs.iter().any(|d| d.id == direct.id) {
                    s.directs.push(direct.clone());
                }
            }
        }
        if let Some(old) = self
            .snapshot
            .as_ref()
            .filter(|old| old.boot_id == s.boot_id && old.event_cursor <= s.event_cursor)
        {
            // A poll started before a repair receipt can still carry the old queue.
            for (project, state) in &mut s.project_sync {
                if let Some(newer) = old
                    .project_sync
                    .get(project)
                    .filter(|old| old.revision > state.revision)
                {
                    *state = newer.clone();
                }
            }
            // A snapshot in flight can predate the answer's write receipt.
            let previous: std::collections::HashMap<_, _> =
                old.questions.iter().map(|q| (q.id, q)).collect();
            for question in &mut s.questions {
                if let Some(newer) = previous
                    .get(&question.id)
                    .filter(|newer| newer.update_seq.0 > question.update_seq.0)
                {
                    *question = (**newer).clone();
                }
            }
            // A poll in flight must not undo a newer intent context or write receipt.
            let queued: std::collections::HashMap<_, _> = old
                .tickets
                .iter()
                .filter(|t| t.status != TicketState::Draft)
                .map(|t| (t.id, t))
                .collect();
            for ticket in &mut s.tickets {
                if let Some(newer) = queued
                    .get(&ticket.id)
                    .filter(|newer| newer.revision.0 > ticket.revision.0)
                {
                    *ticket = (**newer).clone();
                }
            }
        }
        self.cache_projects(&s.projects);
        self.confirmed_session_prompts
            .retain(|_, confirmed| !s.tickets.iter().any(|ticket| ticket.id == confirmed.id));
        let before = self.settings.question_drafts.len();
        self.settings.question_drafts.retain(|draft| {
            draft.server != self.server
                || !s
                    .questions
                    .iter()
                    .any(|q| q.id == draft.question && q.state == QuestionState::Answered)
        });
        self.settings_dirty |= self.settings.question_drafts.len() != before;
        for state in &s.prompt_deliveries {
            if self.observe_delivery(state) {
                continue;
            }
            if let Some(error) = state.error.as_ref().filter(|error| {
                !self.snapshot.as_ref().is_some_and(|old| {
                    old.prompt_deliveries.iter().any(|previous| {
                        previous.operation_id == state.operation_id
                            && previous.error.as_ref() == Some(error)
                    })
                })
            }) {
                self.notice_error(error.clone());
            }
        }
        self.snapshot = Some(std::sync::Arc::new(s));
        if let Some(snapshot) = &self.snapshot {
            crate::local_runners::reconcile(
                &mut self.local_runners,
                &self.server,
                &snapshot.runners,
            );
        }
        if direct_preparation_failed {
            self.notice_error(crate::tr!(
                "Chat konnte nicht gestartet werden. Details stehen im Log."
            ));
        }
        self.factory_connected();
    }

    pub(super) fn factory_connected(&mut self) {
        let became_online = !self.online;
        let restored = became_online && self.updated.is_some();
        let reconnected = restored || (became_online && self.error.is_some());
        self.updated = Some(Instant::now());
        self.online = true;
        // Reconcile on every actual connection, not only when the
        // user configures it. A Factory outage can outlive a runner.
        if became_online {
            self.restore_local_runners_at = Some(Instant::now());
        }
        self.connecting = false;
        if let Some(progress) = self.local_startup.as_mut().filter(|progress| {
            progress.current == crate::local_startup::Step::Connection
                && progress.error.is_none()
                && progress.connected_at.is_none()
        }) {
            progress.connected();
        }
        self.error = None;
        if restored {
            self.record_gui_log(
                Severity::Info,
                crate::tr!("Wieder mit der Factory verbunden.").into(),
            );
        } else if became_online {
            self.record_gui_log(Severity::Info, "Factory connection established.".into());
        }
        let save_connection = |connection: &crate::persistence::RememberedFactory| {
            if cfg!(test) {
                Ok(())
            } else {
                crate::persistence::save_remembered_factory(connection)
            }
        };
        match self.remember_confirmed_connection(crate::persistence::save_connection_token, save_connection) {
            Ok(true) if !cfg!(test) => self.backend.persist(self.settings.clone()),
            Ok(_) => {},
            Err(_) => self.project_notice(ToastKind::Warning, None, crate::tr!("Verbunden, aber die Verbindung konnte nicht für den nächsten Start gespeichert werden.")),
        }
        self.sync_offline_tasks(reconnected);
        self.reconcile_deliveries(Instant::now(), reconnected);
    }
}
