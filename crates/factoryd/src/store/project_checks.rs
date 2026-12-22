use super::*;
use factory_protocol::{project_checks as wire, releases};

const LEASE: u64=30_000;

// Cleanup and publication must use the same work scope. Historical Direct
// pointers are not publication jobs: only the canonical Engineer and explicit
// migration origins are serviced, never an abandoned superseded owner.
const ENGINEER_PUBLICATION_FACTS: &str = "SELECT c.id,d.current_command_id,
        EXISTS(SELECT 1 FROM factory_engineer_origins old
            WHERE old.direct_id=d.id AND old.previous_command_id=c.id),
        EXISTS(SELECT 1 FROM project_engineer_publications p WHERE p.command_id=c.id)
    FROM release_agents owner JOIN directs d ON d.id=owner.direct_id
    JOIN commands c ON c.id=d.current_command_id OR EXISTS(
        SELECT 1 FROM factory_engineer_origins old WHERE old.direct_id=d.id AND old.previous_command_id=c.id)
    JOIN command_agents a ON a.command_id=c.id
    WHERE owner.project_id=$1 AND c.kind='run_agent' AND c.state='succeeded' AND a.role='release-agent'
        AND c.runner_id<>$3
        AND ($2::text IS NULL OR c.runner_id=$2)
    ORDER BY c.rowid";

pub(super) fn engineer_publication_needed(command: &str, current: Option<&str>, migration_origin: bool, published: bool) -> bool {
    (current == Some(command) || migration_origin) && !published
}

pub(super) fn pending_engineer_publications(db: &Connection, project: ProjectId, runner: Option<RunnerId>) -> Result<Vec<CommandId>> {
    let rows = db.prepare(ENGINEER_PUBLICATION_FACTS)?
        .query_map(params![project.to_string(),runner.map(|id|id.to_string()),FACTORY_EXECUTOR_ID], |row|
            Ok((row.get::<_,String>(0)?, row.get::<_,Option<String>>(1)?,
                row.get::<_,bool>(2)?, row.get::<_,bool>(3)?)))?;
    let mut pending = Vec::new();
    for row in rows {
        let (command, current, migration_origin, published) = row?;
        if engineer_publication_needed(&command, current.as_deref(), migration_origin, published) {
            pending.push(command.parse().map_err(|_|StoreError::Internal)?);
        }
    }
    Ok(pending)
}

#[test]
fn stateless_engineer_cleanup_and_worker_share_canonical_publication_sources() {
    assert!(ENGINEER_PUBLICATION_FACTS.contains("FROM release_agents owner JOIN directs d ON d.id=owner.direct_id"));
    assert!(ENGINEER_PUBLICATION_FACTS.contains("WHERE owner.project_id=$1"));
    assert!(ENGINEER_PUBLICATION_FACTS.contains("old.direct_id=d.id AND old.previous_command_id=c.id"));
    assert!(ENGINEER_PUBLICATION_FACTS.contains("project_engineer_publications p WHERE p.command_id=c.id"));
    assert!(ENGINEER_PUBLICATION_FACTS.contains("($2::text IS NULL OR c.runner_id=$2)"));
    assert!(ENGINEER_PUBLICATION_FACTS.ends_with("ORDER BY c.rowid"));
    let source=include_str!("project_agents.rs").split("pub fn delete_project_agent_sessions").nth(1).unwrap()
        .split("pub fn next_project_agent_session_deletion").next().unwrap();
    assert!(!source.contains("factory_engineer::reset(tx,project,body.request_id)"));
    assert!(ENGINEER_PUBLICATION_FACTS.contains("c.runner_id<>$3"),
        "A native Factory conversation never waits for legacy Runner publication");
}

// Validation downloads the immutable candidate into its own temporary checkout.
// Any connected, capable Runner may pull it, even without a local project binding.
const CLAIM_CHECK: &str = "SELECT v.id,i.project_id,v.commit_oid,p.base_branch FROM project_validation_runs v
    JOIN project_integrations i ON i.sequence=v.integration JOIN active_projects p ON p.id=i.project_id
    WHERE v.state='queued' AND NOT p.paused AND i.status='proposed' AND i.resolution_oid=v.commit_oid
    ORDER BY v.started_ms LIMIT 1 FOR UPDATE OF v SKIP LOCKED";

