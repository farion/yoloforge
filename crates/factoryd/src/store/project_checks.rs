use super::*;
use factory_protocol::{project_checks as wire, releases};

const LEASE: u64=30_000;

#[derive(Debug,PartialEq,Eq)]
enum DiagnosisAction {Retry,Engineer,Merger}

fn diagnosis_action(product:bool,retry:bool,failed_checks:u64,previous_diagnosis:bool) -> DiagnosisAction {
    // A completed diagnosis is not a repair. Bound unchanged retries and
    // escalate to the existing code-repair Merger instead of repeating analysis.
    if product || failed_checks>=2 || previous_diagnosis {DiagnosisAction::Merger}
    else if retry {DiagnosisAction::Retry}
    else {DiagnosisAction::Engineer}
}

#[test]
fn stateless_unsuccessful_engineer_diagnoses_escalate_without_bypassing_validation() {
    assert_eq!(diagnosis_action(false,true,1,false),DiagnosisAction::Retry);
    assert_eq!(diagnosis_action(false,false,1,false),DiagnosisAction::Engineer);
    assert_eq!(diagnosis_action(true,false,1,false),DiagnosisAction::Merger);
    assert_eq!(diagnosis_action(false,true,2,false),DiagnosisAction::Merger);
    assert_eq!(diagnosis_action(false,false,1,true),DiagnosisAction::Merger);
}

fn engineer_validation_reader(runner:RunnerId,command:&RunnerCommand,owner:&Workstream) -> bool {
    command.runner_id==runner && owner.runner_id==runner && command.stream_id==owner.id
        && command.ownership_epoch==owner.ownership_epoch && command.state==CommandState::Accepted
        && command.kind==CommandKind::RunAgent
        && command.agent_spec.as_ref().is_some_and(|spec|spec.role==factory_protocol::releases::AGENT_ROLE)
}

#[test]
fn stateless_engineer_validation_history_is_bound_to_the_active_owned_command() {
    let runner=RunnerId::new();
    let owner=Workstream {id:StreamId::new(),project_id:ProjectId::new(),runner_id:runner,
        ownership_epoch:3,revision:Revision(1),checkpoint:None,goal:String::new(),branch:String::new(),
        ticket_ids:vec![],status:StreamState::Running,created_unix_ms:1};
    let command=RunnerCommand {id:CommandId::new(),stream_id:owner.id,runner_id:runner,
        ownership_epoch:3,kind:CommandKind::RunAgent,state:CommandState::Accepted,intent_key:None,
        result:None,workspace_spec:None,agent_progress:None,created_unix_ms:1,
        agent_spec:Some(serde_json::from_value(serde_json::json!({
            "role":factory_protocol::releases::AGENT_ROLE,"prompt":"","profile":ExecutionProfile::default()
        })).unwrap())};
    assert!(engineer_validation_reader(runner,&command,&owner));
    assert!(!engineer_validation_reader(RunnerId::new(),&command,&owner));
    let mut transferred=owner.clone();transferred.runner_id=RunnerId::new();
    assert!(!engineer_validation_reader(runner,&command,&transferred));
    transferred=owner.clone();transferred.ownership_epoch+=1;
    assert!(!engineer_validation_reader(runner,&command,&transferred));
    let mut finished=command.clone();finished.state=CommandState::Succeeded;
    assert!(!engineer_validation_reader(runner,&finished,&owner));
    let mut worker=command.clone();worker.agent_spec.as_mut().unwrap().role.clear();
    assert!(!engineer_validation_reader(runner,&worker,&owner));
}

fn append_output(log:&mut Vec<u8>,input:&wire::Update) -> Result<bool> {
    let offset=usize::try_from(input.offset).map_err(|_|StoreError::WorkConflict)?;
    if offset>log.len() {return Err(StoreError::WorkConflict);}
    if offset<log.len() {
        let end=offset.checked_add(input.log.len()).ok_or(StoreError::WorkConflict)?;
        if log.get(offset..end)!=Some(input.log.as_bytes()) {return Err(StoreError::WorkConflict);}
        return Ok(false);
    }
    log.extend_from_slice(input.log.as_bytes());
    Ok(true)
}

