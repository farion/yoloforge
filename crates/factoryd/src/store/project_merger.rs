//! One logical Merger and one isolated workspace per project, on the internal
//! Factory runtime. The user can inspect jobs but cannot submit prompts.
use super::*;
use factory_protocol::project_sync as wire;

pub(super) fn require_idle_cleanup(db: &Transaction<'_>, project: ProjectId) -> Result<()> {
    // Serialize retirement of the current pointer with enqueue's continuation.
    db.query_row(
        "SELECT project_id FROM project_mergers WHERE project_id=$1 FOR UPDATE",
        [project.to_string()],
        |r| r.get::<_, String>(0),
    )
    .optional()?;
    let active: bool = db.query_row("SELECT EXISTS(
        SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
        LEFT JOIN command_agents a ON a.command_id=c.id
        WHERE s.project_id=$1 AND c.state IN ('pending','accepted')
          AND (a.role='merger' OR c.id IN (SELECT prepare_id FROM project_mergers WHERE project_id=$1)))
        OR EXISTS(SELECT 1 FROM project_integrations WHERE project_id=$1 AND status<>'integrated')",
        [project.to_string()], |r|r.get(0))?;
    let checking = super::project_checks::runs(db, project)?
        .iter()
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
    view.tasks
        .retain(|task| task.integration > through_integration);
    if view.integration_progress.as_ref().is_some_and(|p| {
        p.integration <= through_integration && p.status == wire::IntegrationStatus::Integrated
    }) {
        view.integration_progress = None;
    }
    view.validations.retain(|run| {
        matches!(run.state.as_str(), "queued" | "running")
            || run.finished_ms.unwrap_or(run.started_ms) > through_ms
    });
    view.handoffs.retain(|handoff| handoff.at_ms > through_ms);
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/project_merger/support/stateless_integrator_cleanup_clears_projection_without_changing_intent_logs.rs"));

pub(super) const MERGER_WORKTREE_BUSY: &str = "SELECT EXISTS(SELECT 1 FROM project_mergers m
    JOIN commands c ON c.id=m.command_id
    WHERE m.project_id=$1 AND c.state IN ('pending','accepted'))";

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/project_merger/support/stateless_merger_serializes_only_its_shared_worktree.rs"));

