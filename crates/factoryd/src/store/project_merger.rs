//! One logical Merger and one isolated workspace per project, on the internal
//! Factory runtime. User instructions are durable typed queue rows.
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
        if previous.state==CommandState::Failed && prompt.starts_with(PERSONAL_MERGER_PREFIX)
            && !personal_merger(&previous).is_some_and(|(sequence,_,_)|
                prompt.starts_with(&format!("{PERSONAL_MERGER_PREFIX}{sequence} "))) {
            return Err(StoreError::Invalid("Vorherigen Merger im Projekt-Merger-Tab fortsetzen; dessen Arbeitsstand bleibt geschützt"));
        }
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
    let queued=db.query_row("SELECT blocker FROM project_merger_prompts WHERE project_id=$1
        AND command_id IS NULL ORDER BY sequence LIMIT 1",[project.to_string()],|r|r.get::<_,Option<String>>(0)).optional()?.flatten();
    let paused:bool=db.query_row("SELECT paused FROM active_projects WHERE id=$1",[project.to_string()],|r|r.get(0))?;
    let execution_blocker=db.query_row("SELECT e.blocker FROM factory_merger_executions e
        JOIN project_mergers m ON e.command_id=COALESCE(m.command_id,m.prepare_id) WHERE m.project_id=$1",
        [project.to_string()],|r|r.get::<_,Option<String>>(0)).optional()?.flatten();
    let blocker=blocker.or_else(||paused.then(||"paused".into()))
        .or_else(||runner.filter(|id|id!=FACTORY_EXECUTOR_ID).map(|_|"legacy_takeover_required".into()))
        .or(execution_blocker)
        .or_else(||queued.filter(|code|code!="busy"))
        .or_else(||state.filter(|state|state=="failed").map(|_|"agent_failed".into()));
    let prompts=if requests.is_empty() {vec![]} else {
        db.prepare("SELECT q.request_id,q.command_id,COALESCE(a.continuation_root,c.id),c.state IN ('succeeded','failed')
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
        integration_progress,git_before:query.git_before,..Default::default()};
    if query.timeline {
        view.validations=super::project_checks::runs(db,project)?;
        view.handoffs=super::project_checks::handoffs(db,project,false)?;
    }
    super::git_journal::page(db,project,query.git_before,query.timeline,&mut view)?;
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

    pub(crate) fn prompt_project_merger(&self, project: ProjectId, input: wire::MergerPrompt) -> Result<wire::MergerView> {
        if input.prompt.len()>32_000 || input.prompt.trim().is_empty()
            || input.prompt.chars().any(|c|c.is_control() && !matches!(c,'\n'|'\r'|'\t')) {
            return Err(StoreError::Invalid("Merger-Prompt fehlt oder ist ungültig"));
        }
        let result=self.mutate(input.request_id,&format!("project.merger.prompt/{project}"),&input,|db| {
            super::relational::load_project(db,project)?;
            db.execute("INSERT INTO project_merger_prompts(project_id,request_id,prompt_utf8) VALUES($1,$2,$3)",
                params![project.to_string(),input.request_id.to_string(),input.prompt.as_bytes()])?;
            super::sync_targets::changed(db,project)?;
            Ok(())
        });
        result?;
        self.wake_scheduler();
        let mut connection=self.0.read().map_err(|_|StoreError::Internal)?;
        let db=connection.read_transaction()?;
        view(&db,project,None,&wire::MergerQuery {requests:vec![input.request_id],..Default::default()})
    }

    pub(crate) fn retry_project_merger_workspace(&self, project: ProjectId, request: RequestId) -> Result<()> {
        let result=self.mutate(request,&format!("project.merger.retry/{project}"),&request,|db| {
            if db.execute("UPDATE project_merger_prompts q SET delivery_retry=true
                FROM project_mergers m JOIN factory_merger_executions e ON e.command_id=m.command_id
                WHERE m.project_id=$1 AND q.project_id=m.project_id AND q.command_id IS NULL
                  AND q.delivery_attempted AND e.blocker='prompt_unconfirmed'",
                [project.to_string()])?>0 {return Ok(());}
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
            db.execute("UPDATE project_merger_prompts SET retry_after_ms=0,blocker=NULL
                WHERE project_id=$1 AND command_id IS NULL",[project.to_string()])?;
            Ok(())
        });
        if result.is_ok() {self.wake_scheduler();}
        result
    }

    pub(super) fn project_merger_prompts_tick(&self) -> Result<()> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        let rows=db.prepare("SELECT q.project_id,q.sequence FROM project_merger_prompts q
            JOIN active_projects p ON p.id=q.project_id WHERE q.command_id IS NULL AND NOT p.paused
            AND q.retry_after_ms<=$1
            AND (NOT EXISTS(SELECT 1 FROM project_integrations i WHERE i.project_id=q.project_id AND i.status<>'integrated')
                OR EXISTS(SELECT 1 FROM project_integrations i JOIN project_mergers m ON m.command_id=i.merger_command
                    JOIN commands c ON c.id=m.command_id
                    WHERE i.project_id=q.project_id AND i.status='conflict' AND c.state='failed'))
            AND NOT EXISTS(SELECT 1 FROM project_merger_prompts earlier WHERE earlier.project_id=q.project_id
                AND earlier.command_id IS NULL AND earlier.sequence<q.sequence)
            ORDER BY q.sequence LIMIT 16")?.query_map([super::super::unix_ms()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u64>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (project,sequence) in rows {
            let id=project.parse().map_err(|_|StoreError::Internal)?;
            db.execute("UPDATE project_merger_prompts SET retry_after_ms=$1 WHERE sequence=$2",
                params![super::super::unix_ms().saturating_add(10_000),sequence])?;
            let head=match project_sync::confirmed_checkout_base(&db,id) {
                Ok(head)=>head,
                Err(StoreError::Invalid(_))=>{
                    db.execute("UPDATE project_merger_prompts SET blocker='factory_state' WHERE sequence=$1",[sequence])?;
                    continue;
                },Err(e)=>return Err(e),
            };
            // Only load the one admitted prompt, never prompt bodies in a list.
            let prompt:Vec<u8>=db.query_row("SELECT prompt_utf8 FROM project_merger_prompts WHERE sequence=$1",
                [sequence],|r|r.get(0))?;
            let prompt=String::from_utf8(prompt).map_err(|_|StoreError::Internal)?;
            let unresolved=db.query_row("SELECT i.sequence,i.base_oid,i.oid FROM project_integrations i
                JOIN project_mergers m ON m.command_id=i.merger_command WHERE m.project_id=$1 AND i.status='conflict'
                ORDER BY i.sequence LIMIT 1",[&project],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).optional()?;
            let prefix=match &unresolved {
                Some((sequence,base,source))=>format!("{PERSONAL_MERGER_PREFIX}{sequence} {base} {source}"),
                None=>format!("{PROJECT_MERGER_PREFIX}{head}"),
            };
            db.execute_batch("SAVEPOINT merger_prompt")?;
            match enqueue(&db,id,format!("{prefix}\n\nMerge Factory base {head} into this isolated worktree if needed. \
                Do not push or change main. Follow the user's instruction below; inspect changes, run appropriate \
                checks and finish with clean committed changes. Factory integrates your result automatically.\n\n{prompt}")) {
                Ok(Some(mut command))=>{
                    command.agent_spec.as_mut().ok_or(StoreError::Internal)?.user_prompt=Some(prompt.clone());
                    work::save_command(&db,&command,"pending")?;
                    db.execute("UPDATE project_merger_prompts SET command_id=$1,blocker=NULL WHERE sequence=$2",
                        params![command.id.to_string(),sequence])?;
                    if let Some((sequence,_,_))=unresolved {
                        db.execute("UPDATE project_integrations SET merger_command=$1 WHERE sequence=$2",
                            params![command.id.to_string(),sequence])?;
                    }
                },
                Ok(None)=>{
                    db.execute("UPDATE project_merger_prompts SET blocker='busy' WHERE sequence=$1",[sequence])?;
                },
                Err(error @ (StoreError::Invalid(_)|StoreError::WorkConflict|StoreError::RevisionConflict(_)))=>{
                    db.execute_batch("ROLLBACK TO merger_prompt")?;
                    let blocker=match error {
                        StoreError::Invalid(reason)=>blocker_code(reason),
                        _=>"busy",
                    };
                    db.execute("UPDATE project_merger_prompts SET blocker=$1 WHERE sequence=$2",params![blocker,sequence])?;
                },
                Err(error)=>return Err(error),
            }
            db.execute_batch("RELEASE merger_prompt")?;
        }
        db.commit()?;
        Ok(())
    }
}