pub(super) fn queue(db: &Transaction<'_>, integration: u64, commit: &str) -> Result<()> {
    if succeeded(db,integration,commit)? {return Ok(());}
    db.execute("INSERT INTO project_validation_runs(id,integration,commit_oid,state,started_ms,queued_ms)
        SELECT $1,$2,$3,'queued',$4,$4 WHERE NOT EXISTS(SELECT 1 FROM project_validation_runs
            WHERE integration=$2 AND commit_oid=$3 AND state<>'interrupted')
        ON CONFLICT(integration,commit_oid) WHERE state IN ('queued','running','succeeded') DO NOTHING",
        params![RequestId::new().to_string(),integration,commit,crate::unix_ms()])?;
    Ok(())
}

// Validation belongs to the immutable candidate, not to the submission that
// happened to introduce it. Reuse its latest completed result within this
// project; a later failure invalidates an earlier success. Keep the original
// run and log rather than manufacturing duplicate successful runs.
const CANDIDATE_SUCCEEDED:&str="SELECT COALESCE((SELECT v.state='succeeded'
    FROM project_integrations candidate
    JOIN project_integrations checked ON checked.project_id=candidate.project_id
    JOIN project_validation_runs v ON v.integration=checked.sequence
    WHERE candidate.sequence=$1 AND v.commit_oid=$2
        AND v.state IN ('succeeded','failed','script_error')
    ORDER BY v.sequence DESC LIMIT 1),false)";

pub(super) fn succeeded(db: &Connection, integration: u64, commit: &str) -> Result<bool> {
    Ok(db.query_row(CANDIDATE_SUCCEEDED,params![integration,commit],|r|r.get(0))?)
}

