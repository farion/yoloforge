use super::*;

impl App {
    pub(crate) fn poll_tabs(&mut self) {
        if !self.online {
            return;
        }
        let selected = self
            .active_tab
            .checked_sub(1)
            .and_then(|index| self.tabs.get(index))
            .map(|tab| (tab.project, tab.root, tab.intent));
        let assigned_intents = self
            .tabs
            .iter()
            .filter(|tab| {
                tab.awaiting_session
                    && tab.implementation_after.is_none()
                    && tab.discussion_after.is_none()
            })
            .filter_map(|tab| tab.intent.map(|intent| (intent, tab.phase_log)))
            .filter(|(id, _)| {
                self.snapshot.as_ref().is_some_and(|s| {
                    s.tickets
                        .iter()
                        .find(|ticket| ticket.id == *id)
                        .is_some_and(|ticket| {
                            current_intent_run(s, ticket)
                                .is_some_and(|run| intent_run_stage(run) != "Orchestrator")
                        })
                })
            })
            .collect::<Vec<_>>();
        for (id, phase) in assigned_intents {
            self.select_intent_tab(id, None);
            self.tabs[self.active_tab - 1].phase_log = phase;
        }
        let mut index = 0;
        while index < self.tabs.len() {
            index = self.resolve_discussion_transition(index) + 1;
        }
        self.active_tab = selected
            .and_then(|(project, root, intent)| {
                self.tabs.iter().position(|tab| {
                    tab.project == project
                        && if intent.is_some() {
                            tab.intent == intent
                        } else {
                            tab.root == root
                        }
                })
            })
            .map_or(0, |index| index + 1);
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        for tab in self.tabs.iter_mut().filter(|tab| !tab.awaiting_session) {
            if tab.archive_retry.is_some_and(|at| at <= Instant::now()) {
                tab.archive_refresh
                    .extend(tab.archive_errors.keys().copied());
                tab.archive_retry = None;
            }
            if tab.intent.is_some()
                && server_supports(snapshot, factory_protocol::intent_history::CAPABILITY)
                && !tab.intent_history.presented
            {
                continue;
            }
            tab.start_requested_older(snapshot, &self.backend, &mut self.next_request);
            if let Some(command) = viewed_execution(snapshot, tab.root, tab.selected_execution) {
                let stale = tab.execution_details.get(&command.id).is_none_or(|detail| {
                    detail.state != command.state
                        || detail.agent_progress.as_ref().map(|p| p.phase)
                            != command.agent_progress.as_ref().map(|p| p.phase)
                });
                if stale && tab.execution_details_loading.insert(command.id) {
                    self.backend.session_execution(tab.root, command.id);
                }
            }
            // Only initial loads and explicit reconnect/catch-up work issue
            // reads. Live changes arrive through the shared SSE subscription.
            let unified = tab.intent.is_some()
                && server_supports(snapshot, factory_protocol::intent_history::CAPABILITY);
            // A short review can first appear alongside the subsequent merge.
            // Each new Intent run needs its own baseline even if a final delta
            // arrived before the first read.
            let all_runs = unified || tab.showing_intent_integrator(Some(snapshot));
            let commands = tab
                .archive_sources(snapshot)
                .into_iter()
                .enumerate()
                .filter_map(|(i, id)| {
                    let refresh = tab.archive_refresh.contains(&id);
                    if tab.loading.contains_key(&id)
                        || tab.archive_errors.contains_key(&id) && !refresh
                    {
                        return None;
                    }
                    if !tab.initialized.contains(&id) {
                        return (all_runs || i == 0).then_some(id);
                    }
                    (refresh && !tab.statuses.get(&id).is_some_and(|s| s.final_scan_complete))
                        .then_some(id)
                })
                .collect::<Vec<_>>();
            if !commands.is_empty() {
                let slots = 4usize.saturating_sub(tab.loading.len());
                for id in commands.into_iter().take(slots) {
                    tab.archive_refresh.remove(&id);
                    let request = self.next_request;
                    self.next_request += 1;
                    let mode = if tab.initialized.contains(&id) {
                        ArchiveRead::Newer(tab.cursors.get(&id).copied().unwrap_or(0))
                    } else {
                        ArchiveRead::Latest
                    };
                    tab.loading.insert(id, (request, mode));
                    self.backend.archive(id, mode, request, tab.show_versions);
                }
            }
        }
    }

    pub(crate) fn load_older_archive(&mut self, index: usize) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let tab = &mut self.tabs[index];
        if !self.online || tab.loading_older() || tab.older_archive(snapshot).is_none() {
            return;
        }
        tab.older_requested = true;
        tab.start_requested_older(snapshot, &self.backend, &mut self.next_request);
    }
}