#[test]
fn stateless_project_validation_is_independent_of_checkout_placement_and_intent_capacity() {
    assert!(CLAIM_CHECK.contains("i.resolution_oid=v.commit_oid"));
    assert!(CLAIM_CHECK.contains("NOT p.paused"));
    assert!(CLAIM_CHECK.contains("FOR UPDATE OF v SKIP LOCKED"));
    for dependency in ["project_runner_bindings", "project_mirrors", "scheduler_policies",
        "streams", "commands", "execution_command"] {
        assert!(!CLAIM_CHECK.contains(dependency), "{dependency}");
    }
    assert!(!CLAIM_CHECK.contains("project_releases"));
    for retired in ["mapping_kind", "mapping_runner", "runner_mapping", "project_sync_ready"] {
        assert!(!CLAIM_CHECK.contains(retired));
    }
    let migration = include_str!("../../postgres/129_retire_project_runner_mapping.sql");
    assert!(migration.contains("CHECK (mapping_kind IS NOT DISTINCT FROM 'automatic' AND mapping_runner IS NULL)"));
    assert!(migration.contains("r.runner_id=p.mapping_runner"));
    for independent in ["DELETE FROM directs", "UPDATE directs", "DELETE FROM project_runner_bindings",
        "DELETE FROM project_mirrors", "UPDATE tickets", "DELETE FROM commands"] {
        assert!(!migration.contains(independent));
    }
}

/// Read the same script the Runner executes, from the immutable Factory head.
/// A failed Git read must not be reported as a missing script.
pub(super) fn validation_script(repository: &std::path::Path, head: &str) -> Option<bool> {
    if !valid_git_oid(head) { return None; }
    let listing = super::read_observations::git_output(repository,
        &["ls-tree", head, "--", wire::SCRIPT])?;
    Some(listing.lines().any(|entry| entry.split_once('\t').is_some_and(|(object, path)|
        path == wire::SCRIPT && (object.starts_with("100644 blob ") || object.starts_with("100755 blob ")))))
}

#[test]
fn stateless_validate_script_presence_comes_from_the_requested_commit_not_working_files() {
    let repository = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let output = std::process::Command::new("git").current_dir(repository.path())
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                "-c", "core.hooksPath=/dev/null", "-c", "commit.gpgsign=false"])
            .args(args).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    git(&["init", "-b", "main"]);
    git(&["commit", "--allow-empty", "-m", "No validation yet"]);
    let absent = git(&["rev-parse", "HEAD"]);
    assert_eq!(validation_script(repository.path(), &absent), Some(false));
    std::fs::create_dir(repository.path().join(".factory")).unwrap();
    std::fs::write(repository.path().join(wire::SCRIPT), "#!/bin/bash\nexit 0\n").unwrap();
    assert_eq!(validation_script(repository.path(), &absent), Some(false), "Uncommitted files are not Factory content");
    git(&["add", "."]);
    git(&["commit", "-m", "Add validation"]);
    let present = git(&["rev-parse", "HEAD"]);
    assert_eq!(validation_script(repository.path(), &present), Some(true));
    assert_eq!(validation_script(repository.path(), &absent), Some(false));
    std::fs::remove_file(repository.path().join(wire::SCRIPT)).unwrap();
    assert_eq!(validation_script(repository.path(), &present), Some(true), "Read the committed script, not local deletions");
    assert_eq!(validation_script(repository.path(), &"f".repeat(40)), None);
    assert_eq!(validation_script(repository.path(), "invalid"), None);
}

fn chat_validation_reader(runner:RunnerId,command:&RunnerCommand,owner:&Workstream) -> bool {
    command.runner_id==runner && owner.runner_id==runner && command.stream_id==owner.id
        && command.ownership_epoch==owner.ownership_epoch && command.state==CommandState::Accepted
        && command.kind==CommandKind::RunAgent
        && command.agent_spec.as_ref().is_some_and(|spec|spec.role==factory_protocol::directs::ROLE)
}

