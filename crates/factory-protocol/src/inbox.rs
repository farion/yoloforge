use crate::{CommandId, ProjectId, QuestionId, RequestId, TicketId};
use serde::{Deserialize, Serialize};

pub const CAPABILITY: &str = "inbox-v1";
pub const OFFLINE_RESTART_CAPABILITY: &str = "inbox-offline-restart-v1";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Question,
    AnswerDelivery,
    Blocker,
    Discussion,
    Sync,
    Error,
    RunnerOffline,
}

impl Kind {
    pub fn code(self) -> &'static str {
        match self {
            Self::Question => "question",
            Self::AnswerDelivery => "answer_delivery",
            Self::Blocker => "blocker",
            Self::Discussion => "discussion",
            Self::Sync => "sync",
            Self::Error => "error",
            Self::RunnerOffline => "runner_offline",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Query {
    pub project: Option<ProjectId>,
    pub before: Option<u64>,
    #[serde(default)]
    pub archive: bool,
    #[serde(default)]
    pub q: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    pub project_id: ProjectId,
    pub project_name: String,
    pub ticket_id: Option<TicketId>,
    pub question_id: Option<QuestionId>,
    pub root_id: Option<CommandId>,
    pub release_id: Option<RequestId>,
    pub kind: Kind,
    pub summary: String,
    pub created_unix_ms: u64,
    pub seen: bool,
    pub open: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Page {
    pub entries: Vec<Entry>,
    pub next_before: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Badge {
    pub count: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestartOffline {
    pub request_id: RequestId,
}
