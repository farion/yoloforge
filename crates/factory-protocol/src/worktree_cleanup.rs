//! Runner-owned Intent worktrees, never durable Chat/project checkouts.
use factory_core::{ProjectId, StreamId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Candidate {
    pub project: ProjectId,
    pub stream: StreamId,
    pub epoch: u64,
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
        !self.wrong_project && !self.chat && !self.active_command
            && !self.unfinished_intent && !self.unfinished_runtime && !self.pending_publication
            && (!self.stream_exists || self.terminal_stream)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_and_deleted_streams_retire_but_live_work_and_chats_never_do() {
        assert!(Lifecycle::default().can_retire(), "Historical orphan without a stream");
        assert!(!Lifecycle {stream_exists:true, ..Default::default()}.can_retire());
        assert!(Lifecycle {stream_exists:true, terminal_stream:true, ..Default::default()}.can_retire());
        for field in 0..6 {
            let mut state=Lifecycle {stream_exists:true, terminal_stream:true, ..Default::default()};
            match field {
                0=>state.wrong_project=true, 1=>state.chat=true, 2=>state.active_command=true,
                3=>state.unfinished_intent=true, 4=>state.unfinished_runtime=true,
                _=>state.pending_publication=true,
            }
            assert!(!state.can_retire(), "blocker {field}");
        }
    }
}
