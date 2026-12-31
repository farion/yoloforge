//! Test convenience for the current SubmitTask API; never compiled into runtime.
pub fn task_submission(task: factory_protocol::SaveTask) -> factory_protocol::SubmitTask {
    factory_protocol::SubmitTask {
        task,
        draft: false,
        files: vec![],
        edit_token: None,
        runner_selection: None,
        include_project_knowledge: None,
        grill_me: None,
    }
}
