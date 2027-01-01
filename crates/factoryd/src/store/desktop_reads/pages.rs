use super::*;

pub(super) fn session_page(
    tx: &Transaction<'_>,
    query: &ViewQuery,
    project: Option<ProjectId>,
) -> Result<SessionPage> {
    let mut scope=String::from("FROM (
        SELECT 'run' AS kind,c.id,c.created_ms AS created,
            (EXISTS(SELECT 1 FROM session_closures sc WHERE sc.root_command_id=
                COALESCE(a.continuation_root,c.id))
            OR EXISTS(SELECT 1 FROM runtime_terminations rt WHERE rt.command_id=c.id AND rt.state='stopped')
            OR ((COALESCE(a.read_only,false) OR a.role='merger')
                AND c.state IN ('succeeded','failed'))) AS archived
        FROM commands c JOIN streams s ON s.id=c.stream_id
        LEFT JOIN command_agents a ON a.command_id=c.id WHERE s.project_id=$1
        AND c.kind='run_agent' AND $2<>'directs'
        AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=c.stream_id)
        AND ($2='all'
            OR ($2='activity' AND a.role IN ('supervisor','memorizer','orchestrator-memory','orchestrator','orchestrator-question'))
            OR ($2='orchestrator' AND a.role IN ('orchestrator','orchestrator-question'))
            OR ($2='memorizer' AND a.role='orchestrator-memory')
            OR a.role=$2)
        AND NOT EXISTS(SELECT 1 FROM commands newer LEFT JOIN command_agents na ON na.command_id=newer.id
            WHERE COALESCE(na.continuation_root,newer.id)=COALESCE(a.continuation_root,c.id)
            AND newer.rowid>c.rowid)
        UNION ALL
        SELECT 'direct',d.id,d.created_ms,d.state='archived'
        FROM directs d WHERE NOT d.deleted AND d.project_id=$1 AND $2 IN ('all','directs')
            AND NOT d.release_agent
        ) page WHERE true");
    let mut values = params![project.map(|id| id.to_string()), query.role];
    // Session titles are list metadata in excerpts, not prompt bodies. Search
    // is applied in SQL before limiting the page.
    if !query.q.is_empty() {
        values.push(crate::database::ToValue::to_value(&query.q));
        let q = values.len();
        let title_join = super::super::directs::TITLE_JOIN;
        scope.push_str(&format!(" AND (EXISTS(SELECT 1 FROM directs d {title_join} WHERE page.kind='direct' AND d.id=page.id
            AND (strpos(factory_archive_lower(d.reference),factory_archive_lower(${q}))>0
                OR strpos(factory_archive_lower(direct_title.title),factory_archive_lower(${q}))>0))
            OR EXISTS(SELECT 1 FROM commands c JOIN excerpts e ON e.command_id=c.id
            WHERE page.kind='run' AND c.id=page.id
            AND strpos(factory_archive_lower(COALESCE(e.session_title,'')),
                factory_archive_lower(${q}))>0))"));
    }
    // Both tabs use the same project/role/search predicate as the rows, before
    // adding the selected bucket and cursor. The transaction shares one snapshot.
    let counts = if matches!(
        query.role.as_str(),
        "directs" | "activity" | "supervisor" | "memorizer" | "orchestrator"
    ) {
        Some(tx.query_row(
            &format!(
                "SELECT count(*) FILTER (WHERE NOT archived),
            count(*) FILTER (WHERE archived) {scope}"
            ),
            values.clone(),
            |row| {
                Ok(ActivityCounts {
                    active: row.get(0)?,
                    archive: row.get(1)?,
                })
            },
        )?)
    } else {
        None
    };
    values.push(crate::database::ToValue::to_value(&query.closed));
    let mut sql = format!(
        "SELECT kind,id,created::text AS created_value {scope} AND archived=${}::boolean",
        values.len()
    );
    if let (Some(time), Some(id)) = (query.before_key, query.before_id.as_ref()) {
        let operator = if query.reverse { ">" } else { "<" };
        sql.push_str(&format!(
            " AND (created,id){operator}(${}::bigint,${})",
            values.len() + 1,
            values.len() + 2
        ));
        values.push(crate::database::ToValue::to_value(&time));
        values.push(crate::database::ToValue::to_value(id));
    }
    let limit = query.page_size.unwrap_or(PAGE_SIZE);
    let order = if query.reverse { "ASC" } else { "DESC" };
    sql.push_str(&format!(
        " ORDER BY created {order},id {order} LIMIT {}",
        limit + 1
    ));
    let mut statement = tx.prepare(&sql)?;
    let mut rows = statement
        .query_map(values, |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                relational::integer(row, 2)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let more = rows.len() > limit;
    if more {
        rows.pop();
    }
    if query.reverse {
        rows.reverse();
    }
    let first = rows.first().map(|(_, id, time)| PageCursor {
        id: id.clone(),
        sort_key: *time,
    });
    let last = rows.last().map(|(_, id, time)| PageCursor {
        id: id.clone(),
        sort_key: *time,
    });
    let previous = first.filter(|_| {
        if query.reverse {
            more
        } else {
            query.before_id.is_some()
        }
    });
    let next = last.filter(|_| {
        if query.reverse {
            query.before_id.is_some()
        } else {
            more
        }
    });
    let direct_ids = rows
        .iter()
        .filter(|(kind, _, _)| kind == "direct")
        .map(|(_, id, _)| id.clone())
        .collect::<Vec<_>>();
    let directs = super::super::workflow_storage::directs_for_ids(tx, direct_ids)?;
    let ids = rows
        .iter()
        .filter(|(kind, _, _)| kind == "run")
        .map(|(_, id, _)| id.clone())
        .chain(
            directs
                .iter()
                .filter_map(|d| d.current_command_id)
                .map(|id| id.to_string()),
        )
        .collect::<Vec<_>>();
    let commands = super::super::command_storage::list_select(
        tx,
        "SELECT c.id FROM commands c
        WHERE c.id=ANY($1::text[]) ORDER BY c.rowid",
        [ids],
    )?;
    Ok(SessionPage {
        commands,
        directs,
        next,
        previous,
        counts,
    })
}

