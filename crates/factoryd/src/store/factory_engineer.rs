//! Historical command classification only; no Engineer admission or workspaces.
use super::*;

pub(super) fn is_factory(command: &RunnerCommand) -> bool {
    command.runner_id == super::factory_merger::actor()
        && command
            .workspace_spec
            .as_ref()
            .is_some_and(|spec| spec.branch == factory_protocol::releases::AGENT_WORKSPACE)
}
