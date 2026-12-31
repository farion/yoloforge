use super::stream_fixture::{acknowledge, prepare_workspace};
use factory_core::{CommandKind, ExecutionProfile, Project, RequestId, RunnerCommand, Workstream};
use factory_protocol::{EnqueueCommand, UpdateProfile};
use factoryd::store::Store;

pub fn configure_openai(store: &Store, project: &Project, model: &str) -> Project {
    store
        .update_profile(
            project.id,
            UpdateProfile {
                request_id: RequestId::new(),
                expected_revision: project.revision,
                profile: ExecutionProfile {
                    provider_id: "openai".into(),
                    model_id: model.into(),
                    ..Default::default()
                },
            },
        )
        .unwrap()
}

pub fn start_agent(
    store: &Store,
    stream: &Workstream,
    workspace_path: &str,
    prompt: &str,
) -> RunnerCommand {
    prepare_workspace(store, stream, workspace_path);
    let revision = store
        .snapshot()
        .unwrap()
        .streams
        .into_iter()
        .find(|current| current.id == stream.id)
        .unwrap()
        .revision;
    let command = store
        .enqueue(
            stream.id,
            EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: revision,
                kind: CommandKind::RunAgent,
                prompt: Some(prompt.into()),
            },
        )
        .unwrap();
    acknowledge(store, &command)
}
