use super::*;

impl Store {
    pub(in super::super) fn runner_activity_in(
        &self,
        db: &Connection,
        runner_ids: Vec<String>,
    ) -> Result<RunnerObservation> {
        if runner_ids.is_empty() {
            return Ok(Default::default());
        }
        let mut stmt = db.prepare(&format!("SELECT c.runner_id,c.state,progress.phase,
            EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id AND q.state IN ('pending','rejected')
                AND NOT (q.state='pending' AND q.orchestration_note IS NOT DISTINCT FROM $1)
                AND NOT EXISTS(SELECT 1 FROM question_native n WHERE n.question_id=q.id
                    AND n.permission_action=convert_to($2,'UTF8'))) AS question,
            c.kind,a.role,p.name,COALESCE(intent.key,routing.key,c.intent_key),COALESCE(intent.title,routing.title)
            FROM commands c JOIN streams s ON s.id=c.stream_id JOIN active_projects p ON p.id=s.project_id
            LEFT JOIN command_agents a ON a.command_id=c.id
            LEFT JOIN command_progress progress ON progress.command_id=c.id
            LEFT JOIN LATERAL (SELECT t.id,t.key,COALESCE(NULLIF(t.intent_title,''),t.title) AS title
                FROM tickets t WHERE NOT t.draft
                    AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')
                    AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
                    AND (t.execution_command=c.id OR (t.id=a.review_of AND t.execution_command=a.review_source))
                ORDER BY t.id LIMIT 1) intent ON true
            LEFT JOIN LATERAL (SELECT t.id,t.key,COALESCE(NULLIF(t.intent_title,''),t.title) AS title
                FROM task_routing r JOIN tickets t ON t.id=r.ticket_id
                WHERE r.command_id=c.id AND NOT r.resolved AND r.input NOT LIKE 'title-only:%'
                    AND t.status IN ('backlog','ready') AND t.execution_command IS NULL AND NOT t.draft
                    AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
                ORDER BY t.id LIMIT 1) routing ON true
            WHERE c.runner_id=ANY($3::text[]) AND {CURRENT_RUNNER_WORK_SQL}
            ORDER BY c.rowid"))?;
        let mut activity = RunnerObservation::default();
        for row in stmt.query_map(
            params![
                QUESTION_AUTOMATION_PENDING,
                FACTORY_HANDOFF_ACTION,
                runner_ids
            ],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, bool>(3)?,
                    RunnerWork {
                        kind: row.get(4)?,
                        role: row.get(5)?,
                        project: row.get(6)?,
                        intent_key: row.get(7)?,
                        title: row.get(8)?,
                    },
                ))
            },
        )? {
            let (runner, state, phase, question, work) = row?;
            activity.record(
                runner.parse().map_err(|_| StoreError::Internal)?,
                &state,
                phase.as_deref(),
                question,
                work,
            );
        }
        Ok(activity)
    }

    pub(crate) fn tab_activity(
        &self,
        roots: &[CommandId],
        online: &[String],
    ) -> Result<std::collections::BTreeMap<CommandId, bool>> {
        if roots.len() > factory_protocol::desktop_reads::PAGE_SIZE {
            return Err(StoreError::Invalid("Too many tab activity roots"));
        }
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let mut statement = db.prepare(&format!("SELECT requested.root, EXISTS (
            SELECT 1 FROM (
                SELECT c.id FROM commands c WHERE c.id=requested.root
                UNION ALL SELECT a.command_id FROM command_agents a WHERE a.continuation_root=requested.root
            ) candidates JOIN commands c ON c.id=candidates.id
            JOIN streams s ON s.id=c.stream_id JOIN active_projects p ON p.id=s.project_id
            LEFT JOIN command_progress progress ON progress.command_id=c.id
            WHERE c.runner_id=ANY($2::text[]) AND {LIVE_AGENT_SQL}
        ) FROM unnest($1::text[]) AS requested(root)
        WHERE NOT EXISTS(SELECT 1 FROM session_closures closed WHERE closed.root_command_id=requested.root)"))?;
        let keys = roots.iter().map(ToString::to_string).collect::<Vec<_>>();
        let mut activity = roots
            .iter()
            .copied()
            .map(|root| (root, false))
            .collect::<std::collections::BTreeMap<_, _>>();
        for result in statement.query_map(params![keys, online.to_vec()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?))
        })? {
            let (root, working) = result?;
            activity.insert(root.parse().map_err(|_| StoreError::Internal)?, working);
        }
        Ok(activity)
    }

    pub(crate) fn tab_status(
        &self,
        tabs: &[factory_protocol::desktop_reads::TabStatusTarget],
        online: &[String],
    ) -> Result<Vec<factory_protocol::desktop_reads::TabStatus>> {
        use factory_protocol::desktop_reads::TabStatus;
        if tabs.len() > factory_protocol::desktop_reads::PAGE_SIZE {
            return Err(StoreError::Invalid("Too many tab status targets"));
        }
        let projects = tabs
            .iter()
            .map(|tab| tab.project.to_string())
            .collect::<Vec<_>>();
        let roots = tabs
            .iter()
            .map(|tab| tab.root.to_string())
            .collect::<Vec<_>>();
        let intents = tabs
            .iter()
            .map(|tab| tab.intent.map(|id| id.to_string()))
            .collect::<Vec<_>>();
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        // The current turn belongs to the session, not to whichever historical phase is displayed.
        // Resolve the explicit Intent even before a RunAgent command has been assigned to it.
        let mut stmt = db.prepare(&tab_status_sql())?;
        stmt.query_map(
            params![
                projects,
                roots,
                intents,
                online.to_vec(),
                FACTORY_EXECUTOR_ID,
                QUESTION_AUTOMATION_PENDING,
                FACTORY_HANDOFF_ACTION
            ],
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<bool>>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<u64>>(3)?,
                    row.get::<_, Option<String>>(4)?
                        .map(|id| id.parse().map_err(|_| pg::Error::Conversion))
                        .transpose()?,
                ))
            },
        )?
        .map(|row| {
            let (intent, awaiting_title, session, since, runner_id) = row?;
            Ok(TabStatus {
                runner_id,
                intent_status: intent
                    .as_deref()
                    .map(super::super::relational::read_status)
                    .transpose()?,
                intent_state_changed_unix_ms: since.unwrap_or_default(),
                awaiting_title: awaiting_title.unwrap_or_default(),
                session: serde_json::from_value(serde_json::Value::String(session))?,
                direct: None,
            })
        })
        .collect::<Result<Vec<_>>>()
        .and_then(|mut statuses| {
            // Read only persisted facts. Never fetch native status or transcript
            // data from a view request, and do not infer activity from archives.
            let directs = super::super::workflow_storage::directs_for_ids(&db, roots)?;
            let ids = directs
                .iter()
                .filter_map(|d| d.current_command_id)
                .collect::<Vec<_>>();
            let commands = super::super::command_storage::for_ids(&db, &ids)?;
            let keys = ids.iter().map(ToString::to_string).collect::<Vec<_>>();
            let deliveries = super::super::session_prompt_queue::delivery_metadata(&db, &keys)?;
            let questions = db
                .prepare(
                    "SELECT DISTINCT q.command_id FROM questions q
                WHERE q.command_id=ANY($1::text[]) AND q.state IN ('pending','rejected')
                AND NOT EXISTS(SELECT 1 FROM question_native n WHERE n.question_id=q.id
                    AND n.permission_action=convert_to($2,'UTF8'))",
                )?
                .query_map(params![keys, FACTORY_HANDOFF_ACTION], |r| {
                    r.get::<_, String>(0)
                })?
                .collect::<pg::Result<Vec<_>>>()?;
            for (tab, status) in tabs.iter().zip(&mut statuses) {
                let Some(direct) = directs
                    .iter()
                    .find(|d| d.id == tab.root && d.project_id == tab.project)
                else {
                    continue;
                };
                let command = commands
                    .iter()
                    .find(|c| Some(c.id) == direct.current_command_id);
                let queued = deliveries.iter().any(|d| {
                    Some(d.command_id) == direct.current_command_id
                        && !matches!(d.actual.as_str(), "delivered" | "cancelled")
                });
                let state = factory_protocol::interactive::direct_state(
                    direct,
                    command,
                    queued,
                    command.is_some_and(|c| questions.contains(&c.id.to_string())),
                );
                use factory_protocol::{
                    desktop_reads::TabSessionStatus as S, interactive::InteractiveState as I,
                };
                if !matches!(
                    status.session,
                    S::Closed | S::Stopped | S::Stopping | S::Paused | S::WaitingRunner
                ) {
                    status.session = match &state {
                        I::Idle => S::Idle,
                        I::NeedsInput => S::NeedsAnswer,
                        I::Failed | I::Retry(_) => S::Failed,
                        I::Paused => S::Paused,
                        I::Preparing | I::Delivering | I::WaitingTurn => S::Queued,
                        I::Working | I::Finalizing | I::Recovering => S::Working,
                    };
                }
                status.runner_id = command
                    .map(|c| c.runner_id)
                    .or_else(|| direct.selection.as_ref().map(|s| s.runner_id));
                status.direct = Some(factory_protocol::desktop_reads::DirectTabActivity {
                    command_id: direct.current_command_id,
                    state,
                });
            }
            Ok(statuses)
        })
    }

    pub fn running_agent_count(&self, online: Vec<String>) -> Result<u64> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        Ok(db.query_row(
            &format!(
                "SELECT count(*) FROM commands c
            LEFT JOIN command_agents a ON a.command_id=c.id
            LEFT JOIN command_progress progress ON progress.command_id=c.id
            WHERE c.runner_id=ANY($1::text[]) AND {LIVE_AGENT_SQL}
            AND NOT EXISTS(SELECT 1 FROM session_closures closed
                WHERE closed.root_command_id=COALESCE(a.continuation_root,c.id))"
            ),
            [online],
            |row| row.get(0),
        )?)
    }
}

