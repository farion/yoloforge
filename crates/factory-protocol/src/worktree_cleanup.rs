//! Runner-owned Intent worktrees, never durable Chat/project checkouts.
use factory_core::{ProjectId, StreamId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Candidate {
    pub project: ProjectId,
    pub stream: StreamId,
    pub epoch: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Check {
    One(Candidate),
    Many(Vec<Candidate>),
}

/// Kept independent of storage so lifecycle decisions are tested without a DB.
#[derive(Default, Debug)]
pub struct Lifecycle {
    pub wrong_project: bool,
    pub chat: bool,
    pub active_command: bool,
    pub unfinished_intent: bool,
    pub unfinished_runtime: bool,
    pub pending_publication: bool,
    pub stream_exists: bool,
    pub terminal_stream: bool,
}

impl Lifecycle {
    pub fn can_retire(&self) -> bool {
        !self.wrong_project
            && !self.chat
            && !self.active_command
            && !self.unfinished_intent
            && !self.unfinished_runtime
            && !self.pending_publication
            && (!self.stream_exists || self.terminal_stream)
    }
}

#[cfg(test)]
#[path = "../tests/unit/worktree_cleanup/tests.rs"]
mod tests;
