use super::*;
use crate::engineer_tools::Tool;
use serde_json::{json,Value};

fn output(value: impl serde::Serialize)->Result<Value> {
    let value=serde_json::to_value(value).map_err(|_|StoreError::Internal)?;
    if serde_json::to_vec(&value).map_err(|_|StoreError::Internal)?.len()>1024*1024 {
        return Err(StoreError::Invalid("Engineer response exceeds 1 MiB; select a smaller history window"));
    }
    Ok(value)
}

fn same_project(expected: ProjectId, actual: ProjectId)->Result<()> {
    if expected!=actual {return Err(StoreError::NotFound);}
    Ok(())
}

fn engineer_access(actor: RunnerId, role: &str, stopped: bool)->bool {
    actor==super::factory_merger::actor() && role==factory_protocol::releases::AGENT_ROLE && !stopped
}

fn page(mut rows: Vec<(u64,Value)>, size: usize, key: &str)->Value {
    let more=rows.len()>size;
    rows.truncate(size);
    let next=more.then(||rows.last().unwrap().0);
    json!({key:rows.into_iter().map(|(_,v)|v).collect::<Vec<_>>(),"next_before":next})
}

impl Store {
    pub(crate) fn engineer_tool_project(&self, runner: RunnerId, command: CommandId, token: &str)->Result<ProjectId> {
        if runner!=super::factory_merger::actor() {return Err(StoreError::NotFound);}
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let (project,role)=super::settings_values::authenticated_context(&db,runner,None,command,token)?;
        let stopped:bool=db.query_row("SELECT
            EXISTS(SELECT 1 FROM agent_policy_stops WHERE command_id=$1)
            OR EXISTS(SELECT 1 FROM commands c JOIN command_agents a ON a.command_id=c.id
                JOIN session_closures closed ON closed.root_command_id=COALESCE(a.continuation_root,c.id)
                WHERE c.id=$1)",[command.to_string()],|r|r.get(0))?;
        if !engineer_access(runner,&role,stopped) {return Err(StoreError::NotFound);}
        Ok(project)
    }

    fn engineer_command_scope(&self, project: ProjectId, command: CommandId)->Result<RunnerCommand> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let command=command_storage::load(&db,command)?;
        let owner:String=db.query_row("SELECT project_id FROM streams WHERE id=$1",
            [command.stream_id.to_string()],|r|r.get(0))?;
        same_project(project,owner.parse().map_err(|_|StoreError::Internal)?)?;
        Ok(command)
    }

    fn engineer_intent_scope(&self, project: ProjectId, intent: TicketId)->Result<()> {
        same_project(project,self.task_payload(intent)?.project_id)
    }