#[test]
fn stateless_chat_validation_history_is_bound_to_the_active_owned_command() {
    let runner=RunnerId::new();
    let owner=Workstream {id:StreamId::new(),project_id:ProjectId::new(),runner_id:runner,
        ownership_epoch:3,revision:Revision(1),checkpoint:None,goal:String::new(),branch:String::new(),
        ticket_ids:vec![],status:StreamState::Running,created_unix_ms:1};
    let command=RunnerCommand {id:CommandId::new(),stream_id:owner.id,runner_id:runner,
        ownership_epoch:3,kind:CommandKind::RunAgent,state:CommandState::Accepted,intent_key:None,
        result:None,workspace_spec:None,agent_progress:None,created_unix_ms:1,
        agent_spec:Some(serde_json::from_value(serde_json::json!({
            "role":factory_protocol::directs::ROLE,"prompt":"","profile":ExecutionProfile::default()
        })).unwrap())};
    assert!(chat_validation_reader(runner,&command,&owner));
    assert!(!chat_validation_reader(RunnerId::new(),&command,&owner));
    let mut transferred=owner.clone();transferred.runner_id=RunnerId::new();
    assert!(!chat_validation_reader(runner,&command,&transferred));
    transferred=owner.clone();transferred.ownership_epoch+=1;
    assert!(!chat_validation_reader(runner,&command,&transferred));
    let mut finished=command.clone();finished.state=CommandState::Succeeded;
    assert!(!chat_validation_reader(runner,&finished,&owner));
    let mut worker=command.clone();worker.agent_spec.as_mut().unwrap().role.clear();
    assert!(!chat_validation_reader(runner,&worker,&owner));
    worker.agent_spec.as_mut().unwrap().role = factory_protocol::releases::AGENT_ROLE.into();
    assert!(!chat_validation_reader(runner,&worker,&owner));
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

// Compatibility for Runner versions that encoded transport loss as script exit 2.
// Match only our exact generated diagnostic, never arbitrary validator output.
fn legacy_lease_interruption(state:&str,exit:Option<i32>,log:&[u8])->bool {
    state=="script_error" && exit==Some(2) && [
        "Runner validation lease could not be renewed; execution stopped",
        "Validation ownership expired; stop this execution",
        "Factory unavailable; validation stopped without publishing success",
    ].iter().any(|message|log.ends_with(format!("\nValidation execution error: {message}\n").as_bytes()))
}

pub(super) fn recover_lease_interruptions(db:&Transaction<'_>)->Result<()> {
    let rows=db.prepare("SELECT v.id,i.sequence,i.project_id,v.commit_oid,v.state,v.exit_code,v.log_utf8,
            i.merger_command
        FROM project_integrations i JOIN active_projects p ON p.id=i.project_id
        JOIN LATERAL (SELECT * FROM project_validation_runs v WHERE v.integration=i.sequence
            AND v.commit_oid=i.resolution_oid ORDER BY v.sequence DESC LIMIT 1) v ON true
        WHERE NOT p.paused AND i.status IN ('proposed','conflict') AND v.state='script_error'
            AND v.exit_code=2 AND position($1::bytea IN v.log_utf8)>0
        ORDER BY i.sequence LIMIT 16 FOR UPDATE OF i SKIP LOCKED")?
        .query_map([b"\nValidation execution error: ".as_slice()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u64>(1)?,r.get::<_,String>(2)?,
            r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,Option<i32>>(5)?,
            r.get::<_,Vec<u8>>(6)?,r.get::<_,Option<String>>(7)?)))?.collect::<pg::Result<Vec<_>>>()?;
    for (run,integration,project,commit,state,exit,log,repair) in rows {
        if !legacy_lease_interruption(&state,exit,&log) {continue;}
        if let Some(repair)=repair {
            // Never interrupt a native repair turn or replay an attempted prompt.
            let safe:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM commands c
                JOIN factory_merger_executions e ON e.command_id=c.id
                WHERE c.id=$1 AND c.runner_id=$2 AND c.state='pending'
                    AND NOT e.prompt_attempted AND NOT e.prompt_admitted)",
                params![repair,super::factory_merger::actor().to_string()],|r|r.get(0))?;
            if !safe {continue;}
            db.query_row("SELECT id FROM commands WHERE id=$1 FOR UPDATE",[&repair],|r|r.get::<_,String>(0))?;
            let mut command=super::command_storage::load(db,repair.parse().map_err(|_|StoreError::Internal)?)?;
            if command.state!=CommandState::Pending {continue;}
            let progress=AgentProgress {session_id:command.session_id(),message_id:agent_message_id(command.id),
                phase:AgentPhase::Failed,summary:"Reparatur vor dem Start beendet: Die Runner-Verbindung brach ab, nicht das Projektskript. Die Factory wiederholt die Prüfung automatisch.".into()};
            command.state=CommandState::Failed;
            command.agent_progress=Some(progress.clone());
            command.result=Some(CommandOutput::Agent {agent:progress});
            super::work::save_command(db,&command,"failed")?;
            let mut owner=super::work::stream(db,command.stream_id)?;
            super::work::save_stream(db,&mut owner,StreamState::Blocked)?;
        }
        db.execute("UPDATE project_validation_runs SET state='interrupted',exit_code=NULL WHERE id=$1",[run])?;
        db.execute("UPDATE project_integrations SET status='proposed',merger_prepare=NULL,
            merger_command=NULL,retry_after_ms=0 WHERE sequence=$1",[integration])?;
        queue(db,integration,&commit)?;
        super::sync_targets::changed(db,project.parse().map_err(|_|StoreError::Internal)?)?;
    }
    Ok(())
}

fn validation_required(current: bool, validated: bool, latest: Option<&str>) -> bool {
    current && !validated && matches!(latest,None|Some("interrupted"))
}

