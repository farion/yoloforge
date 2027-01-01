use super::*;

#[derive(Clone, Copy)]
pub(crate) enum IntentOrigin {
    Archive(u64),
    Chat(CommandId),
    Intent(TicketId),
    TaskDetails(TicketId),
}

impl IntentOrigin {
    pub(super) fn current(app: &App) -> Self {
        if let Some(tab) = app.active_tab.checked_sub(1).and_then(|i| app.tabs.get(i)) {
            if let Some(id) = tab.intent {
                return Self::Intent(id);
            }
            if let Some(id) = tab.direct_id {
                return Self::Chat(id);
            }
        } else if let Some(id) = app.detail {
            return Self::TaskDetails(id);
        }
        Self::Archive(app.intent_archive.generation)
    }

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
            Self::Intent(intent) => app
                .active_tab
                .checked_sub(1)
                .and_then(|i| app.tabs.get(i))
                .is_some_and(|tab| tab.intent == Some(intent) && tab.project == project),
            Self::TaskDetails(intent) => {
                app.active_tab == 0
                    && app.page() == Page::Tasks
                    && app.settings.project == Some(project)
                    && app.detail == Some(intent)
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/app/intent_origin.rs"]
mod tests;
