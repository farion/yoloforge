use super::*;
use crate::persistence::workspace::{Tab, View, Window};

fn same_server(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

impl App {
    pub(super) fn forget_deleted_intent(&mut self, id: TicketId) {
        self.confirmed_intent_deletions.insert(id);
        self.intent_archive.remove(id);
        self.task_payloads.remove(&id);
        self.task_loading.remove(&id);
        self.task_errors.remove(&id);
        self.intent_context_pending.remove(&id);
        self.intent_context_errors.remove(&id);
        self.intent_context_next.remove(&id);
        self.indexed_contexts.remove(&id);
        self.intent_phase_poll.remove(&id);
        self.intent_integrations.remove(&id);
        self.intent_integration_pending.remove(&id);
        self.intent_review_outcomes.remove(&id);
        self.intent_archive_refs.remove(&id);
        self.kept_active_intents.remove(&id);
        self.offline_restart_revisions.remove(&id);
        if self.detail == Some(id) {
            self.detail = None;
        }
        for view in self.view_states.values_mut() {
            if view.detail == Some(id) {
                view.detail = None;
            }
        }
        if self
            .opening_archived_intent
            .is_some_and(|open| open.1 == id)
        {
            self.opening_archived_intent = None;
            self.backend.cancel_intent_archive_read();
        }
        for index in (0..self.tabs.len()).rev() {
            if self.tabs[index].intent == Some(id) {
                self.close_tab(index);
            }
        }
        if let Some(snapshot) = &mut self.snapshot {
            let snapshot = std::sync::Arc::make_mut(snapshot);
            snapshot.tickets.retain(|t| t.id != id);
            snapshot.intent_archive_context.retain(|t| t.id != id);
            snapshot.intent_problems.retain(|p| p.ticket_id != id);
        }
        if self
            .desktop_view_error
            .as_ref()
            .is_some_and(|(query, _)| query.intent == Some(id))
        {
            self.desktop_view_error = None;
        }
    }

    /// A deletion receipt and a missing restored chat invalidate the same
    /// navigation target. Neither should trigger another empty-chat DELETE.
    pub(crate) fn forget_direct(&mut self, id: CommandId) -> bool {
        if let Some(snapshot) = &mut self.snapshot {
            std::sync::Arc::make_mut(snapshot)
                .directs
                .retain(|d| d.id != id);
        }
        self.close_direct_tab(id)
    }

    pub(crate) fn close_direct_tab(&mut self, id: CommandId) -> bool {
        self.pending_chat_archive_questions
            .retain(|(server, chat)| server != &self.server || *chat != id);
        if self
            .last_chat
            .as_ref()
            .is_some_and(|(server, chat, _)| *server == self.server && chat.id == id)
        {
            self.last_chat = None;
        }
        let Some(index) = self.tabs.iter().position(|tab| tab.direct_id == Some(id)) else {
            return false;
        };
        self.close_tab(index);
        true
    }

    pub(crate) fn close_tab(&mut self, index: usize) {
        self.tabs.remove(index);
        if self.active_tab == index + 1 {
            self.active_tab = 0;
        } else if self.active_tab > index + 1 {
            self.active_tab -= 1;
        }
    }

    pub(crate) fn restore_startup_workspace(&mut self) {
        // The global window must be the initial window: project windows share
        // its runtime. Otherwise prefer the last selected surviving project.
        if let Some(saved) = self
            .settings
            .workspaces
            .iter()
            .filter(|saved| saved.reopen && same_server(&saved.server, &self.server))
            .min_by_key(|saved| {
                (
                    saved.project.is_some(),
                    saved.project != self.settings.project,
                )
            })
        {
            self.settings.project = saved.project;
        }
        self.restore_workspace();
    }

    /// Use the normal context endpoints for restored destinations as well.
    /// Compact snapshots intentionally omit inactive and archived sessions.
    pub(crate) fn load_active_workspace_context(&mut self) {
        if !self.online
            || !self
                .snapshot
                .as_deref()
                .is_some_and(|snapshot| server_supports(snapshot, desktop_reads::CAPABILITY))
        {
            return;
        }
        let Some(tab) = self
            .active_tab
            .checked_sub(1)
            .and_then(|i| self.tabs.get(i))
        else {
            return;
        };
        if tab.merger {
            return;
        }
        if tab.direct_id == Some(tab.root)
            && !self.snapshot.as_ref().is_some_and(|snapshot| {
                snapshot
                    .commands
                    .iter()
                    .any(|command| command.session_root() == tab.root)
            })
        {
            return;
        }
        if let Some(intent) = tab.intent {
            if !self.indexed_contexts.contains(&intent)
                && !self.intent_context_errors.contains_key(&intent)
                && self.intent_context_pending.insert(intent)
            {
                self.backend.intent_context(intent, None);
            }
        } else if !self.session_context_loaded.contains(&tab.root)
            && !self.session_context_errors.contains_key(&tab.root)
            && self.session_context_loading.insert(tab.root)
        {
            self.backend.session_context(tab.root, None);
        }
    }

    /// Upsert only this window; peer windows keep their independent navigation.
    pub(crate) fn remember_workspace(&mut self, reopen: bool) {
        if self.server.is_empty() {
            return;
        }
        self.remember_view();
        let window = Window {
            server: self.server.trim_end_matches('/').into(),
            project: self.settings.project,
            page: self.settings.page,
            reopen,
            active_tab: self.active_tab,
            tabs: self
                .tabs
                .iter()
                .map(|tab| Tab {
                    project: tab.project,
                    root: tab.root,
                    title: tab.title.clone(),
                    intent: tab.intent,
                    direct: tab.direct_id,
                    merger: tab.merger,
                    selected_execution: tab.selected_execution,
                    phase_log: tab.phase_log.map(str::to_owned),
                    sidebar_visible: tab.sidebar_visible,
                    awaiting_session: tab.awaiting_session,
                    intent_context_placeholder: tab.intent_context_placeholder,
                    implementation_after: tab.implementation_after,
                    discussion_after: tab.discussion_after,
                    follow: tab.follow,
                    show_versions: tab.show_versions,
                })
                .collect(),
            views: self
                .view_states
                .iter()
                .map(|(&(project, page), state)| View {
                    project,
                    page,
                    query: state.query.clone(),
                    filter: state.filter,
                    sessions_closed: state.sessions_closed,
                    detail: state.detail,
                })
                .collect(),
        };
        if let Some(saved) = self.settings.workspaces.iter_mut().find(|saved| {
            same_server(&saved.server, &self.server) && saved.project == window.project
        }) {
            if *saved == window {
                return;
            }
            *saved = window;
        } else {
            self.settings.workspaces.push(window);
        }
        self.settings_dirty = true;
    }

    pub(crate) fn restore_workspace(&mut self) {
        self.tabs.clear();
        self.active_tab = 0;
        self.view_states.clear();
        self.query.clear();
        self.task_filter = 0;
        self.sessions_closed = false;
        self.detail = None;
        let Some(saved) = self
            .settings
            .workspaces
            .iter()
            .find(|saved| {
                same_server(&saved.server, &self.server) && saved.project == self.settings.project
            })
            .cloned()
        else {
            return;
        };
        self.settings.page = saved.page;
        for view in saved.views {
            self.view_states.insert(
                (view.project, view.page),
                ViewState {
                    query: view.query,
                    filter: view.filter,
                    sessions_closed: view.sessions_closed,
                    detail: view.detail,
                },
            );
        }
        self.restore_view();
        self.tabs = saved
            .tabs
            .into_iter()
            .map(|saved| {
                let mut tab =
                    Self::new_session_tab(saved.project, saved.root, saved.title, saved.direct);
                tab.intent = saved.intent;
                tab.merger = saved.merger;
                tab.selected_execution = saved.selected_execution;
                tab.phase_log = match saved.phase_log.as_deref() {
                    Some("intent") => Some("intent"),
                    Some("integrator") => Some("integrator"),
                    Some("orchestrator") => Some("orchestrator"),
                    _ => None,
                };
                tab.sidebar_visible = saved.sidebar_visible;
                tab.awaiting_session = saved.awaiting_session;
                tab.intent_context_placeholder = saved.intent_context_placeholder;
                tab.implementation_after = saved.implementation_after;
                tab.discussion_after = saved.discussion_after;
                tab.follow = saved.follow;
                tab.show_versions = saved.show_versions;
                if tab.merger {
                    tab.merger_draft = self
                        .settings
                        .merger_drafts
                        .iter()
                        .find(|draft| {
                            same_server(&draft.server, &self.server) && draft.project == tab.project
                        })
                        .map(|draft| draft.prompt.clone())
                        .unwrap_or_default();
                }
                tab
            })
            .collect();
        self.active_tab = saved.active_tab.min(self.tabs.len());
    }

    pub(crate) fn workspace_projects_to_reopen(&self) -> Vec<ProjectId> {
        self.settings
            .workspaces
            .iter()
            .filter(|saved| {
                saved.reopen
                    && same_server(&saved.server, &self.server)
                    && saved.project != self.settings.project
            })
            .filter_map(|saved| saved.project)
            .collect()
    }
}

#[cfg(test)]
#[path = "../../tests/unit/app/workspace_tests.rs"]
mod tests;
