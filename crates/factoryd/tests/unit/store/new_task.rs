#[path = "../../support/task_submission.rs"]
mod task_submission_support;
use factory_core::{ProjectId, RequestId, Revision};
use factory_protocol::{SaveTask, SubmitTask};

pub(super) fn submission(project_id: ProjectId, prompt: &str) -> SubmitTask {
    task_submission_support::task_submission(SaveTask {
        request_id: RequestId::new(),
        id: None,
        expected_revision: Revision(0),
        project_id,
        requested_session: None,
        prompt: prompt.into(),
        images: vec![],
    })
}