pub(super) fn tab_status_sql() -> String {
    format!("SELECT intent.status,intent.awaiting_title,
            CASE
                WHEN d.state='archived' THEN 'closed'
                WHEN closed.root_command_id IS NOT NULL THEN 'closed'
                WHEN d.preparation_failed THEN 'failed'
                WHEN turn.status IS NOT NULL THEN turn.status
                ELSE 'idle'
            END,intent.state_changed_ms,
            COALESCE(intent.runner_id, turn.runner_id, stream.runner_id)
            FROM unnest($1::text[],$2::text[],$3::text[]) WITH ORDINALITY AS tab(project,root,intent,position)
            LEFT JOIN directs d ON d.id=tab.root AND d.project_id=tab.project
            LEFT JOIN tickets requested_intent ON requested_intent.id=tab.intent AND requested_intent.project_id=tab.project
            LEFT JOIN command_agents assigned_agent ON assigned_agent.command_id=requested_intent.execution_command
            LEFT JOIN commands root ON root.id=COALESCE(d.root_command_id,d.current_command_id,
                assigned_agent.continuation_root,requested_intent.execution_command,
                (SELECT COALESCE(a.continuation_root,c.id) FROM commands c
                    LEFT JOIN command_agents a ON a.command_id=c.id
                    WHERE c.state IN ('pending','accepted') AND c.id IN (
                        SELECT command_id FROM task_routing WHERE ticket_id=requested_intent.id AND NOT resolved
                        UNION ALL SELECT command_id FROM task_title_runs WHERE ticket_id=requested_intent.id)
                    ORDER BY c.rowid DESC LIMIT 1),tab.root)
            LEFT JOIN streams stream ON stream.id=root.stream_id AND stream.project_id=tab.project
            LEFT JOIN command_agents agent ON agent.command_id=root.id
            LEFT JOIN session_closures closed ON closed.root_command_id=root.id AND stream.id IS NOT NULL
            LEFT JOIN LATERAL (
                SELECT c.runner_id, CASE
                    WHEN termination.state='stopped' THEN 'stopped'
                    WHEN termination.state IS NOT NULL THEN 'stopping'
                    WHEN control.state<>'released' THEN 'paused'
                    WHEN d.id IS NOT NULL AND c.runner_id<>$5 AND c.state IN ('pending','accepted')
                        AND NOT (c.runner_id=ANY($4::text[])) THEN 'waiting_runner'
                    WHEN c.state='pending' THEN 'queued'
                    WHEN c.state='failed' OR progress.phase IN ('failed','interrupted') THEN 'failed'
                    WHEN progress.phase IS DISTINCT FROM 'finalizing' AND EXISTS (
                        SELECT 1 FROM questions q WHERE q.command_id=c.id AND q.state IN ('pending','rejected')
                        AND NOT (q.state='pending' AND q.orchestration_note=$6)
                        AND NOT EXISTS (SELECT 1 FROM question_native n WHERE n.question_id=q.id
                            AND n.permission_action=convert_to($7,'UTF8'))) THEN 'needs_answer'
                    WHEN (c.state='succeeded' OR progress.phase='succeeded') AND d.id IS NOT NULL THEN 'idle'
                    WHEN c.state='succeeded' OR progress.phase='succeeded' THEN 'done'
                    WHEN c.runner_id<>$5 AND NOT (c.runner_id=ANY($4::text[])) THEN 'waiting_runner'
                    WHEN c.kind='prepare_workspace' THEN 'queued'
                    WHEN (c.runner_id=$5 OR c.runner_id=ANY($4::text[])) AND {LIVE_AGENT_SQL} THEN 'working'
                    WHEN progress.phase='waiting_input' THEN 'needs_answer'
                    WHEN progress.phase='unknown' THEN 'waiting_runner'
                    ELSE 'idle'
                END AS status
                FROM (
                    SELECT root.id AS id,agent.discussion UNION ALL
                    SELECT command_id,discussion FROM command_agents WHERE continuation_root=root.id
                ) candidates
                JOIN commands c ON c.id=candidates.id
                JOIN streams s ON s.id=c.stream_id AND s.project_id=tab.project
                LEFT JOIN controls control ON control.stream_id=c.stream_id
                LEFT JOIN runtime_terminations termination ON termination.command_id=c.id
                LEFT JOIN command_progress progress ON progress.command_id=c.id
                WHERE stream.id IS NOT NULL AND (CASE WHEN d.id IS NOT NULL THEN d.current_command_id=c.id
                    ELSE c.kind='run_agent' END)
                ORDER BY c.rowid DESC NULLS LAST LIMIT 1
            ) turn ON true
            LEFT JOIN LATERAL (
                SELECT t.status,t.state_changed_ms,
                    COALESCE(execution.runner_id, t.requested_runner, requested.runner_id) AS runner_id, (t.prompt IS NOT NULL AND t.intent_title IS NULL) AS awaiting_title
                FROM (
                    SELECT tab.intent AS id, 0 AS priority, NULL::numeric AS turn_time WHERE tab.intent IS NOT NULL
                    UNION ALL SELECT agent.review_of, 1, NULL WHERE tab.intent IS NULL
                    UNION ALL SELECT r.ticket_id, 2, NULL FROM task_routing r
                        JOIN tickets pending ON pending.id=r.ticket_id
                        WHERE tab.intent IS NULL AND stream.id IS NOT NULL AND r.command_id=root.id
                        AND NOT r.resolved AND r.input NOT LIKE 'title-only:%'
                        AND pending.status IN ('backlog','ready') AND pending.execution_command IS NULL
                    UNION ALL SELECT assigned.id, 3, c.created_ms FROM (
                        SELECT root.id AS id UNION ALL
                        SELECT command_id FROM command_agents WHERE continuation_root=root.id
                    ) candidates JOIN commands c ON c.id=candidates.id
                    JOIN tickets assigned ON assigned.execution_command=c.id
                    WHERE tab.intent IS NULL AND stream.id IS NOT NULL
                    UNION ALL SELECT unassigned.id, 3, root.created_ms FROM stream_tickets st
                        JOIN tickets unassigned ON unassigned.id=st.ticket_id
                        WHERE tab.intent IS NULL AND st.stream_id=stream.id AND unassigned.execution_command IS NULL
                ) candidates JOIN tickets t ON t.id=candidates.id AND t.project_id=tab.project
                LEFT JOIN commands execution ON execution.id=t.execution_command
                LEFT JOIN commands requested ON requested.id=t.requested_session
                WHERE NOT EXISTS (SELECT 1 FROM deleted_intents deleted WHERE deleted.ticket_id=t.id)
                ORDER BY candidates.priority,candidates.turn_time DESC NULLS LAST,t.created_ms DESC,t.id DESC LIMIT 1
            ) intent ON true
            ORDER BY tab.position")
}
