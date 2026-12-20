//! One logical Merger and one isolated workspace per project, on the internal
//! Factory runtime. The user can inspect jobs but cannot submit prompts.
use super::*;
use factory_protocol::project_sync as wire;

pub(super) fn require_idle_cleanup(db: &Transaction<'_>, project: ProjectId) -> Result<()> {
    // Serialize retirement of the current pointer with enqueue's continuation.
    db.query_row("SELECT project_id FROM project_mergers WHERE project_id=$1 FOR UPDATE",
        [project.to_string()], |r|r.get::<_,String>(0)).optional()?;
    let active: bool = db.query_row("SELECT EXISTS(
        SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
        LEFT JOIN command_agents a ON a.command_id=c.id
        WHERE s.project_id=$1 AND c.state IN ('pending','accepted')
          AND (a.role='merger' OR c.id IN (SELECT prepare_id FROM project_mergers WHERE project_id=$1)))
        OR EXISTS(SELECT 1 FROM project_integrations WHERE project_id=$1 AND status<>'integrated')",
        [project.to_string()], |r|r.get(0))?;
    let checking = super::project_checks::runs(db, project)?.iter()
        .any(|run| matches!(run.state.as_str(), "queued" | "running"));
    if active || checking {
        return Err(StoreError::Invalid("Integrator-Verlauf kann erst nach Abschluss der laufenden Integration und Prüfungen geleert werden."));
    }
    Ok(())
}

pub(super) fn clear_timeline(db: &Transaction<'_>, project: ProjectId) -> Result<()> {
    db.execute("INSERT INTO project_integrator_timeline_cleanup
        (project_id,through_ms,through_integration,through_git)
        SELECT $1,$2,
            COALESCE((SELECT MAX(sequence) FROM project_integrations WHERE project_id=$1),0),
            COALESCE((SELECT MAX(sequence) FROM project_merger_git_operations WHERE project_id=$1),0)
        ON CONFLICT(project_id) DO UPDATE SET through_ms=EXCLUDED.through_ms,
            through_integration=EXCLUDED.through_integration,through_git=EXCLUDED.through_git",
        params![project.to_string(),crate::unix_ms()])?;
    Ok(())
}

fn trim_timeline(view: &mut wire::MergerView, through_ms: u64, through_integration: u64) {
    view.tasks.retain(|task| task.integration > through_integration);
    if view.integration_progress.as_ref().is_some_and(|p|
        p.integration <= through_integration && p.status == wire::IntegrationStatus::Integrated) {
        view.integration_progress = None;
    }
    view.validations.retain(|run| matches!(run.state.as_str(), "queued" | "running")
        || run.finished_ms.unwrap_or(run.started_ms) > through_ms);
    view.handoffs.retain(|handoff| handoff.at_ms > through_ms);
}

#[test]
fn stateless_integrator_cleanup_clears_projection_without_changing_intent_logs() {
    use factory_protocol::project_checks::{Run,Handoff,HandoffReason};
    let project = ProjectId::new();
    let run = Run { id: RequestId::new(), integration: 7, project, commit: "a".repeat(40),
        state: "passed".into(), runner: None, started_ms: 10, queued_ms: None,
        finished_ms: Some(20), exit_code: Some(0), log: "retained Intent log".into(),
        engineer: None, next_action: String::new() };
    let progress = wire::MergerIntegrationProgress { integration: 7, status: wire::IntegrationStatus::Integrated,
        commit: None, validation_state: None, branch: None, target_confirmed: true,
        working: false, blocker: None, delivery_reason: None };
    let task = wire::MergerTask { integration: 7, source: "personal/runner".into(), title: None,
        intent_key: None, source_name: None, commands: vec![], progress: progress.clone() };
    let mut view = wire::MergerView { tasks: vec![task], validations: vec![run.clone()],
        handoffs: vec![Handoff { sequence: 1, at_ms: 20, reason: HandoffReason::ValidationRetry,
            release: None, integration: Some(7) }], integration_progress: Some(progress), ..Default::default() };
    trim_timeline(&mut view, 20, 7);
    assert!(view.tasks.is_empty() && view.validations.is_empty() && view.handoffs.is_empty());
    assert!(view.integration_progress.is_none());
    assert_eq!(run.log, "retained Intent log");
    for state in ["queued", "running", "passed"] {
        view.validations.push(Run { state: state.into(), finished_ms: Some(21), ..run.clone() });
    }
    trim_timeline(&mut view, 20, 7);
    assert_eq!(view.validations.len(), 3);
    trim_timeline(&mut view, 30, 7);
    assert_eq!(view.validations.iter().map(|r|r.state.as_str()).collect::<Vec<_>>(), ["queued", "running"]);
}

