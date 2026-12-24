use serde::{Deserialize,Serialize};
use factory_core::{statistics_native::NativeStatisticEvent,statistics_measurements::{FileMeasurement,FileSummary}};

pub const IMPORT_BYTES:usize=1024*1024;
pub const IMPORT_EVENTS:usize=64;

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasuredEvent {
    pub sequence:u64,
    pub part:u32,
    pub at_ms:u64,
    pub kind:String,
    pub origin:String,
    pub tool_id:Option<String>,
    pub wait_id:Option<String>,
    pub file_order:u64,
    pub message_id:Option<String>,
    pub files:Vec<FileMeasurement>,
    pub missing_files:bool,
}
impl MeasuredEvent {
    pub fn from_native(event:&NativeStatisticEvent,part:u32,files:Vec<FileMeasurement>)->Self {
        Self {sequence:event.sequence,part,at_ms:event.at_ms,kind:event.kind.clone(),origin:event.origin.clone(),
            tool_id:event.tool_id.clone(),wait_id:event.wait_id.clone(),file_order:event.file_order,
            message_id:event.message_id.clone(),files,missing_files:part==0&&event.missing_files}
    }
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportNativeStatistics {
    pub ownership_epoch:u64,
    pub session_id:String,
    pub parent_session_id:Option<String>,
    pub events:Vec<MeasuredEvent>,
    #[serde(default)]
    pub summaries:Vec<FileSummary>,
    #[serde(default)]
    pub observed_unix_ms:u64,
    #[serde(default)]
    pub active_unix_ms:u64,
}
impl ReportNativeStatistics {
    pub fn empty_page(&self)->Self {
        Self {ownership_epoch:self.ownership_epoch,session_id:self.session_id.clone(),parent_session_id:self.parent_session_id.clone(),
            observed_unix_ms:self.observed_unix_ms,active_unix_ms:self.active_unix_ms,events:vec![],summaries:vec![]}
    }
    pub fn pages(&self)->Result<Vec<Self>,&'static str> {
        let mut pages=Vec::new();
        let mut page=self.empty_page();
        for index in 0..self.events.len()+self.summaries.len() {
            let mut candidate=page.clone();
            if index<self.events.len() {candidate.events.push(self.events[index].clone());}
            else {candidate.summaries.push(self.summaries[index-self.events.len()].clone());}
            if candidate.events.len()>IMPORT_EVENTS || candidate.summaries.len()>64 ||
                serde_json::to_vec(&candidate).map_err(|_|"Cannot encode statistics measurements")?.len()>IMPORT_BYTES {
                if page.events.is_empty()&&page.summaries.is_empty() {return Err("One statistics measurement exceeds the shared byte limit");}
                pages.push(page);
                page=self.empty_page();
                if index<self.events.len() {page.events.push(self.events[index].clone());}
                else {page.summaries.push(self.summaries[index-self.events.len()].clone());}
                if serde_json::to_vec(&page).map_err(|_|"Cannot encode statistics measurements")?.len()>IMPORT_BYTES {
                    return Err("One statistics measurement exceeds the shared byte limit");
                }
            } else {page=candidate;}
        }
        if !page.events.is_empty()||!page.summaries.is_empty()||pages.is_empty() {pages.push(page);}
        Ok(pages)
    }
    pub fn split(&self)->Option<(Self,Self)> {
        let total=self.events.len()+self.summaries.len();
        if total<2 {return None;}
        let mid=total/2;
        let mut left=self.empty_page();let mut right=self.empty_page();
        for (index,event) in self.events.iter().enumerate() {
            if index<mid {left.events.push(event.clone());} else {right.events.push(event.clone());}
        }
        for (index,summary) in self.summaries.iter().enumerate() {
            if self.events.len()+index<mid {left.summaries.push(summary.clone());} else {right.summaries.push(summary.clone());}
        }
        Some((left,right))
    }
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
    fn statistics_import_uses_actual_utf8_json_bytes_and_rejects_content_fields() {
        let summary=FileSummary {path:"\u{1}".repeat(4096),revision:1,before_hash:format!("1:{}","0".repeat(64)),
            after_hash:format!("1:{}","1".repeat(64)),binary:false,added:1,removed:0};
        let body=ReportNativeStatistics {ownership_epoch:1,session_id:"ses_test".into(),parent_session_id:None,
            observed_unix_ms:1,active_unix_ms:0,events:vec![],summaries:vec![summary;100]};
        let pages=body.pages().unwrap();
        assert!(pages[0].summaries.len()<64,"Escaping exceeds the byte limit before the item count limit");
        assert_eq!(pages.iter().map(|page|page.summaries.len()).sum::<usize>(),100);
        assert!(pages.iter().all(|page|serde_json::to_vec(page).unwrap().len()<=IMPORT_BYTES));
        let (left,right)=pages[0].split().unwrap();
        assert!(serde_json::to_vec(&left).unwrap().len()<serde_json::to_vec(&pages[0]).unwrap().len());
        assert_eq!(left.summaries.len()+right.summaries.len(),pages[0].summaries.len());
        let content=serde_json::json!({"path":"a","before":"private","after":"private","before_hash":"x","after_hash":"y",
            "before_exists":true,"after_exists":true,"complete":true,"binary":false,"added":0,"removed":0});
        assert!(serde_json::from_value::<FileMeasurement>(content).is_err());
    }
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
