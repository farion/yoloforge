//! Resolve a message's execution without constructing a presentation Snapshot.
use super::*;
use factory_core::RunnerCommand;

pub(super) struct ExecutionMetadata<'a> {
    metadata: &'a RunnerCommand,
    detail: Option<Arc<RunnerCommand>>,
    pub native_prompt: bool,
}

impl ExecutionMetadata<'_> {
    pub fn command(&self) -> &RunnerCommand {
        self.detail.as_deref().unwrap_or(self.metadata)
    }
}

pub(super) fn for_message<'a>(
    app: &App,
    snapshot: &'a factory_protocol::Snapshot,
    command: CommandId,
    message: &Value,
) -> Option<ExecutionMetadata<'a>> {
    // The last loaded detail wins, as in the former snapshot overlay. Share
    // only the selected execution so rendering can still mutate App without
    // copying other chats, results, attachments, or even this execution's text.
    let detail = |id| {
        app.tabs
            .iter()
            .rev()
            .find_map(|tab| tab.execution_details.get(&id))
    };
    let archive = snapshot.commands.iter().find(|c| c.id == command)?;
    let root = detail(archive.id)
        .map_or(archive, |detail| detail.as_ref())
        .session_root();
    let owner = snapshot.commands.iter().find(|candidate| {
        message["id"].as_str() == Some(agent_message_id(candidate.id).as_str())
            && detail(candidate.id)
                .map_or(*candidate, |detail| detail.as_ref())
                .session_root()
                == root
    });
    let metadata = owner.unwrap_or(archive);
    Some(ExecutionMetadata {
        metadata,
        detail: detail(metadata.id).cloned(),
        native_prompt: owner.is_some(),
    })
}
