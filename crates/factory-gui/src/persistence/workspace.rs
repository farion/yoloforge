//! Device-local navigation metadata. No transcript cache or executable requests.
use crate::model::Page;
use factory_core::{CommandId, ProjectId, Revision, TicketId};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub server: String,
    pub project: Option<ProjectId>,
    pub page: Page,
    pub reopen: bool,
    pub active_tab: usize,
    pub tabs: Vec<Tab>,
    pub views: Vec<View>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    pub project: ProjectId,
    pub root: CommandId,
    pub title: String,
    pub intent: Option<TicketId>,
    pub direct: Option<CommandId>,
    pub merger: bool,
    pub selected_execution: Option<CommandId>,
    pub phase_log: Option<String>,
    pub sidebar_visible: bool,
    pub awaiting_session: bool,
    pub intent_context_placeholder: bool,
    pub implementation_after: Option<Revision>,
    pub discussion_after: Option<Revision>,
    pub follow: bool,
    pub show_versions: bool,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub project: Option<ProjectId>,
    pub page: Page,
    pub query: String,
    pub filter: usize,
    pub sessions_closed: bool,
    pub detail: Option<TicketId>,
}