const MERGER_WORKTREE_BUSY: &str = "SELECT EXISTS(SELECT 1 FROM project_mergers m
    JOIN commands c ON c.id=m.command_id
    WHERE m.project_id=$1 AND c.state IN ('pending','accepted'))";

#[test]
fn stateless_merger_serializes_only_its_shared_worktree() {
    assert!(MERGER_WORKTREE_BUSY.contains("c.id=m.command_id"));
    for unrelated in ["command_agents", "role", "streams", "processing_token"] {
        assert!(!MERGER_WORKTREE_BUSY.contains(unrelated), "{unrelated}");
    }
}

pub(super) fn prepared(db: &Transaction<'_>, project: ProjectId) -> Result<Option<(Workstream,RunnerCommand)>> {
    // Only the command using this shared agent worktree can occupy it.
    // Snapshot uploads and bare-repository merges have independent storage.
    let active: bool=db.query_row(MERGER_WORKTREE_BUSY,
        [project.to_string()],|r|r.get(0))?;
    if active {return Ok(None);}
    if let Some((stream,prepare))=db.query_row("SELECT stream_id,prepare_id FROM project_mergers WHERE project_id=$1",
        [project.to_string()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()? {
        let owner=work::stream(db,stream.parse().map_err(|_|StoreError::Internal)?)?;
        let prepare=command_storage::load(db,prepare.parse().map_err(|_|StoreError::Internal)?)?;
        if owner.runner_id!=super::factory_merger::actor() {
            return Err(StoreError::Invalid("Bestehenden Merger-Arbeitsstand vor der Factory-Übernahme prüfen"));
        }
        if matches!(prepare.state,CommandState::Pending|CommandState::Accepted) {return Ok(None);}
        if prepare.state==CommandState::Succeeded {
            return Ok(Some((owner,prepare)));
        }
        return Err(StoreError::Invalid("Merger-Arbeitsbereich fehlgeschlagen; Factory-Log prüfen und Vorbereitung erneut starten"));
    }
    super::factory_merger::schedule_prepare(db,project)?;
    Ok(None)
}

pub(super) fn enqueue_integration(db: &Transaction<'_>, project: ProjectId, integration: u64, prompt: String) -> Result<Option<RunnerCommand>> {
    let command=enqueue(db,project,prompt)?;
    if let Some(command)=&command {
        if db.execute("INSERT INTO integration_merger_commands(integration,command_id)
            SELECT sequence,$3 FROM project_integrations WHERE project_id=$1 AND sequence=$2",
            params![project.to_string(),integration,command.id.to_string()])?!=1 {
            return Err(StoreError::WorkConflict);
        }
    }
    Ok(command)
}

pub(super) fn enqueue(db: &Transaction<'_>, project: ProjectId, prompt: String) -> Result<Option<RunnerCommand>> {
    let previous=db.query_row("SELECT command_id FROM project_mergers WHERE project_id=$1 FOR UPDATE",
        [project.to_string()],|r|r.get::<_,Option<String>>(0)).optional()?.flatten();
    let mut model_override = None;
    if let Some(previous)=previous {
        let previous=command_storage::load(db,previous.parse().map_err(|_|StoreError::Internal)?)?;
        model_override = super::session_options::model(db, previous.session_root())?;
    }
    let Some((owner,prepare))=prepared(db,project)? else {return Ok(None);};
    let model=match model_override.map_or_else(|| models::role_selection(db,project,MERGER_ROLE), |model| Ok(Some(model))) {
        Err(StoreError::Invalid(_))=>return Err(StoreError::Invalid("Merger-Modellzugang ist nicht bereit; Default-Modelle und Provider prüfen")),
        other=>other?,
    }
        .ok_or(StoreError::Invalid("Merger-Modell fehlt; unter Default-Modelle konfigurieren"))?;
    match models::require_available(db,&model) {
        Err(StoreError::Invalid(_))=>return Err(StoreError::Invalid("Merger-Modellzugang ist nicht bereit; Default-Modelle und Provider prüfen")),
        Err(error)=>return Err(error),Ok(())=>{},
    }
    let command=Store::enqueue_personal_merger(db,&owner,&EnqueueCommand {request_id:RequestId::new(),
        expected_revision:owner.revision,kind:CommandKind::RunAgent,prompt:Some(prompt)},&model,&prepare)?;
    db.execute("UPDATE project_mergers SET command_id=$1 WHERE project_id=$2",
        params![command.id.to_string(),project.to_string()])?;
    super::factory_merger::track(db,project,command.id)?;
    Ok(Some(command))
}

pub(super) fn integration_view(db:&Transaction<'_>,project:ProjectId,integration:u64) -> Result<wire::MergerView> {
    view(db,project,None,&wire::MergerQuery {timeline:true,..Default::default()},Some(integration))
}

fn view(db: &Transaction<'_>, project: ProjectId, blocker: Option<String>, query: &wire::MergerQuery, integration:Option<u64>) -> Result<wire::MergerView> {
    let requests=&query.requests;
    let row=db.query_row("SELECT COALESCE(a.continuation_root,c.id),p.state IN ('pending','accepted'),c.runner_id,c.state
        FROM project_mergers m JOIN commands p ON p.id=m.prepare_id
        LEFT JOIN commands c ON c.id=m.command_id LEFT JOIN command_agents a ON a.command_id=c.id
        WHERE m.project_id=$1",[project.to_string()],
        |r|Ok((r.get::<_,Option<String>>(0)?,r.get::<_,bool>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,Option<String>>(3)?)))
        .optional()?.unwrap_or_default();
    let (root,preparing,runner,state)=row;
    let root=root.map(|id|id.parse().map_err(|_|StoreError::Internal)).transpose()?;
    let paused:bool=db.query_row("SELECT paused FROM active_projects WHERE id=$1",[project.to_string()],|r|r.get(0))?;
    let execution_blocker=db.query_row("SELECT e.blocker FROM factory_merger_executions e
        JOIN project_mergers m ON e.command_id=COALESCE(m.command_id,m.prepare_id) WHERE m.project_id=$1",
        [project.to_string()],|r|r.get::<_,Option<String>>(0)).optional()?.flatten();
    let blocker=blocker.or_else(||paused.then(||"paused".into()))
        .or_else(||runner.filter(|id|id!=FACTORY_EXECUTOR_ID).map(|_|"legacy_takeover_required".into()))
        .or(execution_blocker)
        .or_else(||state.filter(|state|state=="failed").map(|_|"agent_failed".into()));
    let prompts=if requests.is_empty() {vec![]} else {
        db.prepare("SELECT q.request_id,q.command_id,COALESCE(a.continuation_root,c.id),
            COALESCE(c.state IN ('succeeded','failed'),q.blocker='direct_prompts_disabled')
            FROM project_merger_prompts q LEFT JOIN commands c ON c.id=q.command_id
            LEFT JOIN command_agents a ON a.command_id=c.id
            WHERE q.project_id=$1 AND q.request_id=ANY($2::text[]) ORDER BY q.sequence LIMIT 16")?
            .query_map(params![project.to_string(),requests.iter().map(ToString::to_string).collect::<Vec<_>>()],|r|Ok(wire::MergerPromptAssignment {
                request:r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                command:r.get::<_,Option<String>>(1)?.map(|s|s.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
                root:r.get::<_,Option<String>>(2)?.map(|s|s.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
                finished:r.get::<_,Option<bool>>(3)?.unwrap_or(false),
            }))?.collect::<pg::Result<Vec<_>>>()?
    };
    let integration_progress=if query.timeline && integration.is_none() {
        super::project_integrations::merger_progress(db,project,paused,blocker.as_deref())?
    } else {None};
    let mut view=wire::MergerView {root,preparing:preparing && blocker.is_none(),blocker,prompts,
        integration_progress,tasks_before:query.tasks_before,git_before:query.git_before,git_integration:query.git_integration,..Default::default()};
    let cleanup = if integration.is_some() {None} else {db.query_row(
        "SELECT through_ms,through_integration FROM project_integrator_timeline_cleanup WHERE project_id=$1",
        [project.to_string()], |r|Ok((r.get::<_,u64>(0)?,r.get::<_,u64>(1)?))).optional()?};
    view.cleared_through_ms = cleanup.map(|(ms,_)|ms);
    if query.git_integration.is_some() {
        view.integration_progress=None;
        super::git_journal::page(db,project,query.git_before,query.timeline,&mut view)?;
        return Ok(view);
    }
    if query.timeline {
        if let Some(id)=integration {
            view.preparing=false;
            view.blocker=None;
            view.validations=super::project_checks::integration_runs_metadata(db,project,id)?;
            view.handoffs=super::project_checks::integration_handoffs(db,project,id)?;
        } else {
            view.validations=super::project_checks::runs_metadata(db,project,cleanup.map(|(ms,_)|ms))?;
            view.handoffs=super::project_checks::handoffs(db,project,false)?;
        }
    }
    view.git_integration=integration;
    super::git_journal::page(db,project,query.git_before,query.timeline,&mut view)?;
    view.git_integration=None;
    if query.timeline {
        let mut tasks=db.prepare("SELECT i.sequence,i.source,
                ticket.title,i.status,i.result_oid,p.base_branch,COALESCE(NULLIF(ticket.key,''),origin.intent_key),
                COALESCE(r.name,d.name)
            FROM project_integrations i JOIN projects p ON p.id=i.project_id
            LEFT JOIN commands origin ON origin.id=i.command_id
            LEFT JOIN LATERAL (
                SELECT COALESCE(t.intent_title,t.title) AS title,t.key FROM tickets t
                 JOIN commands c ON c.id=t.execution_command
                 LEFT JOIN command_agents a ON a.command_id=c.id
                 LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent
                 WHERE t.project_id=i.project_id
                   AND i.command_id IN (c.id,a.merge_source,parent.merge_source,a.approved_publication_source)
                  ORDER BY t.created_ms LIMIT 1) ticket ON true
            LEFT JOIN runner_identities r ON i.source='personal/'||r.id
            LEFT JOIN project_local_targets d ON d.project_id=i.project_id AND i.source='desktop/'||d.desktop_id
            WHERE i.project_id=$1 AND i.sequence>$2
                AND ($3::bigint IS NULL OR i.sequence<$3)
                AND ($4::bigint IS NULL OR i.sequence=$4)
            ORDER BY i.sequence DESC LIMIT 33")?
            .query_map(params![project.to_string(),cleanup.map(|(_,sequence)|sequence).unwrap_or(0),query.tasks_before,integration],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,
                r.get::<_,String>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,Option<String>>(5)?,
                r.get::<_,Option<String>>(6)?,r.get::<_,Option<String>>(7)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        if tasks.len()>32 {tasks.pop();view.tasks_next_before=tasks.last().map(|task|task.0);}
        // Same durable job relation as the Intent history; never timestamps or
        // the shared session root. Fetch ownership in bulk, including old repairs.
        let jobs=db.prepare("SELECT own.integration,c.id FROM integration_merger_commands own
            JOIN commands c ON c.id=own.command_id
            WHERE own.integration=ANY($1::text[]::bigint[]) ORDER BY c.rowid")?
            .query_map([tasks.iter().map(|task|task.0.to_string()).collect::<Vec<_>>()],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        let mut ownership=std::collections::BTreeMap::<u64,Vec<CommandId>>::new();
        for (integration,command) in jobs {
            ownership.entry(integration).or_default().push(command.parse().map_err(|_|StoreError::Internal)?);
        }
        let mut progress_by_id=super::project_integrations::progress_for_integrations(db,project,paused,
            &tasks.iter().filter(|task|task.3!="integrated").map(|task|task.0).collect::<Vec<_>>())?;
        for (integration,source,title,status,commit,branch,intent_key,source_name) in tasks {
            let progress=if status=="integrated" {
                Some(wire::MergerIntegrationProgress {integration,status:wire::IntegrationStatus::Integrated,
                    commit,validation_state:None,branch,target_confirmed:false,working:false,blocker:None,delivery_reason:None})
            } else {progress_by_id.remove(&integration)};
            if let Some(progress)=progress {
                let commands=ownership.remove(&integration).unwrap_or_default();
                view.tasks.push(wire::MergerTask {integration,source,title,intent_key,source_name,commands,progress});
            }
        }
    }
    if query.timeline {
        if let Some((ms,integration)) = cleanup {
            trim_timeline(&mut view, ms, integration);
        }
    }
    Ok(view)
}

impl Store {
    pub(crate) fn open_project_merger(&self, project: ProjectId, query: wire::MergerQuery) -> Result<wire::MergerView> {
        if query.requests.len()>16 {return Err(StoreError::Invalid("Höchstens 16 offene Merger-Prompts gleichzeitig abfragen"));}
        if query.git_before.is_some_and(|before|before>i64::MAX as u64)
            || query.tasks_before.is_some_and(|before|before>i64::MAX as u64) {
            return Err(StoreError::Invalid("Ungültige Git-Seitengrenze"));
        }
        let mut connection=self.0.read().map_err(|_|StoreError::Internal)?;
        let db=connection.read_transaction()?;
        let result=view(&db,project,None,&query,None)?;
        db.commit()?;
        Ok(result)
    }

    /// Idempotent automatic initialization. Polling is never its trigger.
    pub fn prepare_project_merger_step(&self, id: ProjectId) -> Result<()> {
        let project = {
            let db=self.0.read().map_err(|_|StoreError::Internal)?;
            db.query_row("SELECT p.id FROM active_projects p JOIN project_sync s ON s.project_id=p.id
                WHERE p.id=$1 AND NOT p.paused AND p.repository='factory:managed' AND s.head IS NOT NULL
                AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=p.id)
                AND NOT EXISTS(SELECT 1 FROM project_mergers m WHERE m.project_id=p.id)
                ORDER BY p.id LIMIT 1",[id.to_string()],|r|r.get::<_,String>(0)).optional()?
        };
        let Some(project)=project else {return Ok(());};
        let project: ProjectId=project.parse().map_err(|_|StoreError::Internal)?;
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        let exists:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM project_mergers WHERE project_id=$1)",
            [project.to_string()],|r|r.get(0))?;
        let paused:bool=db.query_row("SELECT paused FROM active_projects WHERE id=$1",
            [project.to_string()],|r|r.get(0))?;
        if exists || paused {return Ok(());}
        prepared(&db,project)?;
        db.commit()?;
        self.wake_scheduler();
        Ok(())
    }

    pub(crate) fn prompt_project_merger(&self, _project: ProjectId, _input: wire::MergerPrompt) -> Result<wire::MergerView> {
        Err(StoreError::Invalid("Factory agents do not accept direct prompts"))
    }

    pub(crate) fn retry_project_merger_workspace(&self, project: ProjectId, request: RequestId) -> Result<()> {
        let result=self.mutate(request,&format!("project.merger.retry/{project}"),&request,|db| {
            if db.execute("UPDATE factory_merger_executions e SET prompt_attempted=false,blocker=NULL,retry_after_ms=0
                FROM project_mergers m JOIN commands c ON c.id=m.command_id
                WHERE m.project_id=$1 AND e.command_id=c.id AND c.state='accepted'
                  AND e.blocker='prompt_unconfirmed' AND NOT e.prompt_admitted",
                [project.to_string()])?>0 {return Ok(());}
            if db.execute("UPDATE factory_merger_executions e SET blocker=NULL,retry_after_ms=0
                FROM project_mergers m JOIN commands p ON p.id=m.prepare_id
                WHERE m.project_id=$1 AND e.command_id=p.id AND p.state='accepted'
                  AND e.blocker='workspace_failed'",[project.to_string()])?>0 {return Ok(());}
            let failed:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM project_mergers m JOIN commands p ON p.id=m.prepare_id
                WHERE m.project_id=$1 AND p.state='failed' AND NOT EXISTS(SELECT 1 FROM commands c
                    WHERE c.stream_id=m.stream_id AND c.state IN ('pending','accepted')))",
                [project.to_string()],|r|r.get(0))?;
            if !failed {return Err(StoreError::WorkConflict);}
            // Retain every old stream, command, archive and filesystem path.
            db.execute("DELETE FROM project_mergers WHERE project_id=$1",[project.to_string()])?;
            Ok(())
        });
        if result.is_ok() {
            self.0.work_wakeups.sync.enqueue([project]);
            self.wake_scheduler();
        }
        result
    }

}
