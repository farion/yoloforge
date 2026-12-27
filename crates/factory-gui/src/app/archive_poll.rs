use super::*;

impl App {
    pub(crate) fn poll_tabs(&mut self) {
        if !self.online {
            return;
        }
        let assigned_intent = self.active_tab.checked_sub(1).and_then(|index| self.tabs.get(index))
            .filter(|tab| tab.awaiting_session && tab.implementation_after.is_none() && tab.discussion_after.is_none())
            .and_then(|tab| tab.intent)
            .filter(|id| self.snapshot.as_ref().is_some_and(|s| s.tickets.iter()
                .find(|ticket| ticket.id == *id)
                .is_some_and(|ticket| current_intent_run(s, ticket)
                    .is_some_and(|run| intent_run_stage(run) != "Orchestrator"))));
        if let Some(id) = assigned_intent {
            let phase = self.tabs[self.active_tab - 1].phase_log;
            self.select_intent_tab(id, None);
            self.tabs[self.active_tab - 1].phase_log = phase;
        }
        let index = self.active_tab.checked_sub(1).filter(|&index| index < self.tabs.len())
            .map(|index| self.resolve_discussion_transition(index));
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        if let Some(tab) = index.and_then(|index| self.tabs.get_mut(index)).filter(|tab| !tab.awaiting_session) {
            if tab.intent.is_some() && server_supports(snapshot,factory_protocol::intent_history::CAPABILITY)
                && !tab.intent_history.presented {return;}
            tab.start_requested_older(snapshot, &self.backend, &mut self.next_request);
            if Instant::now() < tab.next_poll {
                return;
            }
            tab.next_poll = Instant::now() + Duration::from_secs(2);
            if let Some(command) = viewed_execution(snapshot, tab.root, tab.selected_execution) {
                let stale = tab.execution_details.get(&command.id).is_none_or(|detail|
                    detail.state != command.state || detail.agent_progress.as_ref().map(|p| p.phase)
                        != command.agent_progress.as_ref().map(|p| p.phase));
                if stale && tab.execution_details_loading.insert(command.id) {
                    self.backend.session_execution(tab.root, command.id);
                }
            }
            // Start with just the newest run. Older runs belong to backward
            // pagination; only follow live changes for runs we have opened.
            let unified=tab.intent.is_some() && server_supports(snapshot,factory_protocol::intent_history::CAPABILITY);
            let integration = !unified && tab.showing_intent_integrator(Some(snapshot));
            let mut commands = tab.archive_sources(snapshot).into_iter().enumerate().filter_map(|(i, id)|
                ((integration || i == 0 || tab.initialized.contains(&id)) && !tab.loading.contains_key(&id)
                    && !tab.statuses.get(&id).is_some_and(|s| s.final_scan_complete)).then_some(id)
            ).collect::<Vec<_>>();
            if !commands.is_empty() {
                let count = commands.len();
                commands.rotate_left(tab.archive_poll_offset % count);
                let slots = 4usize.saturating_sub(tab.loading.len());
                tab.archive_poll_offset = (tab.archive_poll_offset % count + slots.min(count)) % count;
                for id in commands.into_iter().take(slots) {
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
        let Some(snapshot) = &self.snapshot else { return; };
        let tab = &mut self.tabs[index];
        if !self.online || tab.loading_older() || tab.older_archive(snapshot).is_none() { return; }
        tab.older_requested = true;
        tab.start_requested_older(snapshot, &self.backend, &mut self.next_request);
    }
}