    pub(crate) fn engineer_tool(&self, project: ProjectId, caller: CommandId, tool: Tool, supported: &[RunnerId])->Result<Value> {
        match tool {
            Tool::Project=>{
                let p=self.desktop_project_detail(project)?;
                output(json!({"id":p.id,"name":p.name,"repository":p.repository,"paused":p.paused,"revision":p.revision}))
            },
            Tool::ListIntents {query}=>output(self.intent_list(project,query)?),
            Tool::ListSessions {before}=> {
                let db=self.0.read().map_err(|_|StoreError::Internal)?;
                let rows=db.prepare("SELECT c.rowid,c.id,COALESCE(a.role,''),c.state,c.created_ms
                    FROM commands c JOIN streams s ON s.id=c.stream_id
                    LEFT JOIN command_agents a ON a.command_id=c.id
                    WHERE s.project_id=$1 AND c.kind='run_agent'
                      AND (a.continuation_root IS NULL OR a.continuation_root=c.id) AND c.rowid<$2
                    ORDER BY c.rowid DESC LIMIT 26")?
                    .query_map(params![project.to_string(),before.unwrap_or(i64::MAX as u64).min(i64::MAX as u64)],|r|
                        Ok((r.get::<_,u64>(0)?,json!({"root":r.get::<_,String>(1)?,
                            "role":r.get::<_,String>(2)?,"initial_state":r.get::<_,String>(3)?,
                            "created_ms":r.get::<_,u64>(4)?}))))?
                    .collect::<pg::Result<Vec<_>>>()?;
                output(page(rows,25,"sessions"))
            },
            Tool::ReadIntent {intent,before}=>{
                self.engineer_intent_scope(project,intent)?;
                output(self.intent_context(intent,before)?)
            },
            Tool::IntentHistory {intent,before}=>{
                self.engineer_intent_scope(project,intent)?;
                output(self.task_history(intent,before)?)
            },
            Tool::ReadSession {root,before}=>{
                self.engineer_command_scope(project,root)?;
                output(self.session_context(root,before)?)
            },
            Tool::SessionLog {command,after,before}=>{
                self.engineer_command_scope(project,command)?;
                output(self.conversation_window(command,after,before)?)
            },
            Tool::ProjectLog {before}=>{
                let db=self.0.read().map_err(|_|StoreError::Internal)?;
                let rows=db.prepare("SELECT e.sequence,e.kind,e.aggregate_id,e.created_unix_ms,
                        e.entity_state,e.command_kind,e.agent_phase,e.runner_id
                    FROM events e WHERE e.sequence<$2 AND (
                        e.aggregate_id=$1
                        OR EXISTS(SELECT 1 FROM streams s WHERE s.project_id=$1 AND s.id=e.aggregate_id)
                        OR EXISTS(SELECT 1 FROM tickets t WHERE t.project_id=$1 AND t.id=e.aggregate_id)
                        OR EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
                            WHERE s.project_id=$1 AND c.id=e.aggregate_id))
                    ORDER BY e.sequence DESC LIMIT 101")?
                    .query_map(params![project.to_string(),before.unwrap_or(i64::MAX as u64).min(i64::MAX as u64)],|r|
                        Ok((r.get::<_,u64>(0)?,json!({"sequence":r.get::<_,u64>(0)?,
                            "kind":r.get::<_,String>(1)?,"aggregate_id":r.get::<_,String>(2)?,
                            "created_unix_ms":r.get::<_,u64>(3)?,"state":r.get::<_,Option<String>>(4)?,
                            "command_kind":r.get::<_,Option<String>>(5)?,"agent_phase":r.get::<_,Option<String>>(6)?,
                            "runner_id":r.get::<_,Option<String>>(7)?}))))?
                    .collect::<pg::Result<Vec<_>>>()?;
                output(page(rows,100,"events"))
            },
            Tool::IntentAction {intent,body}=>{
                self.engineer_intent_scope(project,intent)?;
                output(self.run_intent_action(intent,body,None)?)
            },
            Tool::CreateIntent {body}=>{
                same_project(project,body.project_id)?;
                output(self.create_ticket(body)?)
            },
            Tool::PromptSession {root,body}=>{
                let target=self.engineer_command_scope(project,root)?;
                self.engineer_not_self(caller,&target)?;
                output(self.admit_session_prompt(root,body,supported,true)?)
            },
            Tool::InterruptSession {root,body}=>{
                self.engineer_command_scope(project,root)?;
                let target=self.engineer_command_scope(project,body.command_id)?;
                self.engineer_not_self(caller,&target)?;
                output(self.interrupt_session(root,body)?)
            },
            Tool::ValidationRuns {before}=>output(self.project_check_runs(project,None,before)?),
            Tool::ReleaseDetail {release}=>output(self.release_detail(project,release)?),
            Tool::ServerLogs {..}=>Err(StoreError::Invalid("Server logs require the process log buffer")),
            Tool::StartRelease {..}|Tool::Releases {..}=>Err(StoreError::Invalid("Release operations require the release worker")),
        }
    }

    fn engineer_not_self(&self, caller: CommandId, target: &RunnerCommand)->Result<()> {
        let own=self.command_payload(caller)?;
        if own.session_root()==target.session_root() {
            return Err(StoreError::Invalid("Use the conversation controls to interrupt or continue this Engineer"));
        }
        Ok(())
    }
}

#[test]
fn stateless_engineer_tools_cannot_cross_project_boundaries() {
    let project=ProjectId::new();
    assert!(same_project(project,project).is_ok());
    assert!(same_project(project,ProjectId::new()).is_err());
    assert!(serde_json::from_value::<Tool>(json!({"action":"project_log","before":null,"project":"foreign"})).is_err());
    assert!(serde_json::from_value::<Tool>(json!({"action":"intent_action","intent":TicketId::new(),
        "body":{"request_id":RequestId::new(),"action":"merge"}})).is_err(),
        "Mutations must carry the normal expected revision");
}

#[test]
fn stateless_engineer_tools_reject_other_roles_actors_and_retired_contexts() {
    let actor=super::factory_merger::actor();
    assert!(engineer_access(actor,"release-agent",false));
    for role in ["merger","implementer","direct","reviewer",""] {
        assert!(!engineer_access(actor,role,false));
    }
    assert!(!engineer_access(RunnerId::new(),"release-agent",false));
    assert!(!engineer_access(actor,"release-agent",true));
}

#[test]
fn stateless_engineer_history_pagination_keeps_the_last_returned_cursor() {
    let rows=(1..=26).rev().map(|id|(id,json!({"id":id}))).collect();
    let result=page(rows,25,"sessions");
    assert_eq!(result["sessions"].as_array().unwrap().len(),25);
    assert_eq!(result["sessions"][24]["id"],2);
    assert_eq!(result["next_before"],2);
    assert!(page(vec![],25,"sessions")["next_before"].is_null());
    assert!(page(vec![(1,json!({"id":1}))],25,"sessions")["next_before"].is_null());
}