pub(super) fn queue(db: &Transaction<'_>, integration: u64, commit: &str) -> Result<()> {
    let (current,latest)=db.query_row("SELECT
        EXISTS(SELECT 1 FROM project_integrations WHERE sequence=$1 AND status='proposed' AND resolution_oid=$2),
        (SELECT v.state FROM project_validation_runs v
            JOIN project_integrations checked ON checked.sequence=v.integration
            JOIN project_integrations owner ON owner.project_id=checked.project_id
            WHERE owner.sequence=$1 AND v.commit_oid=$2 ORDER BY v.sequence DESC LIMIT 1)",
        params![integration,commit],|r|Ok((r.get::<_,bool>(0)?,r.get::<_,Option<String>>(1)?)))?;
    if !validation_required(current,succeeded(db,integration,commit)?,latest.as_deref()) {return Ok(());}
    db.execute("INSERT INTO project_validation_runs(id,integration,commit_oid,state,started_ms,queued_ms)
        VALUES($1,$2,$3,'queued',$4,$4)
        ON CONFLICT(integration,commit_oid) WHERE state IN ('queued','running','succeeded') DO NOTHING",
        params![RequestId::new().to_string(),integration,commit,crate::unix_ms()])?;
    Ok(())
}

#[test]
fn stateless_shared_candidate_validation_has_one_run_and_only_interruptions_are_repeated() {
    for current in [false,true] {
        for validated in [false,true] {
            for latest in [None,Some("queued"),Some("running"),Some("succeeded"),
                Some("failed"),Some("script_error"),Some("interrupted")] {
                assert_eq!(validation_required(current,validated,latest),
                    current && !validated && (latest.is_none() || latest==Some("interrupted")));
            }
        }
    }
    // A disconnected runner retries the same candidate, not an agent prompt.
    assert!(validation_required(true,false,Some("interrupted")));
    assert!(!validation_required(true,false,Some("running")));
    assert!(!validation_required(false,false,Some("interrupted")));
}

// Validation belongs to the immutable candidate, not to the submission that
// happened to introduce it. Reuse its latest completed result within this
// project; a later failure invalidates an earlier success. Keep the original
// run and log rather than manufacturing duplicate successful runs.
pub(super) const CANDIDATE_SUCCEEDED:&str="SELECT COALESCE((SELECT v.state='succeeded'
    FROM project_integrations candidate
    JOIN project_integrations checked ON checked.project_id=candidate.project_id
    JOIN project_validation_runs v ON v.integration=checked.sequence
    WHERE candidate.sequence=$1 AND v.commit_oid=$2
        AND v.state IN ('succeeded','failed','script_error')
    ORDER BY v.sequence DESC LIMIT 1),false)";

// A proposal without a validation must be executable too. Otherwise the
// scheduler waits forever for a success from a run it never queued.
pub(super) const CANDIDATE_NEEDS_VALIDATION:&str="SELECT COALESCE((SELECT v.state='interrupted'
    FROM project_integrations candidate
    JOIN project_integrations checked ON checked.project_id=candidate.project_id
    JOIN project_validation_runs v ON v.integration=checked.sequence
    WHERE candidate.sequence=$1 AND v.commit_oid=$2
    ORDER BY v.sequence DESC LIMIT 1),true)";

pub(super) fn succeeded(db: &Connection, integration: u64, commit: &str) -> Result<bool> {
    Ok(db.query_row(CANDIDATE_SUCCEEDED,params![integration,commit],|r|r.get(0))?)
}

pub(super) fn runs(db: &Connection, project: ProjectId) -> Result<Vec<wire::Run>> {
    runs_matching(db,project,None,true,None,None,None)
}

pub(super) fn runs_metadata(db: &Connection, project: ProjectId, through: Option<u64>) -> Result<Vec<wire::Run>> {
    runs_matching(db,project,None,false,through,None,None)
}

pub(super) fn integration_runs_metadata(db: &Connection, project: ProjectId, integration:u64) -> Result<Vec<wire::Run>> {
    runs_matching(db,project,None,false,None,None,Some(integration))
}

