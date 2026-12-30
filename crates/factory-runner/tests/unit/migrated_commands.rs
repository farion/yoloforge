use super::*;
use factory_core::{
    CommandId, CommandKind, CommandState, ProjectId, ProjectSetup, RunnerCommand, WorkspaceSpec,
};

pub(super) fn record(
    journal: &Journal,
    runner: RunnerId,
    project: ProjectId,
    stream: StreamId,
    repo: &Path,
    intent: &Path,
    commit: &str,
) -> Result<RunnerCommand> {
    let spec = WorkspaceSpec {
        project_id: project,
        branch: format!("factory/{stream}"),
        base_branch: "main".into(),
        checkpoint: None,
        target_git: None,
        setup: Some(ProjectSetup {
            runner_id: runner,
            repository_source: "factory:managed".into(),
            repository_path: repo.to_string_lossy().into_owned(),
            service_registration: String::new(),
            harness: None,
        }),
    };
    let command = RunnerCommand {
        id: CommandId::new(),
        stream_id: stream,
        runner_id: runner,
        ownership_epoch: 1,
        kind: CommandKind::PrepareWorkspace,
        state: CommandState::Accepted,
        created_unix_ms: 1,
        intent_key: None,
        agent_spec: None,
        agent_progress: None,
        result: None,
        workspace_spec: Some(spec.clone()),
    };
    journal.receive(command.clone())?;
    journal.save_workspace_plan(
        &stream.to_string(),
        &crate::workspace::Plan {
            spec,
            repository: repo.to_owned(),
            common_dir: repo.to_owned(),
            path: intent.to_owned(),
            ready: true,
            commit: commit.into(),
        },
    )?;
    Ok(command)
}

pub(super) fn reopen(
    journal: &Journal,
    root: &Path,
    original: &RunnerCommand,
    checkout: &Path,
    intent: &Path,
) -> Result<()> {
    let mut command = journal.record(original.id)?.unwrap().command;
    let spec = command.workspace_spec.as_ref().unwrap();
    assert_eq!(
        spec.setup.as_ref().unwrap().repository_path,
        crate::project_sync::repo(root, spec.project_id)?.to_string_lossy()
    );
    let snapshot = crate::workspace::existing_for_snapshot(journal, &command, None, root)?;
    assert_eq!(Path::new(&snapshot.path), intent);
    command.workspace_spec.as_mut().unwrap().branch =
        factory_protocol::directs::CHECKOUT_WORKSPACE.into();
    let chat = crate::workspace::chat_workspace(journal, &command, root)?;
    assert_eq!(chat.path, git_path(checkout)?);
    Ok(())
}
