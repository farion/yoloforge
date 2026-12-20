use serde::{Deserialize,Serialize};

#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct ReportNativeStatistics {
    pub ownership_epoch:u64,
    pub session_id:String,
    pub parent_session_id:Option<String>,
    pub events:Vec<factory_core::statistics_native::NativeStatisticEvent>,
    #[serde(default)]
    pub observed_unix_ms:u64,
    #[serde(default)]
    pub active_unix_ms:u64,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct NativeStatisticsPaths {
    pub ready:bool,
    pub paths:Vec<String>,
}
pub fn intent_snapshot_allowed(command:&factory_core::RunnerCommand)->bool {
    command.kind==factory_core::CommandKind::RunAgent &&
        !crate::directs::is_chat(command) && !crate::directs::uses_checkout(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use factory_core::*;
    #[test]
    fn statistics_chat_can_never_enter_intent_snapshot_evaluation() {
        let mut command=RunnerCommand {id:CommandId::new(),intent_key:None,stream_id:StreamId::new(),
            runner_id:RunnerId::new(),ownership_epoch:1,kind:CommandKind::RunAgent,
            state:CommandState::Succeeded,result:None,workspace_spec:None,agent_spec:None,
            agent_progress:None,created_unix_ms:1};
        assert!(intent_snapshot_allowed(&command));
        command.agent_spec=Some(serde_json::from_value(serde_json::json!({
            "role":crate::directs::ROLE,"prompt":"","profile":ExecutionProfile::default()
        })).unwrap());
        assert!(!intent_snapshot_allowed(&command));
        command.agent_spec=None;
        command.workspace_spec=Some(WorkspaceSpec {branch:crate::directs::CHECKOUT_WORKSPACE.into(),base_branch:"main".into(),
            project_id:ProjectId::new(),target_git:None,setup:None,checkpoint:None});
        assert!(!intent_snapshot_allowed(&command));
    }
}