fn runs_matching(db: &Connection, project: ProjectId, run: Option<RequestId>, detail: bool, through: Option<u64>, before:Option<RequestId>, integration:Option<u64>) -> Result<Vec<wire::Run>> {
    let rows=db.prepare("SELECT v.id,v.integration,v.commit_oid,v.state,v.runner_id,v.started_ms,
        v.finished_ms,v.exit_code,CASE WHEN $3 THEN v.log_utf8 ELSE ''::bytea END,d.direct_id,v.repair_command,v.engineer_command,
        (i.status='integrated' OR EXISTS(SELECT 1 FROM project_validation_runs newer
            WHERE newer.integration=v.integration AND newer.sequence>v.sequence)),v.queued_ms
        FROM project_validation_runs v JOIN project_integrations i ON i.sequence=v.integration
        LEFT JOIN release_agents d ON d.project_id=i.project_id AND v.engineer_command IS NOT NULL
          WHERE i.project_id=$1 AND ($2::text IS NULL OR v.id=$2)
            AND ($4::numeric IS NULL OR v.state IN ('queued','running') OR COALESCE(v.finished_ms,v.started_ms)>$4)
             AND ($5::text IS NULL OR v.sequence<(SELECT sequence FROM project_validation_runs WHERE id=$5))
             AND ($6::bigint IS NULL OR v.integration=$6)
          ORDER BY v.sequence DESC LIMIT 32")?
          .query_map(params![project.to_string(),run.map(|id|id.to_string()),detail,through,before.map(|id|id.to_string()),integration],|r| {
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
                 "failed"|"script_error"=>"validation_failed",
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

pub(super) fn request_release_repair(db:&Transaction<'_>,project:ProjectId,release:RequestId) -> Result<()> {
    let product:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM project_releases
        WHERE id=$1 AND project_id=$2 AND status='failed' AND failure_kind='product')",
        params![release.to_string(),project.to_string()],|r|r.get(0))?;
    if !product {return Ok(());}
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
    handoffs_matching(db,project,include_releases,None)
}

pub(super) fn integration_handoffs(db:&Connection,project:ProjectId,integration:u64) -> Result<Vec<wire::Handoff>> {
    handoffs_matching(db,project,false,Some(integration))
}

fn handoffs_matching(db:&Connection,project:ProjectId,include_releases:bool,integration:Option<u64>) -> Result<Vec<wire::Handoff>> {
    use wire::HandoffReason::*;
    Ok(db.prepare("SELECT sequence,at_ms,reason,release_id,integration FROM project_handoffs
        WHERE project_id=$1 AND ($2 OR release_id IS NULL)
          AND ($3::bigint IS NULL OR integration=$3) ORDER BY sequence DESC LIMIT 64")?
        .query_map(params![project.to_string(),include_releases,integration],|r| {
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
         requested_ms=excluded.requested_ms,
         command_id=CASE WHEN project_engineer_requests.release_id IS NOT DISTINCT FROM excluded.release_id
             AND project_engineer_requests.validation_run IS NOT DISTINCT FROM excluded.validation_run
             THEN project_engineer_requests.command_id ELSE NULL END",
        params![project.to_string(),reason,validation.map(|id|id.to_string()),release.map(|id|id.to_string()),crate::unix_ms()])?;
    Ok(())
}

pub(super) fn excerpt(bytes:&[u8]) -> String {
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

    pub(crate) fn engineer_release_request(&self,project: ProjectId,definition: &releases::Definition,
        release_runner: RunnerId)
        -> Result<Option<releases::Start>> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        let id=db.query_row("SELECT c.id FROM release_agents a JOIN directs d ON d.id=a.direct_id
            JOIN commands c ON c.stream_id=d.stream_id OR EXISTS(
                SELECT 1 FROM factory_engineer_origins old JOIN commands previous ON previous.id=old.previous_command_id
                WHERE old.direct_id=d.id AND previous.stream_id=c.stream_id)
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
                eprintln!("Project {project}: release request {id} rejected: {error}");
                db.commit()?;
                return Ok(None);
            },
        };
        let result=Some(releases::Start {request_id:id.parse().map_err(|_|StoreError::Internal)?,
            script:definition.script.clone(),manifest_blob:definition.manifest_blob.clone(),
            runner:definition.manifest.runner_selection.then_some(
                if command.runner_id==super::factory_merger::actor() {release_runner} else {command.runner_id}),
            attributes:values});
        db.commit()?;
        Ok(result)
    }

    pub(crate) fn engineer_publication(&self, runner: RunnerId, project: ProjectId) -> Result<Option<CommandId>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        Ok(pending_engineer_publications(&db, project, Some(runner))?.into_iter().next())
    }

    pub(crate) fn engineer_publication_at_source(&self, runner: RunnerId, project: ProjectId,
        source: wire::PublicationSource) -> Result<Option<CommandId>> {
        let Some(id)=self.engineer_publication(runner,project)? else {return Ok(None);};
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let command=super::command_storage::load(&db,id)?;
        let matches=super::directs::logic::publication_source_matches(&command,&source);
        Ok(matches.then_some(id))
    }

    pub(crate) fn engineer_publication_error(&self, runner: RunnerId, project: ProjectId,
        input: wire::PublicationError) -> Result<()> {
        if input.error.trim().is_empty() || input.error.len()>32_768 {
            return Err(StoreError::Invalid("Invalid publication error"));
        }
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        // A delayed failed attempt cannot overwrite an acknowledged capture or
        // attach diagnostics to another Runner/project's command.
        let valid=db.query_row("SELECT EXISTS(SELECT 1 FROM release_agents a JOIN directs d ON d.id=a.direct_id
            JOIN commands c ON c.id=d.current_command_id OR EXISTS(
                SELECT 1 FROM factory_engineer_origins old WHERE old.direct_id=d.id AND old.previous_command_id=c.id)
            WHERE a.project_id=$1 AND c.id=$2 AND c.runner_id=$3 AND c.state='succeeded' AND c.kind='run_agent'
            AND NOT EXISTS(SELECT 1 FROM project_engineer_publications p WHERE p.command_id=c.id))",
            params![project.to_string(),input.command.to_string(),runner.to_string()],|r|r.get::<_,bool>(0))?;
        if valid {
            super::directs::record_queue_retry(&db,input.command,&input.error)?;
        }
        db.commit()?;
        Ok(())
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
        self.record_engineer_publication(runner,project,input,&repo)
    }

    fn record_engineer_publication(&self, runner: RunnerId, project: ProjectId, input: wire::Publish,
        repo: &Path) -> Result<()> {
        {
            let db=self.0.read().map_err(|_|StoreError::Internal)?;
            let captured:Option<String>=db.query_row("SELECT commit_oid FROM project_engineer_publications
                WHERE command_id=$1",[input.command.to_string()],|r|r.get(0)).optional()?;
            if let Some(oid)=captured {
                return if oid==input.oid {Ok(())} else {Err(StoreError::WorkConflict)};
            }
        }
        // Build replacement candidates outside the database writer lock.
        let pending={
            let db=self.0.read().map_err(|_|StoreError::Internal)?;
            db.query_row("SELECT sequence,resolution_oid FROM project_integrations
                WHERE project_id=$1 AND status='proposed' ORDER BY sequence LIMIT 1",
                [project.to_string()],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?))).optional()?
        };
        let replacement=if let Some((_,candidate))=&pending {
            super::project_sync::merge_tips(repo,candidate,std::slice::from_ref(&input.oid))?
        } else {None};
        if let Some(oid)=&replacement {super::project_sync::keep(repo,oid)?;}
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        let current:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM release_agents a JOIN directs d ON d.id=a.direct_id
             JOIN commands c ON c.id=d.current_command_id OR EXISTS(
                SELECT 1 FROM factory_engineer_origins old WHERE old.direct_id=d.id AND old.previous_command_id=c.id)
              WHERE a.project_id=$1 AND c.id=$2 AND c.runner_id=$3
                   AND c.state='succeeded' AND c.kind='run_agent')",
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
                if db.execute(&format!("UPDATE project_integrations SET {}
                    WHERE sequence=$1 AND status='proposed' AND resolution_oid=$2",
                    super::project_integrations::REPAIR_CONFLICT_SET),
                    params![sequence,candidate])?!=1 {return Err(StoreError::WorkConflict);}
                db.execute("UPDATE project_validation_runs SET engineer_command=$1,repair_command=$1
                    WHERE integration=$2 AND commit_oid=$3",
                    params![input.command.to_string(),sequence,candidate])?;
                record_handoff(&db,project,"script_conflict",None,Some(sequence))?;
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
        db.execute("DELETE FROM direct_queue_retries WHERE command_id=$1",[input.command.to_string()])?;
        super::directs::queue_changed(&db,input.command)?;
        db.commit()?;
        self.wake_scheduler();
        Ok(())
    }

    pub(crate) fn project_check_runs(&self, project: ProjectId, run: Option<RequestId>, before:Option<RequestId>) -> Result<Vec<wire::Run>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        super::relational::load_project(&db,project)?;
        runs_matching(&db,project,run,run.is_some(),None,before,None)
    }

    pub(crate) fn runner_project_check_runs(&self, runner: RunnerId, id: CommandId) -> Result<Vec<wire::Run>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let command=super::command_storage::load(&db,id)?;
        let owner=super::relational::load_stream(&db,command.stream_id)?;
        if !chat_validation_reader(runner,&command,&owner) { return Err(StoreError::WorkConflict); }
        runs(&db,owner.project_id)
    }

    pub(crate) fn claim_project_check(&self, runner: RunnerId, registration: RegistrationId) -> Result<Option<wire::Job>> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        if !super::runner_identities::accepts_intents(&db,runner)? { return Ok(None); }
        // Restart/disconnect retries get a new run identity. A delayed result
        // from the old attempt can never authorize the new attempt.
        let expired=db.prepare("UPDATE project_validation_runs SET state='interrupted',finished_ms=$1
            WHERE state='running' AND lease_until<$1 RETURNING integration,commit_oid")?
            .query_map([crate::unix_ms()],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (integration,commit) in expired {queue(&db,integration,&commit)?;}
        let row=db.query_row(CLAIM_CHECK,
            [],|r|Ok(wire::Job {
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
        let state=input.state().map_err(StoreError::Invalid)?;
        if input.log.len()>64*1024 {
            return Err(StoreError::Invalid("Invalid validation output"));
        }
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        // A terminal acknowledgement can be lost. Recognize an identical
        // replay without changing the result or executing the script again.
        if state!="running" {
            let duplicate:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM project_validation_runs
                WHERE id=$1 AND runner_id=$2 AND registration=$3 AND state=$8
                AND exit_code IS NOT DISTINCT FROM $4::integer AND octet_length(log_utf8)=$5
                AND substring(log_utf8 FROM $6::integer)=$7::bytea)",
                params![id.to_string(),runner.to_string(),registration.to_string(),input.exit_code,
                    input.offset.saturating_add(input.log.len() as u64),input.offset.saturating_add(1),input.log.as_bytes(),state],
                |r|r.get(0))?;
            if duplicate {return Ok(true);}
        }
        let row=db.query_row("SELECT v.integration,i.project_id,v.commit_oid,v.log_utf8
            FROM project_validation_runs v JOIN project_integrations i ON i.sequence=v.integration
            WHERE v.id=$1 AND v.runner_id=$2 AND v.registration=$3 AND v.state='running'
            AND v.lease_until>=$4 AND i.status='proposed' AND i.resolution_oid=v.commit_oid FOR UPDATE OF v",
            params![id.to_string(),runner.to_string(),registration.to_string(),crate::unix_ms()],
            |r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Vec<u8>>(3)?))).optional()?;
        let Some((integration,project,commit,mut log))=row else {return Ok(false);};
        if !append_output(&mut log,&input)? {
            db.execute("UPDATE project_validation_runs SET lease_until=$1 WHERE id=$2",
                params![crate::unix_ms()+LEASE,id.to_string()])?;
            db.commit()?;
            return Ok(true);
        }
        db.execute("UPDATE project_validation_runs SET state=$1,log_utf8=$2,exit_code=$3,
            finished_ms=$4,lease_until=$5 WHERE id=$6",
            params![state,log,input.exit_code,(state!="running").then(crate::unix_ms),crate::unix_ms()+LEASE,id.to_string()])?;
        if state=="interrupted" {queue(&db,integration,&commit)?;}
        let project:ProjectId=project.parse().map_err(|_|StoreError::Internal)?;
        super::intent_state::integration_transition(&db,project,integration)?;
        super::sync_targets::changed(&db,project)?;
        db.commit()?;
        self.wake_scheduler();
        Ok(true)
    }

    pub(super) fn integrator_maintenance_tick(&self) -> Result<()> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        super::agent_policy::retire_untriggered(&db)?;
        // Drop legacy proactive setup requests, including their retry source.
        // Keep repair requests tied to an actual validation or release failure.
        db.execute("DELETE FROM project_engineer_requests
            WHERE validation_run IS NULL AND release_id IS NULL",[])?;
        let rows=db.prepare("SELECT q.project_id,q.reason_utf8,q.release_id,cr.agent_summary_utf8 FROM project_engineer_requests q
            JOIN active_projects p ON p.id=q.project_id
            JOIN project_releases release ON release.id=q.release_id
            LEFT JOIN commands c ON c.id=q.command_id
            LEFT JOIN command_results cr ON cr.command_id=c.id AND cr.kind='agent'
            WHERE NOT p.paused AND q.validation_run IS NULL AND q.requested_ms<=$1
            AND q.command_id IS NULL AND release.status='failed' AND release.failure_kind='product'
            AND NOT EXISTS(SELECT 1 FROM project_integrations i WHERE i.project_id=q.project_id AND i.status<>'integrated')
            ORDER BY q.requested_ms LIMIT 16 FOR UPDATE OF q SKIP LOCKED")?
            .query_map([crate::unix_ms()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<Vec<u8>>>(1)?,
                r.get::<_,Option<String>>(2)?,r.get::<_,Option<Vec<u8>>>(3)?)))?.collect::<pg::Result<Vec<_>>>()?;
        for (project,reason,release,previous_failure) in rows {
            let id=project.parse().map_err(|_|StoreError::Internal)?;
            let Some(release_id)=release.as_ref().map(|id|id.parse::<RequestId>().map_err(|_|StoreError::Internal)).transpose()? else {continue;};
            let cause=super::agent_policy::Repair::Release(release_id);
            if !super::agent_policy::available(&db,cause)? {continue;}
            db.execute("UPDATE project_engineer_requests SET requested_ms=$2 WHERE project_id=$1",
                params![project,crate::unix_ms().saturating_add(30_000)])?;
            let head=match super::project_sync::confirmed_checkout_base(&db,id) {
                Ok(head)=>head,Err(StoreError::Invalid(_))=>continue,Err(error)=>return Err(error),
            };
            let reason=match release {
                Some(release_id)=>{
                    let (release,log,_)=super::catalog_storage::query_releases(&db,
                        "WHERE project_id=$1 AND id=$2",params![project,release_id])?
                        .pop().ok_or(StoreError::NotFound)?;
                    Some(format!("Release {} failed. Diagnose and repair technical script/tooling errors without \
                        weakening checks. Fix product defects as well if they caused the failure. Preserve the run history. \
                        Do not rerun release or repeat any external effects. \
                        Previous attributes: {}\nOutput:\n{}",release.id,serde_json::to_string(&release.attributes)?,excerpt(log.as_bytes())))
                },
                None=>reason.map(|bytes|String::from_utf8_lossy(&bytes).into_owned()),
            };
            let Some(mut reason)=reason else {continue;};
            if let Some(failure)=previous_failure {
                reason.push_str("\n\nThe previous automatic attempt failed. Resolve this concrete cause before retrying the original repair:\n");
                reason.push_str(&excerpt(&failure));
            }
            db.execute_batch("SAVEPOINT integrator_maintenance")?;
            let policy=factory_core::embedded_prompt!("merger/maintenance.md");
            match super::project_merger::enqueue(&db,id,format!("{PROJECT_MERGER_PREFIX}{head}\n\n{policy}\n\n{reason}")) {
                Ok(Some(command))=>{
                    super::agent_policy::claim(&db,cause,command.id)?;
                    db.execute("UPDATE project_engineer_requests SET command_id=$2 WHERE project_id=$1",
                        params![project,command.id.to_string()])?;
                },Ok(None)=>{},
                Err(StoreError::WorkConflict|StoreError::Invalid(_)|StoreError::RevisionConflict(_))=>{
                    db.execute_batch("ROLLBACK TO integrator_maintenance")?;
                },
                Err(error)=>return Err(error),
            }
            db.execute_batch("RELEASE integrator_maintenance")?;
        }
        db.commit()?;
        Ok(())
    }
}

