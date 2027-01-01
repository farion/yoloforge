//! The one Intent state contract consumed by Rust and Android.
//! Free-text diagnostics are deliberately not an input.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentOverviewColumn {
    Orchestrator,
    Implementer,
    Validation,
    Completed,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposerMode {
    Supplement,
    Discussion,
    Interject,
    Answer,
    Locked,
    Rework,
}

include!(concat!(env!("OUT_DIR"), "/intent_states.rs"));

#[cfg(test)]
#[path = "../tests/unit/intent_state/wait_presentation_tests.rs"]
mod wait_presentation_tests;

// V6 clients cannot decode the explicit integration bug state.
pub const PREVIOUS_INTENT_STATE_CAPABILITY: &str = "typed-intent-state-v6";

pub fn supports_intent_state_capability(capability: &str) -> bool {
    capability == INTENT_STATE_CAPABILITY
}

impl TicketState {
    /// The project check and its repair run independently of the original
    /// implementation session and its Runner.
    pub const fn is_candidate_phase(self) -> bool {
        matches!(
            self,
            Self::IntegrationCheckQueued
                | Self::IntegrationBug
                | Self::IntegrationCheckPreparing
                | Self::IntegrationCheckRunning
                | Self::IntegrationRepairQueued
                | Self::IntegrationRepairRunning
        )
    }

    pub const fn allows_runner_reassignment(self, has_execution: bool, has_session: bool) -> bool {
        !has_execution
            && !has_session
            && matches!(
                self,
                Self::RunnerIncompatible
                    | Self::RunnerUnavailable
                    | Self::WaitingRunner
                    | Self::ModelProblem
                    | Self::McpProblem
            )
    }
    pub fn permits(self, action: &str) -> bool {
        self.actions().split(',').any(|allowed| allowed == action)
    }
    pub fn visible_overview_column(self) -> Option<IntentOverviewColumn> {
        match self.overview() {
            IntentOverviewColumn::Hidden => None,
            IntentOverviewColumn::Completed if !self.permits("accept") => None,
            column => Some(column),
        }
    }
    pub const fn is_discussion(self) -> bool {
        matches!(
            self,
            Self::DiscussionQueued
                | Self::DiscussionPreparing
                | Self::DiscussionRunning
                | Self::DiscussionNeedsReply
                | Self::DiscussionNeedsDecision
                | Self::DiscussionWaitingRunner
                | Self::DiscussionNeedsApproval
        )
    }
    pub const fn is_execution_recovery(self) -> bool {
        matches!(
            self,
            Self::ExecutionReconnecting
                | Self::ExecutionRestoringSession
                | Self::ExecutionDeliveringPrompt
                | Self::ExecutionDeliveringFollowup
                | Self::ExecutionModelMissing
                | Self::ExecutionModelMismatch
                | Self::ExecutionWaitingSession
                | Self::ExecutionWaitingPromptReceipt
                | Self::ExecutionWaitingRuntime
        ) || matches!(
            self,
            Self::ExecutionMcpProblem
                | Self::StorageFull
                | Self::PermissionDenied
                | Self::FileMissing
                | Self::GitFailure
                | Self::ServiceUnavailable
                | Self::InternalFailure
                | Self::WaitingWorktree
                | Self::ExecutionWaitingTurn
                | Self::ExecutionCompactionQueued
                | Self::ExecutionCompacting
                | Self::ExecutionCompactionReconciling
                | Self::ExecutionPausing
                | Self::ExecutionPaused
                | Self::ExecutionResuming
                | Self::ExecutionControlFailure
        )
    }
    pub const fn is_session_operation(self) -> bool {
        matches!(
            self,
            Self::ExecutionCompactionQueued
                | Self::ExecutionCompacting
                | Self::ExecutionCompactionReconciling
                | Self::ExecutionPausing
                | Self::ExecutionPaused
                | Self::ExecutionResuming
                | Self::ValidationCompactionQueued
                | Self::ValidationCompacting
                | Self::ValidationCompactionReconciling
                | Self::ValidationPausing
                | Self::ValidationPaused
                | Self::ValidationResuming
        )
    }
    pub const fn completed(self) -> bool {
        matches!(self.lifecycle(), Self::Done)
    }
    pub const fn blocks_implementation_prompt(self) -> bool {
        matches!(self.overview(), IntentOverviewColumn::Validation)
            && !matches!(self.lifecycle(), Self::RecoveryQueued)
    }
}

#[cfg(test)]
#[path = "../tests/unit/intent_state/tests.rs"]
mod tests;