pub(super) fn overview_integration_activity(
    db: &Connection,
    tickets: &[String],
) -> Result<std::collections::BTreeMap<TicketId, IntegrationPreview>> {
    // Same source identity as integration_transition; never borrow the project's
    // head-of-queue or another intent's Integrator. All data is already stored.
    let rows=db.prepare("SELECT t.id,
        CASE WHEN i.status='conflict' AND mc.state IN ('pending','accepted') THEN mc.id END,
         g.sequence,substring(string_agg(a.value,' ' ORDER BY a.position) FROM 1 FOR 321),
         v.runner_id
        FROM tickets t JOIN commands c ON c.id=t.execution_command
        LEFT JOIN command_agents owner ON owner.command_id=c.id
        LEFT JOIN command_agents parent ON parent.command_id=owner.merge_parent
        JOIN project_integrations i ON i.project_id=t.project_id
            AND i.command_id=COALESCE(owner.merge_source,parent.merge_source,owner.approved_publication_source,c.id)
         LEFT JOIN commands mc ON mc.id=COALESCE(i.merger_command,i.merger_prepare)
         LEFT JOIN LATERAL (SELECT run.runner_id FROM project_integration_check_runs check_run
             JOIN project_validation_runs run ON run.id=check_run.id
             WHERE check_run.owner_integration=i.sequence AND check_run.state='running'
                 AND t.status IN ('integration_check_preparing','integration_check_running')
             ORDER BY check_run.sequence DESC LIMIT 1) v ON true
        LEFT JOIN LATERAL (SELECT sequence FROM project_merger_git_operations
            WHERE project_id=i.project_id AND integration_sequence=i.sequence AND integration_step IS NULL
            ORDER BY sequence DESC LIMIT 3) g ON true
        LEFT JOIN project_merger_git_arguments a ON a.operation_sequence=g.sequence AND a.position>=6
        WHERE t.id=ANY($1::text[]) AND i.status<>'integrated'
         GROUP BY t.id,i.status,mc.state,mc.id,g.sequence,v.runner_id ORDER BY t.id,g.sequence")?
         .query_map([tickets.to_vec()],|row|Ok((row.get::<_,String>(0)?,
             row.get::<_,Option<String>>(1)?,row.get::<_,Option<String>>(3)?,
             row.get::<_,Option<String>>(4)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut result = std::collections::BTreeMap::<TicketId, IntegrationPreview>::new();
    for (ticket, command, line, runner) in rows {
        let activity = result
            .entry(ticket.parse().map_err(|_| StoreError::Internal)?)
            .or_default();
        activity.command = command
            .map(|id| id.parse().map_err(|_| StoreError::Internal))
            .transpose()?;
        activity.runner = runner
            .map(|id| id.parse().map_err(|_| StoreError::Internal))
            .transpose()?;
        if let Some(line) = line.filter(|line| !line.is_empty()) {
            activity.git_commands.push(format!(
                "$ git {}",
                if line.chars().count() > 320 {
                    line.chars()
                        .take(320)
                        .chain(std::iter::once('…'))
                        .collect::<String>()
                } else {
                    line
                }
            ));
        }
    }
    Ok(result)
}

pub(super) fn intent_integration_source(
    db: &crate::database::Transaction<'_>,
    ticket: &IntentRow,
) -> Result<Option<(u64, bool, u64)>> {
    let Some(execution) = ticket.execution_command else {
        return Ok(None);
    };
    // Same reviewed-source relation used by integration_transition. Never
    // select the head of the project's queue for an individual Intent.
    let selected = db.query_row("SELECT i.sequence,p.paused,r.revision
        FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id
        LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent
        JOIN project_integrations i ON i.command_id=COALESCE(a.merge_source,parent.merge_source,a.approved_publication_source,c.id) COLLATE \"default\"
        JOIN integration_read_revisions r ON r.integration=i.sequence
        JOIN active_projects p ON p.id=i.project_id WHERE c.id=$1 AND i.project_id=$2",
        params![execution.to_string(),ticket.project_id.to_string()],
        |r| Ok((r.get::<_,u64>(0)?,r.get::<_,bool>(1)?,r.get::<_,u64>(2)?))).optional()?;
    Ok(selected)
}

pub(in crate::store) fn integration_detail(
    db: &crate::database::Transaction<'_>,
    project: ProjectId,
    ids: &[String],
    paused: bool,
) -> Result<std::collections::BTreeMap<u64, IntentIntegration>> {
    // Keep logical merge steps, not repository setup or ancestry probes that
    // returned false. A successful ancestry check also covers fast-forwards.
    // commands.created_ms is NUMERIC(20,0), so UNION promotes every timestamp
    // to NUMERIC. Sort numerically but read the full unsigned value as text.
    let rows = db.prepare("SELECT steps.*,batch.id::bigint FROM unnest($1::text[]) batch(id)
      CROSS JOIN LATERAL (WITH timeline AS (
        SELECT g.finished_ms AS at_ms, 0 AS rank, g.sequence AS serial, 'git' AS kind,
            arg.value AS detail, g.exit_code, g.spawn_failed,
            substring(o.stdout FROM 1 FOR 384) AS log, NULL::text AS validation_log_run,
            g.sequence AS git_log_sequence, substring(o.stderr FROM 1 FOR 384) AS stderr,
            COALESCE(o.truncated OR octet_length(o.stdout)>384 OR octet_length(o.stderr)>384,false) AS cut
        FROM project_merger_git_operations g JOIN project_merger_git_arguments arg
           ON arg.operation_sequence=g.sequence AND arg.position=6
        LEFT JOIN project_merger_git_output o ON o.operation_sequence=g.sequence
        WHERE g.project_id=$2 AND g.integration_sequence=batch.id::bigint AND (arg.value IN ('merge-tree','commit-tree','log')
            OR (arg.value='merge-base' AND g.exit_code=0) OR g.spawn_failed)
        UNION ALL
        SELECT g.started_ms, CASE g.integration_step WHEN 'conflict' THEN 1 WHEN 'handoff' THEN 3 ELSE 5 END,
             g.sequence,g.integration_step,g.commit_oid,NULL,false,convert_to(g.blocker,'UTF8'),NULL,NULL,NULL,false
        FROM project_merger_git_operations g WHERE g.project_id=$2 AND g.integration_sequence=batch.id::bigint
            AND g.integration_step IN ('conflict','handoff','factory_merged')
        UNION ALL
        SELECT c.created_ms,2,c.rowid,'agent',
             CASE WHEN c.state='accepted' AND NOT e.prompt_admitted THEN 'pending' ELSE c.state END,NULL,false,NULL,NULL,NULL,NULL,false
        FROM integration_merger_commands own JOIN factory_merger_executions e ON e.command_id=own.command_id
            JOIN commands c ON c.id=e.command_id
        WHERE e.project_id=$2 AND own.integration=batch.id::bigint
        UNION ALL
         SELECT COALESCE(v.finished_ms,GREATEST(v.queued_ms,v.started_ms)),4,v.sequence,v.state,v.commit_oid,NULL,false,
             substring(v.log_utf8 FROM 1 FOR 4096),CASE WHEN octet_length(v.log_utf8)>4096 THEN v.id END,NULL,NULL,false
        FROM project_validation_runs v WHERE v.integration=batch.id::bigint
      ) SELECT at_ms::text AS at_ms_text,kind,detail,exit_code,spawn_failed,log,validation_log_run,git_log_sequence,stderr,cut,
            at_ms,rank,serial FROM timeline
        ORDER BY at_ms DESC,rank DESC,serial DESC LIMIT 64) steps
        ORDER BY batch.id,steps.at_ms,steps.rank,steps.serial")?
        .query_map(params![ids.to_vec(),project.to_string()], |r| {
            use IntentIntegrationEvent::*;
            let kind:String = r.get(1)?;
            let detail:String = r.get(2)?;
            let event = match kind.as_str() {
                "git" => Git {operation:detail,exit_code:r.get(3)?,spawn_failed:r.get(4)?},
                "conflict" => Conflict,
                "agent" => Agent {state:super::super::command_storage::read_state(&detail)?},
                "handoff" => Candidate {commit:detail},
                "factory_merged" => Integrated {commit:detail},
                state => Validation {state:state.into(),commit:detail},
            };
            let at_ms = relational::parsed(r, 0)?;
             let validation_log_run=relational::opt_id(r, 6)?;
             let log=r.get::<_,Option<Vec<u8>>>(5)?.map(|bytes| integration_log_preview(&bytes));
             let log=match (&event,log) {
                 (Git{..},Some(stdout))=>{
                     let stderr=integration_log_preview(&r.get::<_,Vec<u8>>(8)?);
                     let mut preview=super::super::git_journal::output_preview(&stdout,&stderr);
                     if r.get::<_,bool>(9)? && !preview.ends_with("\n…") {preview.push_str("\n…");}
                     Some(preview)
                 },
                 (Validation{commit,..},Some(log)) if !log.is_empty()=>Some(format!("{commit}\n\n{log}")),
                 (_,Some(log)) if log.is_empty()=>None,
                 (_,log)=>log,
             };
             Ok((r.get::<_,u64>(13)?,IntentIntegrationStep {at_ms,event,log,validation_log_run,git_log_sequence:r.get(7)?}))
        })?.collect::<pg::Result<Vec<_>>>()?;
    let mut steps = std::collections::BTreeMap::<_, Vec<_>>::new();
    for (id, step) in rows {
        steps.entry(id).or_default().push(step);
    }
    let mut runs = std::collections::BTreeMap::<_, Vec<_>>::new();
    for run in super::super::project_checks::integration_runs_metadata(db, project, ids)? {
        runs.entry(run.integration).or_default().push(run);
    }
    let mut handoffs = std::collections::BTreeMap::<_, Vec<_>>::new();
    for handoff in super::super::project_checks::integration_handoffs(db, project, ids)? {
        handoffs
            .entry(handoff.integration.ok_or(StoreError::Internal)?)
            .or_default()
            .push(handoff);
    }
    let mut timelines = super::super::project_merger::integration_views(db, project, ids, paused)?;
    ids.iter()
        .map(|id| {
            let sequence = id.parse().map_err(|_| StoreError::Internal)?;
            let mut timeline = timelines.remove(&sequence).ok_or(StoreError::Internal)?;
            timeline.validations = runs.remove(&sequence).unwrap_or_default();
            timeline.handoffs = handoffs.remove(&sequence).unwrap_or_default();
            let progress = timeline
                .tasks
                .iter()
                .find(|task| task.integration == sequence)
                .ok_or(StoreError::Internal)?
                .progress
                .clone();
            Ok((
                sequence,
                IntentIntegration {
                    progress,
                    steps: steps.remove(&sequence).unwrap_or_default(),
                    timeline: Some(timeline),
                },
            ))
        })
        .collect()
}

pub(super) fn integration_log_preview(bytes: &[u8]) -> String {
    // The byte budget can end in the middle of a UTF-8 character.
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(error) if error.error_len().is_none() => {
            String::from_utf8_lossy(&bytes[..error.valid_up_to()]).into_owned()
        }
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    }
}