pub(super) fn retry_failed_candidate(db:&Transaction<'_>,integration:u64,commit:&str)->Result<()> {
    db.execute("INSERT INTO project_validation_runs(id,integration,commit_oid,state,started_ms,queued_ms)
        SELECT $1,$2,$3,'queued',$4,$4 WHERE EXISTS(SELECT 1 FROM project_validation_runs v
            JOIN project_integrations checked ON checked.sequence=v.integration
            JOIN project_integrations candidate ON candidate.project_id=checked.project_id
            WHERE candidate.sequence=$2 AND v.commit_oid=$3 AND v.state IN ('failed','script_error'))
        ON CONFLICT(integration,commit_oid) WHERE state IN ('queued','running','succeeded') DO NOTHING",
        params![RequestId::new().to_string(),integration,commit,crate::unix_ms()])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stateless_runner_observations_do_not_schedule_proactive_maintenance() {
        let listener=include_str!("../releases.rs")
            .split("async fn dispatch_engineer_release").next().unwrap();
        assert!(!listener.contains("integrator_observe"));
        assert!(!listener.contains("project_merger::enqueue"));
        // include_str! preserves checkout line endings, including Windows CRLF.
        let source=include_str!("project_checks.rs").replace("\r\n","\n");
        let source=source.split("#[cfg(test)]").next().unwrap();
        assert!(!source.contains("fn integrator_observe"));
        assert!(!source.contains("SETUP_AUTOMATION"));
        assert!(source.contains("DELETE FROM project_engineer_requests\n            WHERE validation_run IS NULL AND release_id IS NULL"));
        assert!(source.contains("request_source(db,project,None,None,Some(release))"));
    }

    #[test]
    fn stateless_legacy_transport_errors_are_retried_without_relabeling_real_script_failures() {
        let log=b"\nValidation execution error: Runner validation lease could not be renewed; execution stopped\n";
        assert!(legacy_lease_interruption("script_error",Some(2),log));
        assert!(!legacy_lease_interruption("failed",Some(2),log));
        assert!(!legacy_lease_interruption("script_error",Some(1),log));
        assert!(!legacy_lease_interruption("script_error",Some(2),b"compiler failed\n"));
        let mut extended=log.to_vec();extended.extend_from_slice(b"project script failed\n");
        assert!(!legacy_lease_interruption("script_error",Some(2),&extended));
    }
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
    fn stateless_proposal_without_a_validation_is_schedulable_but_active_and_failed_runs_are_not_repeated() {
        assert!(validation_required(true,false,None),"a repaired candidate needs its first validation");
        assert!(validation_required(true,false,Some("interrupted")));
        for state in ["queued","running","succeeded","failed","script_error"] {
            assert!(!validation_required(true,false,Some(state)),"must not reschedule {state}");
        }
        assert!(CANDIDATE_NEEDS_VALIDATION.contains("checked.project_id=candidate.project_id"));
        assert!(CANDIDATE_NEEDS_VALIDATION.contains("candidate.sequence=$1 AND v.commit_oid=$2"));
        assert!(CANDIDATE_NEEDS_VALIDATION.contains("ORDER BY v.sequence DESC LIMIT 1),true)"));
        assert!(CANDIDATE_NEEDS_VALIDATION.contains("v.state='interrupted'"));
        assert!(!CANDIDATE_NEEDS_VALIDATION.contains("AND v.state"),
            "queued and running checks must participate in the latest-state selection");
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
