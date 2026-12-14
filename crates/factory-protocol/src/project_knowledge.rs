use factory_core::{CommandId, KnowledgeId};
use serde::{Deserialize, Serialize};

pub const CAPABILITY: &str = "factory-project-knowledge-tool-v1";
pub const TOOL: &str = "factory_project_knowledge";

/// A read-only grant for one running command. Never placed in session metadata.
#[derive(Deserialize, Serialize)]
pub struct Grant {
    pub token: String,
    pub session_root: CommandId,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Lookup {
    pub query: Option<String>,
    pub id: Option<KnowledgeId>,
}

#[derive(Deserialize, Serialize)]
pub struct Reference {
    pub id: KnowledgeId,
    pub title: String,
    pub content: String,
    pub source: String,
    pub source_command: Option<CommandId>,
    pub truncated: bool,
}

#[test]
fn submit_task_wire_distinguishes_omission_from_explicit_opt_out() {
    use crate::SubmitTask;
    use factory_core::{ProjectId, RequestId};
    use serde_json::json;
    let mut wire = json!({"task": {"request_id":RequestId::new(),"expected_revision":0,
        "project_id":ProjectId::new(),"prompt":"test","images":[]},"draft":false});
    let omitted: SubmitTask = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(omitted.include_project_knowledge, None);
    assert!(serde_json::to_value(omitted).unwrap().get("include_project_knowledge").is_none());
    wire["include_project_knowledge"] = json!(false);
    let disabled: SubmitTask = serde_json::from_value(wire).unwrap();
    assert_eq!(disabled.include_project_knowledge, Some(false));
    assert_eq!(serde_json::to_value(disabled).unwrap()["include_project_knowledge"], false);
}