pub(super) fn prepared(
    db: &Transaction<'_>,
    project: ProjectId,
) -> Result<Option<(Workstream, RunnerCommand)>> {
    // Only the command using this shared agent worktree can occupy it.
    // Snapshot uploads and bare-repository merges have independent storage.
    let active: bool = db.query_row(MERGER_WORKTREE_BUSY, [project.to_string()], |r| r.get(0))?;
    if active {
        return Ok(None);
    }
    if let Some((stream, prepare)) = db
        .query_row(
            "SELECT stream_id,prepare_id FROM project_mergers WHERE project_id=$1",
            [project.to_string()],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?
    {
        let owner = work::stream(db, stream.parse().map_err(|_| StoreError::Internal)?)?;
        let prepare =
            command_storage::load(db, prepare.parse().map_err(|_| StoreError::Internal)?)?;
        if owner.runner_id != super::factory_merger::actor() {
            return Err(StoreError::Invalid(
                "Bestehenden Merger-Arbeitsstand vor der Factory-Übernahme prüfen",
            ));
        }
        if matches!(
            prepare.state,
            CommandState::Pending | CommandState::Accepted
        ) {
            return Ok(None);
        }
        if prepare.state == CommandState::Succeeded {
            return Ok(Some((owner, prepare)));
        }
        return Err(StoreError::Invalid("Merger-Arbeitsbereich fehlgeschlagen; Factory-Log prüfen und Vorbereitung erneut starten"));
    }
    // Provisioning belongs to project sync, never to a conflict or repair.
    db.sync_project_on_commit(project);
    Ok(None)
}

pub(super) fn enqueue_integration(
    db: &Transaction<'_>,
    project: ProjectId,
    integration: u64,
    prompt: String,
) -> Result<Option<RunnerCommand>> {
    let command = enqueue(db, project, prompt)?;
    if let Some(command) = &command {
        if db.execute(
            "INSERT INTO integration_merger_commands(integration,command_id)
            SELECT sequence,$3 FROM project_integrations WHERE project_id=$1 AND sequence=$2",
            params![project.to_string(), integration, command.id.to_string()],
        )? != 1
        {
            return Err(StoreError::WorkConflict);
        }
    }
    Ok(command)
}

pub(super) fn enqueue(
    db: &Transaction<'_>,
    project: ProjectId,
    prompt: String,
) -> Result<Option<RunnerCommand>> {
    let previous = db
        .query_row(
            "SELECT command_id FROM project_mergers WHERE project_id=$1 FOR UPDATE",
            [project.to_string()],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten();
    let mut model_override = None;
    if let Some(previous) = previous {
        let previous =
            command_storage::load(db, previous.parse().map_err(|_| StoreError::Internal)?)?;
        model_override = super::session_options::model(db, previous.session_root())?;
    }
    let Some((owner, prepare)) = prepared(db, project)? else {
        return Ok(None);
    };
    let model = match model_override.map_or_else(
        || models::role_selection(db, project, MERGER_ROLE),
        |model| Ok(Some(model)),
    ) {
        Err(StoreError::Invalid(_)) => {
            return Err(StoreError::Invalid(
                "Merger-Modellzugang ist nicht bereit; Default-Modelle und Provider prüfen",
            ))
        }
        other => other?,
    }
    .ok_or(StoreError::Invalid(
        "Merger-Modell fehlt; unter Default-Modelle konfigurieren",
    ))?;
    match models::require_available(db, &model) {
        Err(StoreError::Invalid(_)) => {
            return Err(StoreError::Invalid(
                "Merger-Modellzugang ist nicht bereit; Default-Modelle und Provider prüfen",
            ))
        }
        Err(error) => return Err(error),
        Ok(()) => {}
    }
    let policy = factory_core::embedded_prompt!("merger/factory-git.md");
    let prompt = format!("{prompt}\n\n{policy}");
    let command = Store::enqueue_personal_merger(
        db,
        &owner,
        &EnqueueCommand {
            request_id: RequestId::new(),
            expected_revision: owner.revision,
            kind: CommandKind::RunAgent,
            prompt: Some(prompt),
        },
        &model,
        &prepare,
    )?;
    db.execute(
        "UPDATE project_mergers SET command_id=$1 WHERE project_id=$2",
        params![command.id.to_string(), project.to_string()],
    )?;
    super::factory_merger::track(db, project, command.id)?;
    Ok(Some(command))
}

pub(super) fn integration_views(
    db: &Transaction<'_>,
    project: ProjectId,
    ids: &[String],
    paused: bool,
) -> Result<std::collections::BTreeMap<u64, wire::MergerView>> {
    // Historical timelines belong to their own repair, not to whichever
    // command currently occupies the project's shared working directory.
    let mut views = std::collections::BTreeMap::new();
    timeline_tasks(db, project, paused, Some(ids), 0, None, |task, root| {
        views.insert(
            task.integration,
            wire::MergerView {
                root,
                tasks: vec![task],
                ..Default::default()
            },
        );
    })?;
    super::git_journal::integration_pages(db, project, ids, &mut views)?;
    Ok(views)
}

fn view(
    db: &Transaction<'_>,
    project: ProjectId,
    paused: bool,
    query: &wire::MergerQuery,
) -> Result<wire::MergerView> {
    let requests = &query.requests;
    let (root, preparing, runner, state, execution_blocker) = {
        db.query_row("SELECT COALESCE(a.continuation_root,c.id),p.state IN ('pending','accepted'),c.runner_id,c.state,e.blocker
            FROM project_mergers m JOIN commands p ON p.id=m.prepare_id
            LEFT JOIN commands c ON c.id=m.command_id LEFT JOIN command_agents a ON a.command_id=c.id
            LEFT JOIN factory_merger_executions e ON e.command_id=COALESCE(m.command_id,m.prepare_id)
            WHERE m.project_id=$1",[project.to_string()],
            |r|Ok((r.get::<_,Option<String>>(0)?,r.get::<_,bool>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,Option<String>>(3)?,r.get(4)?)))
            .optional()?.unwrap_or_default()
    };
    let root = root
        .map(|id| id.parse().map_err(|_| StoreError::Internal))
        .transpose()?;
    let blocker = paused
        .then(|| "paused".into())
        .or_else(|| {
            runner
                .filter(|id| id != FACTORY_EXECUTOR_ID)
                .map(|_| "legacy_takeover_required".into())
        })
        .or(execution_blocker)
        .or_else(|| {
            state
                .filter(|state| state == "failed")
                .map(|_| "agent_failed".into())
        });
    let prompts = if requests.is_empty() {
        vec![]
    } else {
        db.prepare(
            "SELECT q.request_id,q.command_id,COALESCE(a.continuation_root,c.id),
            COALESCE(c.state IN ('succeeded','failed'),q.blocker='direct_prompts_disabled')
            FROM project_merger_prompts q LEFT JOIN commands c ON c.id=q.command_id
            LEFT JOIN command_agents a ON a.command_id=c.id
            WHERE q.project_id=$1 AND q.request_id=ANY($2::text[]) ORDER BY q.sequence LIMIT 16",
        )?
        .query_map(
            params![
                project.to_string(),
                requests.iter().map(ToString::to_string).collect::<Vec<_>>()
            ],
            |r| {
                Ok(wire::MergerPromptAssignment {
                    request: r
                        .get::<_, String>(0)?
                        .parse()
                        .map_err(|_| pg::Error::Conversion)?,
                    command: r
                        .get::<_, Option<String>>(1)?
                        .map(|s| s.parse().map_err(|_| pg::Error::Conversion))
                        .transpose()?,
                    root: r
                        .get::<_, Option<String>>(2)?
                        .map(|s| s.parse().map_err(|_| pg::Error::Conversion))
                        .transpose()?,
                    finished: r.get::<_, Option<bool>>(3)?.unwrap_or(false),
                })
            },
        )?
        .collect::<pg::Result<Vec<_>>>()?
    };
    let integration_progress = if query.timeline && query.git_integration.is_none() {
        super::project_integrations::merger_progress(db, project, paused, blocker.as_deref())?
    } else {
        None
    };
    let mut view = wire::MergerView {
        root,
        preparing: preparing && blocker.is_none(),
        blocker,
        prompts,
        integration_progress,
        tasks_before: query.tasks_before,
        git_before: query.git_before,
        git_integration: query.git_integration,
        ..Default::default()
    };
    let cleanup = db.query_row(
        "SELECT through_ms,through_integration FROM project_integrator_timeline_cleanup WHERE project_id=$1",
        [project.to_string()], |r|Ok((r.get::<_,u64>(0)?,r.get::<_,u64>(1)?))).optional()?;
    view.cleared_through_ms = cleanup.map(|(ms, _)| ms);
    super::git_journal::page(db, project, query.git_before, query.timeline, &mut view)?;
    if query.timeline && query.git_integration.is_none() {
        view.validations =
            super::project_checks::runs_metadata(db, project, cleanup.map(|(ms, _)| ms))?;
        view.handoffs = super::project_checks::handoffs(db, project, false)?;
        view.tasks_next_before = timeline_tasks(
            db,
            project,
            paused,
            None,
            cleanup.map(|(_, id)| id).unwrap_or(0),
            query.tasks_before,
            |task, _| view.tasks.push(task),
        )?;
        if let Some((ms, integration)) = cleanup {
            trim_timeline(&mut view, ms, integration);
        }
    }
    Ok(view)
}

fn timeline_tasks(
    db: &Transaction<'_>,
    project: ProjectId,
    paused: bool,
    ids: Option<&[String]>,
    through: u64,
    before: Option<u64>,
    mut add: impl FnMut(wire::MergerTask, Option<CommandId>),
) -> Result<Option<u64>> {
    let (scope, values) = match ids {
        Some(ids) => (
            "i.sequence=ANY($2::text[]::bigint[])",
            params![project.to_string(), ids.to_vec()],
        ),
        None => (
            "i.sequence>$2 AND ($3::bigint IS NULL OR i.sequence<$3)",
            params![project.to_string(), through, before],
        ),
    };
    let limit = if ids.is_some() { "" } else { "LIMIT 33" };
    let mut tasks=db.prepare(&format!("SELECT i.sequence,i.source,
                ticket.title,i.status,i.result_oid,p.base_branch,COALESCE(NULLIF(ticket.key,''),origin.intent_key),
                COALESCE(r.name,d.name),jobs.commands,jobs.last_root
            FROM project_integrations i JOIN projects p ON p.id=i.project_id
            LEFT JOIN commands origin ON origin.id=i.command_id
            LEFT JOIN LATERAL (
                SELECT COALESCE(t.intent_title,t.title) AS title,t.key FROM tickets t
                 WHERE t.project_id=i.project_id
                   AND t.execution_command=ANY(ARRAY(
                       SELECT i.command_id
                       UNION ALL SELECT command_id FROM command_agents WHERE merge_source=i.command_id
                       UNION ALL SELECT command_id FROM command_agents WHERE approved_publication_source=i.command_id
                       UNION ALL SELECT a.command_id FROM command_agents parent
                           JOIN command_agents a ON a.merge_parent=parent.command_id WHERE parent.merge_source=i.command_id))
                  ORDER BY t.created_ms LIMIT 1) ticket ON true
            LEFT JOIN runner_identities r ON i.source='personal/'||r.id
            LEFT JOIN project_local_targets d ON d.project_id=i.project_id AND i.source='desktop/'||d.desktop_id
            CROSS JOIN LATERAL (
                SELECT array_agg(c.id ORDER BY c.rowid NULLS FIRST) AS commands,
                    (array_agg(COALESCE(a.continuation_root,c.id) ORDER BY c.rowid DESC NULLS LAST))[1] AS last_root
                FROM integration_merger_commands own JOIN commands c ON c.id=own.command_id
                JOIN streams s ON s.id=c.stream_id LEFT JOIN command_agents a ON a.command_id=c.id
                WHERE own.integration=i.sequence AND s.project_id=i.project_id
            ) jobs
            WHERE i.project_id=$1 AND {scope}
            ORDER BY i.sequence DESC {limit}"))?
            .query_map(values,|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,
                r.get::<_,String>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,Option<String>>(5)?,
                r.get::<_,Option<String>>(6)?,r.get::<_,Option<String>>(7)?,
                r.get::<_,Option<Vec<String>>>(8)?.unwrap_or_default(),r.get::<_,Option<String>>(9)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
    let next = if ids.is_none() && tasks.len() > 32 {
        tasks.pop();
        tasks.last().map(|task| task.0)
    } else {
        None
    };
    let mut progress_by_id = super::project_integrations::progress_for_integrations(
        db,
        project,
        paused,
        &tasks
            .iter()
            .filter(|task| task.3 != "integrated")
            .map(|task| task.0)
            .collect::<Vec<_>>(),
    )?;
    for (id, source, title, status, commit, branch, intent_key, source_name, ids, last_root) in
        tasks
    {
        let integration = id;
        let progress = if status == "integrated" {
            Some(wire::MergerIntegrationProgress {
                integration,
                status: wire::IntegrationStatus::Integrated,
                commit,
                validation_state: None,
                branch,
                target_confirmed: false,
                working: false,
                blocker: None,
                delivery_reason: None,
            })
        } else {
            progress_by_id.remove(&integration)
        };
        if let Some(progress) = progress {
            let commands = ids
                .into_iter()
                .map(|id| id.parse().map_err(|_| StoreError::Internal))
                .collect::<Result<Vec<_>>>()?;
            let root = last_root
                .map(|id| id.parse().map_err(|_| StoreError::Internal))
                .transpose()?;
            add(
                wire::MergerTask {
                    integration,
                    source,
                    title,
                    intent_key,
                    source_name,
                    commands,
                    progress,
                },
                root,
            );
        }
    }
    Ok(next)
}

impl Store {
    pub(crate) fn open_project_merger(
        &self,
        project: ProjectId,
        query: wire::MergerQuery,
    ) -> Result<wire::MergerView> {
        if query.requests.len() > 16 {
            return Err(StoreError::Invalid(
                "Höchstens 16 offene Merger-Prompts gleichzeitig abfragen",
            ));
        }
        if query
            .git_before
            .is_some_and(|before| before > i64::MAX as u64)
            || query
                .tasks_before
                .is_some_and(|before| before > i64::MAX as u64)
        {
            return Err(StoreError::Invalid("Ungültige Git-Seitengrenze"));
        }
        let mut connection = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = connection.read_transaction()?;
        let paused = db.query_row(
            "SELECT paused FROM active_projects WHERE id=$1",
            [project.to_string()],
            |r| r.get(0),
        )?;
        let result = view(&db, project, paused, &query)?;
        db.commit()?;
        Ok(result)
    }

    /// Idempotent automatic initialization. Polling is never its trigger.
    pub fn prepare_project_merger_step(&self, id: ProjectId) -> Result<()> {
        let project = {
            let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
            let db = db_lease
                .read_transaction()
                .map_err(|_| StoreError::Internal)?;
            db.query_row("SELECT p.id FROM active_projects p JOIN project_sync s ON s.project_id=p.id
                WHERE p.id=$1 AND NOT p.paused AND p.repository='factory:managed' AND s.head IS NOT NULL
                AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=p.id)
                AND NOT EXISTS(SELECT 1 FROM project_mergers m WHERE m.project_id=p.id)
                ORDER BY p.id LIMIT 1",[id.to_string()],|r|r.get::<_,String>(0)).optional()?
        };
        let Some(project) = project else {
            return Ok(());
        };
        let project: ProjectId = project.parse().map_err(|_| StoreError::Internal)?;
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let paused: bool = db.query_row(
            "SELECT paused FROM active_projects WHERE id=$1 FOR NO KEY UPDATE",
            [project.to_string()],
            |r| r.get(0),
        )?;
        let exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_mergers WHERE project_id=$1)",
            [project.to_string()],
            |r| r.get(0),
        )?;
        if exists || paused {
            return Ok(());
        }
        super::factory_merger::schedule_prepare(&db, project)?;
        db.commit()?;
        self.wake_scheduler();
        Ok(())
    }

    pub(crate) fn prompt_project_merger(
        &self,
        _project: ProjectId,
        _input: wire::MergerPrompt,
    ) -> Result<wire::MergerView> {
        Err(StoreError::Invalid(
            "Factory agents do not accept direct prompts",
        ))
    }

    pub(crate) fn retry_project_merger_workspace(
        &self,
        project: ProjectId,
        request: RequestId,
    ) -> Result<()> {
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