pub(super) fn runs(db: &Connection, project: ProjectId) -> Result<Vec<wire::Run>> {
    let rows=db.prepare("SELECT v.id,v.integration,v.commit_oid,v.state,v.runner_id,v.started_ms,
        v.finished_ms,v.exit_code,v.log_utf8,d.direct_id,v.repair_command,v.engineer_command,
        (i.status='integrated' OR EXISTS(SELECT 1 FROM project_validation_runs newer
            WHERE newer.integration=v.integration AND newer.sequence>v.sequence)),v.queued_ms
        FROM project_validation_runs v JOIN project_integrations i ON i.sequence=v.integration
        LEFT JOIN release_agents d ON d.project_id=i.project_id
        WHERE i.project_id=$1 ORDER BY v.sequence DESC LIMIT 32")?
        .query_map([project.to_string()],|r| {
            let state:String=r.get(3)?;
            let engineer:Option<String>=r.get(9)?;
            let repair:Option<String>=r.get(10)?;
            let script_repair:Option<String>=r.get(11)?;
            let superseded:bool=r.get(12)?;
            let next_action=match state.as_str() {
                "failed"|"script_error"|"interrupted" if superseded=>"rechecked",
                "queued"=>"waiting_runner",
                "running"=>"running",
                "succeeded"=>"validated",
                "failed"|"script_error" if repair.is_some() && script_repair.is_some()=>"repair_integration",
                "failed"|"script_error" if repair.is_some()=>"repair_product",
                "script_error" if engineer.is_some()=>"repair_scripts",
                "failed"=>"diagnosing",
                "interrupted"=>"runner_reconnect",
                _=>"diagnosing",
            }.to_owned();
            Ok(wire::Run {id:r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                integration:r.get(1)?,project,commit:r.get(2)?,state,
                runner:r.get::<_,Option<String>>(4)?.map(|s|s.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
                 started_ms:r.get(5)?,queued_ms:r.get(13)?,finished_ms:r.get(6)?,exit_code:r.get(7)?,
                log:String::from_utf8_lossy(&r.get::<_,Vec<u8>>(8)?).into_owned(),
                engineer:engineer.map(|s|s.parse().map_err(|_|pg::Error::Conversion)).transpose()?,next_action})
        })?.collect::<pg::Result<Vec<_>>>()?;
    Ok(rows)
}

pub(super) fn request_engineer(db: &Transaction<'_>, project: ProjectId, reason: &str) -> Result<()> {
    request_source(db,project,Some(reason.as_bytes()),None,None)
}

pub(super) fn request_release_repair(db:&Transaction<'_>,project:ProjectId,release:RequestId) -> Result<()> {
    record_handoff(db,project,"release_failed",Some(release),None)?;
    request_source(db,project,None,None,Some(release))
}

pub(super) fn record_handoff(db:&Transaction<'_>,project:ProjectId,reason:&str,
    release:Option<RequestId>,integration:Option<u64>) -> Result<()> {
    db.execute("INSERT INTO project_handoffs(project_id,at_ms,reason,release_id,integration)
        VALUES($1,$2,$3,$4,$5)",params![project.to_string(),crate::unix_ms(),reason,
        release.map(|id|id.to_string()),integration])?;
    Ok(())
}

pub(super) fn handoffs(db:&Connection,project:ProjectId,include_releases:bool) -> Result<Vec<wire::Handoff>> {
    use wire::HandoffReason::*;
    Ok(db.prepare("SELECT sequence,at_ms,reason,release_id,integration FROM project_handoffs
        WHERE project_id=$1 AND ($2 OR release_id IS NULL) ORDER BY sequence DESC LIMIT 64")?
        .query_map(params![project.to_string(),include_releases],|r| {
            let reason=match r.get::<_,String>(2)?.as_str() {
                "release_failed"=>ReleaseFailed,"engineer_release"=>EngineerRelease,
                "script_changes"=>ScriptChanges,"script_conflict"=>ScriptConflict,
                "validation_retry"=>ValidationRetry,"product_repair"=>ProductRepair,
                _=>return Err(pg::Error::Conversion),
            };
            Ok(wire::Handoff {sequence:r.get(0)?,at_ms:r.get(1)?,reason,
                release:r.get::<_,Option<String>>(3)?.map(|s|s.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
                integration:r.get(4)?})
        })?.collect::<pg::Result<Vec<_>>>()?)
}

fn request_source(db:&Transaction<'_>,project:ProjectId,reason:Option<&[u8]>,
    validation:Option<RequestId>,release:Option<RequestId>) -> Result<()> {
    db.execute("INSERT INTO project_engineer_requests(project_id,reason_utf8,validation_run,release_id,requested_ms)
        VALUES($1,$2,$3,$4,$5) ON CONFLICT(project_id) DO UPDATE SET reason_utf8=excluded.reason_utf8,
        validation_run=excluded.validation_run,release_id=excluded.release_id,
        requested_ms=excluded.requested_ms,command_id=NULL",
        params![project.to_string(),reason,validation.map(|id|id.to_string()),release.map(|id|id.to_string()),crate::unix_ms()])?;
    Ok(())
}

fn excerpt(bytes:&[u8]) -> String {
    let mut start=bytes.len().saturating_sub(32*1024);
    while start<bytes.len() && bytes[start]&0xc0==0x80 {start+=1;}
    format!("{}{}",if start>0 {"[Output tail; the complete log remains in the run history]\n"} else {""},
        String::from_utf8_lossy(&bytes[start..]))
}

impl Store {
    #[doc(hidden)]
    pub fn engineer_repair_commits(&self,project:ProjectId,integration:u64) -> Result<Vec<String>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        Ok(db.prepare("SELECT DISTINCT p.commit_oid FROM project_validation_runs v
            JOIN project_integrations i ON i.sequence=v.integration
            JOIN project_engineer_publications p ON p.command_id=v.engineer_command
            WHERE i.project_id=$1 AND i.sequence=$2")?
            .query_map(params![project.to_string(),integration],|r|r.get(0))?.collect::<pg::Result<Vec<_>>>()?)
    }

    pub(crate) fn engineer_release_request(&self,project: ProjectId,definition: &releases::Definition)
        -> Result<Option<releases::Start>> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        let id=db.query_row("SELECT c.id FROM release_agents a JOIN directs d ON d.id=a.direct_id
            JOIN commands c ON c.stream_id=d.stream_id
            JOIN project_engineer_release_requests q ON q.command_id=c.id
            WHERE a.project_id=$1 AND c.state='succeeded' AND NOT q.configuration_blocked
            AND NOT EXISTS(SELECT 1 FROM project_releases r WHERE r.id=c.id)
            ORDER BY c.created_ms,c.id LIMIT 1",
            [project.to_string()],|r|r.get::<_,String>(0)).optional()?;
        let Some(id)=id else {return Ok(None);};
        let command=super::command_storage::load(&db,id.parse().map_err(|_|StoreError::Internal)?)?;
        let Some(CommandOutput::Agent{agent})=command.result else {return Ok(None);};
        let Some(values)=wire::release_request(&agent.summary) else {return Ok(None);};
        let values=match definition.manifest.values(values) {
            Ok(values)=>values,
            Err(error)=>{
                db.execute("UPDATE project_engineer_release_requests SET configuration_blocked=true WHERE command_id=$1",[&id])?;
                request_engineer(&db,project,&format!("The chat release request has invalid or missing manifest inputs: {error}. \
                    Ask for necessary inputs in this conversation, then issue a corrected FACTORY_RELEASE_REQUEST control line. \
                    No release was started."))?;
                db.commit()?;
                return Ok(None);
            },
        };
        let result=Some(releases::Start {request_id:id.parse().map_err(|_|StoreError::Internal)?,
            script:definition.script.clone(),manifest_blob:definition.manifest_blob.clone(),
            runner:definition.manifest.runner_selection.then_some(command.runner_id),attributes:values});
        db.commit()?;
        Ok(result)
    }

    pub(crate) fn engineer_publication(&self, runner: RunnerId, project: ProjectId) -> Result<Option<CommandId>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        Ok(db.query_row("SELECT c.id FROM release_agents a JOIN directs d ON d.id=a.direct_id
            JOIN commands c ON c.id=d.current_command_id
            WHERE a.project_id=$1 AND c.runner_id=$2 AND c.state='succeeded'
            AND NOT EXISTS(SELECT 1 FROM project_engineer_publications p WHERE p.command_id=c.id)",
            params![project.to_string(),runner.to_string()],|r|r.get::<_,String>(0)).optional()?
            .map(|s|s.parse().map_err(|_|StoreError::Internal)).transpose()?)
    }

    pub(crate) fn publish_engineer(&self, runner: RunnerId, project: ProjectId, input: wire::Publish,
        bundle: &Path) -> Result<()> {
        {
            let db=self.0.read().map_err(|_|StoreError::Internal)?;
            let previous=db.query_row("SELECT p.commit_oid FROM project_engineer_publications p
                JOIN commands c ON c.id=p.command_id JOIN streams s ON s.id=c.stream_id
                WHERE p.command_id=$1 AND c.runner_id=$2 AND s.project_id=$3",
                params![input.command.to_string(),runner.to_string(),project.to_string()],|r|r.get::<_,String>(0)).optional()?;
            if let Some(previous)=previous {
                return if previous==input.oid {Ok(())} else {Err(StoreError::WorkConflict)};
            }
        }
        if self.engineer_publication(runner,project)?!=Some(input.command) {return Err(StoreError::WorkConflict);}
        let repo=self.import_integration(project,&input.oid,bundle)?;
        // Build replacement candidates outside the database writer lock.
        let pending={
            let db=self.0.read().map_err(|_|StoreError::Internal)?;
            db.query_row("SELECT sequence,resolution_oid FROM project_integrations
                WHERE project_id=$1 AND status='proposed' ORDER BY sequence LIMIT 1",
                [project.to_string()],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?))).optional()?
        };
        let replacement=if let Some((_,candidate))=&pending {
            super::project_sync::merge_tips(&repo,candidate,std::slice::from_ref(&input.oid))?
        } else {None};
        if let Some(oid)=&replacement {super::project_sync::keep(&repo,oid)?;}
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        let current:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM release_agents a JOIN directs d ON d.id=a.direct_id
            JOIN commands c ON c.id=d.current_command_id WHERE a.project_id=$1 AND c.id=$2
            AND c.runner_id=$3 AND c.state='succeeded')",
            params![project.to_string(),input.command.to_string(),runner.to_string()],|r|r.get(0))?;
        if !current {return Err(StoreError::WorkConflict);}
        if db.query_row("SELECT EXISTS(SELECT 1 FROM project_engineer_publications WHERE command_id=$1)",
            [input.command.to_string()],|r|r.get::<_,bool>(0))? {return Ok(());}
        if let Some((sequence,candidate))=pending {
            let merge_conflict=replacement.is_none();
            if let Some(replacement)=replacement.filter(|replacement|*replacement!=candidate) {
                if db.execute("UPDATE project_integrations SET resolution_oid=$1
                    WHERE sequence=$2 AND status='proposed' AND resolution_oid=$3",
                    params![replacement,sequence,candidate])?!=1 {return Err(StoreError::WorkConflict);}
                record_handoff(&db,project,"script_changes",None,Some(sequence))?;
                queue(&db,sequence,&replacement)?;
            } else if merge_conflict {
                // Preserve both tips. The Merger receives the Engineer's script
                // commit as an additional mandatory parent, never a user task.
                if db.execute("UPDATE project_integrations SET status='conflict',oid=resolution_oid,
                    resolution_oid=NULL,merger_command=NULL,merger_prepare=NULL,retry_after_ms=0
                    WHERE sequence=$1 AND status='proposed' AND resolution_oid=$2",
                    params![sequence,candidate])?!=1 {return Err(StoreError::WorkConflict);}
                db.execute("UPDATE project_validation_runs SET engineer_command=$1,repair_command=$1
                    WHERE integration=$2 AND commit_oid=$3",
                    params![input.command.to_string(),sequence,candidate])?;
                record_handoff(&db,project,"script_conflict",None,Some(sequence))?;
            } else {
                // A diagnosis without changes must trigger the appropriate repair,
                // not falsely revalidate the same failing tree.
                let command=super::command_storage::load(&db,input.command)?;
                let summary=match &command.result {
                    Some(CommandOutput::Agent{agent})=>agent.summary.as_str(),
                    _=>"",
                };
                let retry=summary.lines().find_map(|line|line.strip_prefix("FACTORY_CHECK_RETRY:"))
                    .and_then(|id|id.parse::<RequestId>().ok());
                let diagnosis=match &command.result {
                    Some(CommandOutput::Agent{agent})=>agent.summary.lines()
                        .find_map(|line|line.strip_prefix("FACTORY_CHECK_PRODUCT_ERROR:"))
                        .and_then(|id|id.parse::<RequestId>().ok()),
                    _=>None,
                };
                let product=if let Some(id)=diagnosis {
                    db.query_row("SELECT EXISTS(SELECT 1 FROM project_validation_runs WHERE id=$1
                        AND integration=$2 AND commit_oid=$3 AND state IN ('failed','script_error'))",
                        params![id.to_string(),sequence,candidate],|r|r.get::<_,bool>(0))?
                } else {false};
                let tooling_retry=if let Some(id)=retry {
                    db.query_row("SELECT EXISTS(SELECT 1 FROM project_validation_runs WHERE id=$1
                        AND integration=$2 AND commit_oid=$3 AND state IN ('failed','script_error'))",
                        params![id.to_string(),sequence,candidate],|r|r.get::<_,bool>(0))?
                } else {false};
                let failed_checks:u64=db.query_row("SELECT COUNT(*) FROM project_validation_runs
                    WHERE integration=$1 AND state IN ('failed','script_error')",[sequence],|r|r.get(0))?;
                let previous_diagnosis:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM project_engineer_publications p
                    JOIN commands c ON c.id=p.command_id JOIN streams s ON s.id=c.stream_id
                    WHERE s.project_id=$1 AND p.command_id<>$2 AND c.created_ms>=
                        (SELECT MIN(finished_ms) FROM project_validation_runs
                         WHERE integration=$3 AND state IN ('failed','script_error')))",
                    params![project.to_string(),input.command.to_string(),sequence],|r|r.get(0))?;
                let action=diagnosis_action(product,tooling_retry,failed_checks,previous_diagnosis);
                if action==DiagnosisAction::Retry {
                    record_handoff(&db,project,"validation_retry",None,Some(sequence))?;
                    db.execute("INSERT INTO project_validation_runs(id,integration,commit_oid,state,started_ms,queued_ms)
                        SELECT $1,$2,$3,'queued',$4,$4 WHERE NOT EXISTS(SELECT 1 FROM project_validation_runs
                            WHERE integration=$2 AND commit_oid=$3 AND state IN ('queued','running','succeeded'))
                        ON CONFLICT(integration,commit_oid) WHERE state IN ('queued','running','succeeded') DO NOTHING",
                        params![RequestId::new().to_string(),sequence,candidate,crate::unix_ms()])?;
                } else if action==DiagnosisAction::Merger {
                    db.execute("UPDATE project_integrations SET status='conflict',oid=resolution_oid,
                        resolution_oid=NULL,merger_command=NULL,merger_prepare=NULL,retry_after_ms=0 WHERE sequence=$1",[sequence])?;
                    db.execute("UPDATE project_validation_runs SET repair_command=$1 WHERE integration=$2
                        AND commit_oid=$3 AND state IN ('failed','script_error')",
                        params![input.command.to_string(),sequence,candidate])?;
                    record_handoff(&db,project,"product_repair",None,Some(sequence))?;
                } else {
                    request_engineer(&db,project,"The validation still fails and the last Engineer turn made no script change. \
                        Inspect the failing candidate, repair tooling and request FACTORY_CHECK_RETRY:<run-id>, or identify a product defect with FACTORY_CHECK_PRODUCT_ERROR:<run-id>. \
                        Do not report completion without the correction or diagnosis.")?;
                }
            }
        } else {
            let head=db.query_row("SELECT head FROM project_sync WHERE project_id=$1",
                [project.to_string()],|r|r.get::<_,Option<String>>(0)).optional()?.flatten();
            if head.as_deref()!=Some(&input.oid) {
                let integration=Self::queue_integration(&db,project,&format!("engineer/{}",input.command),None,&input.oid)?;
                record_handoff(&db,project,"script_changes",None,Some(integration))?;
            }
        }
        db.execute("INSERT INTO project_engineer_publications(command_id,commit_oid) VALUES($1,$2)",
            params![input.command.to_string(),input.oid])?;
        db.commit()?;
        self.wake_scheduler();
        Ok(())
    }

    pub(crate) fn project_check_runs(&self, project: ProjectId) -> Result<Vec<wire::Run>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        super::relational::load_project(&db,project)?;
        runs(&db,project)
    }

    pub(crate) fn runner_project_check_runs(&self, runner: RunnerId, id: CommandId) -> Result<Vec<wire::Run>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let command=super::command_storage::load(&db,id)?;
        let owner=super::relational::load_stream(&db,command.stream_id)?;
        if !engineer_validation_reader(runner,&command,&owner) { return Err(StoreError::WorkConflict); }
        runs(&db,owner.project_id)
    }

    pub(crate) fn claim_project_check(&self, runner: RunnerId, registration: RegistrationId) -> Result<Option<wire::Job>> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        // Restart/disconnect retries get a new run identity. A delayed result
        // from the old attempt can never authorize the new attempt.
        db.execute("UPDATE project_validation_runs SET state='interrupted',registration=NULL,finished_ms=$1
            WHERE state='running' AND lease_until<$1",[crate::unix_ms()])?;
        let row=db.query_row("SELECT v.id,i.project_id,v.commit_oid,p.base_branch FROM project_validation_runs v
            JOIN project_integrations i ON i.sequence=v.integration JOIN active_projects p ON p.id=i.project_id
            WHERE v.state='queued' AND NOT p.paused AND i.status='proposed' AND i.resolution_oid=v.commit_oid
            AND (EXISTS(SELECT 1 FROM project_runner_bindings b WHERE b.project_id=p.id AND b.runner_id=$1)
                OR EXISTS(SELECT 1 FROM project_mirrors m WHERE m.project_id=p.id AND m.runner_id=$1))
            AND (p.mapping_kind IS DISTINCT FROM 'runner' OR p.mapping_runner=$1)
            AND NOT EXISTS(SELECT 1 FROM release_agents a JOIN directs d ON d.id=a.direct_id
                WHERE a.project_id=p.id AND d.selection_runner IS NOT NULL AND d.selection_runner<>$1)
            AND NOT EXISTS(SELECT 1 FROM project_releases r WHERE r.project_id=p.id AND r.active=1)
            ORDER BY v.started_ms LIMIT 1 FOR UPDATE OF v SKIP LOCKED",
            [runner.to_string()],|r|Ok(wire::Job {
                id:r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                project:r.get::<_,String>(1)?.parse().map_err(|_|pg::Error::Conversion)?,
                commit:r.get(2)?,branch:r.get(3)?})).optional()?;
        if let Some(job)=&row {
            db.execute("UPDATE project_validation_runs SET state='running',runner_id=$1,registration=$2,
                 lease_until=$3,queued_ms=COALESCE(queued_ms,started_ms),started_ms=$4 WHERE id=$5",
                params![runner.to_string(),registration.to_string(),crate::unix_ms()+LEASE,crate::unix_ms(),job.id.to_string()])?;
        }
        db.commit()?;
        Ok(row)
    }

    pub(crate) fn update_project_check(&self, runner: RunnerId, registration: RegistrationId,
        id: RequestId, input: wire::Update) -> Result<bool> {
        if input.log.len()>64*1024 || input.script_error && input.exit_code.is_none() {
            return Err(StoreError::Invalid("Invalid validation output"));
        }
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        // A terminal acknowledgement can be lost. Recognize an identical
        // replay without changing the result or executing the script again.
        if let Some(code)=input.exit_code {
            let duplicate:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM project_validation_runs
                WHERE id=$1 AND runner_id=$2 AND registration=$3 AND state IN ('succeeded','failed','script_error')
                AND exit_code=$4 AND octet_length(log_utf8)=$5
                AND substring(log_utf8 FROM $6::integer)=$7::bytea)",
                params![id.to_string(),runner.to_string(),registration.to_string(),code,
                    input.offset.saturating_add(input.log.len() as u64),input.offset.saturating_add(1),input.log.as_bytes()],
                |r|r.get(0))?;
            if duplicate {return Ok(true);}
        }
        let row=db.query_row("SELECT v.integration,i.project_id,v.commit_oid,v.log_utf8
            FROM project_validation_runs v JOIN project_integrations i ON i.sequence=v.integration
            WHERE v.id=$1 AND v.runner_id=$2 AND v.registration=$3 AND v.state='running'
            AND v.lease_until>=$4 AND i.status='proposed' AND i.resolution_oid=v.commit_oid FOR UPDATE OF v",
            params![id.to_string(),runner.to_string(),registration.to_string(),crate::unix_ms()],
            |r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Vec<u8>>(3)?))).optional()?;
        let Some((_integration,project,_commit,mut log))=row else {return Ok(false);};
        if !append_output(&mut log,&input)? {
            db.execute("UPDATE project_validation_runs SET lease_until=$1 WHERE id=$2",
                params![crate::unix_ms()+LEASE,id.to_string()])?;
            db.commit()?;
            return Ok(true);
        }
        let state=match input.exit_code {
            None=>"running",Some(0)=>"succeeded",
            Some(_)=>if input.script_error {"script_error"} else {"failed"},
        };
        db.execute("UPDATE project_validation_runs SET state=$1,log_utf8=$2,exit_code=$3,
            finished_ms=$4,lease_until=$5 WHERE id=$6",
            params![state,log,input.exit_code,input.exit_code.map(|_|crate::unix_ms()),crate::unix_ms()+LEASE,id.to_string()])?;
        let project:ProjectId=project.parse().map_err(|_|StoreError::Internal)?;
        if matches!(state,"failed"|"script_error") {
            request_source(&db,project,None,Some(id),None)?;
        }
        super::sync_targets::changed(&db,project)?;
        db.commit()?;
        self.wake_scheduler();
        Ok(true)
    }

    pub(crate) fn engineer_observe(&self, project: ProjectId, candidate: releases::AvailableRunner,
        observation: &wire::Observation) -> Result<()> {
        {
            let db=self.0.read().map_err(|_|StoreError::Internal)?;
            let project=super::relational::load_project(&db,project)?;
            if matches!(project.runner_mapping,Some(ProjectRunnerMapping::Runner(runner)) if runner!=candidate.id) {
                return Ok(());
            }
        }
        {
            let db=self.0.get().map_err(|_|StoreError::Internal)?;
            // The first prompt initially points at PrepareWorkspace. Follow
            // its actual RunAgent turn so failed setup is automatically resumed.
            db.execute("UPDATE project_engineer_requests q SET command_id=d.current_command_id
                FROM release_agents a JOIN directs d ON d.id=a.direct_id
                JOIN commands old ON old.stream_id=d.stream_id
                WHERE q.project_id=$1 AND a.project_id=q.project_id AND old.id=q.command_id
                AND old.kind='prepare_workspace' AND old.state='succeeded'
                AND d.current_command_id IS NOT NULL AND d.current_command_id<>old.id",
                [project.to_string()])?;
        }
        let reason={
            let db=self.0.read().map_err(|_|StoreError::Internal)?;
            let missing=observation.validation.is_none() || !matches!(candidate.configuration,releases::Configuration::Ready(_));
            let requested=db.query_row("SELECT reason_utf8,validation_run,release_id FROM project_engineer_requests WHERE project_id=$1
                AND (command_id IS NULL OR EXISTS(SELECT 1 FROM commands c WHERE c.id=command_id AND c.state='failed'))",
                [project.to_string()],|r|Ok((r.get::<_,Option<Vec<u8>>>(0)?,r.get::<_,Option<String>>(1)?,
                    r.get::<_,Option<String>>(2)?))).optional()?;
            let requested=match requested {
                Some((Some(reason),_,_))=>Some(String::from_utf8_lossy(&reason).into_owned()),
                Some((_,Some(id),_))=>{
                    let (integration,commit,log)=db.query_row("SELECT integration,commit_oid,log_utf8
                        FROM project_validation_runs WHERE id=$1",[&id],
                        |r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,r.get::<_,Vec<u8>>(2)?)))?;
                    Some(format!("Validation of integration #{integration}, commit {commit}, failed.\n\
                        Inspect the exact candidate (git show {commit}) and diagnose the failure. Repair script/tooling \
                        problems only. Do not weaken tests. If a tooling repair needs no new commit, request another \
                        deterministic run with FACTORY_CHECK_RETRY:{id}. For a product defect do not change product code; finish with \
                        the exact line FACTORY_CHECK_PRODUCT_ERROR:{id}\nRunner output:\n{}",excerpt(&log)))
                },
                Some((_,_,Some(id)))=>{
                    let (release,log,_)=super::catalog_storage::query_releases(&db,
                        "WHERE project_id=$1 AND id=$2",params![project.to_string(),id])?
                        .pop().ok_or(StoreError::NotFound)?;
                    Some(format!("Release {} failed. Diagnose and repair technical script/tooling errors without \
                        weakening checks. Preserve the run history. Inspect tags, uploads and deployment receipts \
                        before any retry; never repeat external effects blindly. Product errors belong to the Merger. \
                        Previous attributes: {}\nOutput:\n{}",release.id,serde_json::to_string(&release.attributes)?,excerpt(log.as_bytes())))
                },
                _=>None,
            };
            requested.or_else(||missing.then(||
                "Set up .factory/release.sh and .factory/validate.sh for this project. Inspect its actual language, \
                build system and existing CI. Run the validation without test services, repair tooling problems, \
                commit the scripts and report the result. Never weaken or remove tests.".into()))
        };
        let Some(reason)=reason else {return Ok(());};
        if !candidate.agent_ready {return Ok(());}
        let direct=self.release_agent(project,vec![candidate.clone()])?;
        let body=factory_protocol::directs::PromptDirect {request_id:RequestId::new(),prompt:reason.clone(),
            images:vec![],files:vec![],selection:if direct.selection.is_none() {
                Some(factory_protocol::directs::DirectSelection {runner_id:candidate.id,model:None,optional_mcps:None})
            } else {None}};
        // The existing Direct lifecycle fences active turns and keeps questions
        // in the same persistent session. Never interrupt an operator's chat.
        match self.prompt_direct(direct.id,body) {
            Ok(updated)=>{
                let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
                let db=connection.transaction()?;
                db.execute("INSERT INTO project_engineer_requests(project_id,reason_utf8,requested_ms,command_id)
                    VALUES($1,$2,$3,$4) ON CONFLICT(project_id) DO UPDATE SET command_id=excluded.command_id",
                    params![project.to_string(),reason.as_bytes(),crate::unix_ms(),updated.current_command_id.map(|c|c.to_string())])?;
                db.commit()?;
            },
            Err(StoreError::WorkConflict|StoreError::Invalid(_))=>{},
            Err(error)=>return Err(error),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stateless_candidate_validation_reuse_requires_exact_commit_same_project_and_latest_result() {
        assert!(CANDIDATE_SUCCEEDED.contains("checked.project_id=candidate.project_id"));
        assert!(CANDIDATE_SUCCEEDED.contains("candidate.sequence=$1 AND v.commit_oid=$2"));
        assert!(CANDIDATE_SUCCEEDED.contains("v.state='succeeded'"));
        assert!(CANDIDATE_SUCCEEDED.contains("v.state IN ('succeeded','failed','script_error')"));
        assert!(CANDIDATE_SUCCEEDED.contains("ORDER BY v.sequence DESC LIMIT 1"));
        assert!(!CANDIDATE_SUCCEEDED.contains("log_utf8"));
    }
    #[test]
    fn stateless_validation_log_retries_are_idempotent_and_cannot_rewrite_output() {
        let mut log=Vec::new();
        let first=wire::Update {offset:0,log:"prüfen\n".into(),..Default::default()};
        assert!(append_output(&mut log,&first).unwrap());
        assert!(!append_output(&mut log,&first).unwrap());
        assert_eq!(String::from_utf8(log.clone()).unwrap(),"prüfen\n");
        let bad=wire::Update{log:"rewrite".into(),..first.clone()};
        assert!(append_output(&mut log,&bad).is_err());
        let gap=wire::Update{offset:100,..first.clone()};
        assert!(append_output(&mut log,&gap).is_err());
        let next=wire::Update{offset:log.len() as u64,log:"ok\n".into(),..Default::default()};
        assert!(append_output(&mut log,&next).unwrap());
        assert_eq!(String::from_utf8(log).unwrap(),"prüfen\nok\n");
    }
    #[test]
    fn stateless_engineer_migration_preserves_existing_sessions_and_uses_typed_relations() {
        let sql=include_str!("../../postgres/100_project_engineer.sql");
        assert!(sql.contains("REFERENCES project_integrations(sequence)"));
        assert!(sql.contains("WHERE state IN ('queued','running','succeeded')"));
        assert!(!sql.to_lowercase().contains("json"));
        assert!(!sql.contains("DROP TABLE"));
        assert!(!sql.contains("DELETE FROM release_agents"));
    }
}
