//! One logical Merger and one isolated workspace per project, on the internal
//! Factory runtime. The user can inspect jobs but cannot submit prompts.
use super::*;
use factory_protocol::project_sync as wire;

fn blocker_code(reason: &str) -> &'static str {
    if reason.contains("Modell") {"model_missing"}
    else if reason.contains("Worker") {"worker_missing"}
    else {"workspace_failed"}
}

pub(super) fn prepared(db: &Transaction<'_>, project: ProjectId) -> Result<Option<(Workstream,RunnerCommand)>> {
    let active: bool=db.query_row("SELECT EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
        JOIN command_agents a ON a.command_id=c.id WHERE s.project_id=$1 AND c.state IN ('pending','accepted') AND a.role=$2)
        OR EXISTS(SELECT 1 FROM project_integrations WHERE project_id=$1 AND processing_token IS NOT NULL)",
        params![project.to_string(),MERGER_ROLE],|r|r.get(0))?;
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

pub(super) fn enqueue(db: &Transaction<'_>, project: ProjectId, prompt: String) -> Result<Option<RunnerCommand>> {
    let previous=db.query_row("SELECT command_id FROM project_mergers WHERE project_id=$1",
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

fn view(db: &Transaction<'_>, project: ProjectId, blocker: Option<String>, query: &wire::MergerQuery) -> Result<wire::MergerView> {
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
    let integration_progress=if query.timeline {
        super::project_integrations::merger_progress(db,project,paused,blocker.as_deref())?
    } else {None};
    let mut view=wire::MergerView {root,preparing:preparing && blocker.is_none(),blocker,prompts,
        integration_progress,git_before:query.git_before,git_integration:query.git_integration,..Default::default()};
    if query.git_integration.is_some() {
        view.integration_progress=None;
        super::git_journal::page(db,project,query.git_before,query.timeline,&mut view)?;
        return Ok(view);
    }
    if query.timeline {
        view.validations=super::project_checks::runs(db,project)?;
        view.handoffs=super::project_checks::handoffs(db,project,false)?;
    }
    super::git_journal::page(db,project,query.git_before,query.timeline,&mut view)?;
    if query.timeline {
        let tasks=db.prepare("SELECT i.sequence,i.source,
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
            WHERE i.project_id=$1
            ORDER BY i.sequence")?
            .query_map([project.to_string()],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,
                r.get::<_,String>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,Option<String>>(5)?,
                r.get::<_,Option<String>>(6)?,r.get::<_,Option<String>>(7)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        // Same durable job relation as the Intent history; never timestamps or
        // the shared session root. Fetch ownership in bulk, including old repairs.
        let jobs=db.prepare("SELECT i.sequence,c.id FROM project_integrations i
            JOIN factory_merger_executions e ON e.project_id=i.project_id
            JOIN commands c ON c.id=e.command_id JOIN command_agents a ON a.command_id=c.id
            WHERE i.project_id=$1 AND a.role='merger'
                AND substring(a.prompt_utf8 from 1 for octet_length(convert_to($2::text||i.sequence::text||' ','UTF8')))
                    =convert_to($2::text||i.sequence::text||' ','UTF8') ORDER BY c.rowid")?
            .query_map(params![project.to_string(),PERSONAL_MERGER_PREFIX],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        let mut ownership=std::collections::BTreeMap::<u64,Vec<CommandId>>::new();
        for (integration,command) in jobs {
            ownership.entry(integration).or_default().push(command.parse().map_err(|_|StoreError::Internal)?);
        }
        for (integration,source,title,status,commit,branch,intent_key,source_name) in tasks {
            let progress=if status=="integrated" {
                Some(wire::MergerIntegrationProgress {integration,status:wire::IntegrationStatus::Integrated,
                    commit,validation_state:None,branch,target_confirmed:false,working:false,blocker:None,delivery_reason:None})
            } else {super::project_integrations::integration_progress(db,project,paused,None,Some(integration))?};
            if let Some(progress)=progress {
                let commands=ownership.remove(&integration).unwrap_or_default();
                view.tasks.push(wire::MergerTask {integration,source,title,intent_key,source_name,commands,progress});
            }
        }
    }
    Ok(view)
}

impl Store {
    pub(crate) fn open_project_merger(&self, project: ProjectId, query: wire::MergerQuery) -> Result<wire::MergerView> {
        if query.requests.len()>16 {return Err(StoreError::Invalid("Höchstens 16 offene Merger-Prompts gleichzeitig abfragen"));}
        if query.git_before.is_some_and(|before|before>i64::MAX as u64) {
            return Err(StoreError::Invalid("Ungültige Git-Seitengrenze"));
        }
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        let existing:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM project_mergers WHERE project_id=$1 AND command_id IS NOT NULL)",
            [project.to_string()],|r|r.get(0))?;
        let paused:bool=db.query_row("SELECT paused FROM active_projects WHERE id=$1",[project.to_string()],|r|r.get(0))?;
        let mut blocker=paused.then(||"paused".into());
        if !existing && !paused {
            db.execute_batch("SAVEPOINT open_project_merger")?;
            let result=(|| {
                prepared(&db,project)?;
                Ok::<_,StoreError>(())
            })();
            match result {
                Err(StoreError::Invalid(reason))=>{
                    db.execute_batch("ROLLBACK TO open_project_merger")?;
                    blocker=Some(blocker_code(reason).into());
                },
                Err(StoreError::WorkConflict|StoreError::RevisionConflict(_))=>{
                    db.execute_batch("ROLLBACK TO open_project_merger")?;
                    blocker=Some("busy".into());
                },
                Err(error)=>return Err(error),Ok(())=>{},
            }
            db.execute_batch("RELEASE open_project_merger")?;
        }
        let result=view(&db,project,blocker,&query)?;
        db.commit()?;
        self.wake_scheduler();
        Ok(result)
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
        if result.is_ok() {self.wake_scheduler();}
        result
    }

}
