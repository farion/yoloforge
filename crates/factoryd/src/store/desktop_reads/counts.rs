use super::*;

pub(in super::super) fn aggregate_observations(
    db: &Connection,
    online: &[String],
    changed: &BTreeSet<ProjectId>,
    previous: Option<&super::super::desktop_observations::Aggregates>,
) -> Result<super::super::desktop_observations::Aggregates> {
    let mut result = previous.cloned().unwrap_or_default();
    let scope = changed.iter().map(ToString::to_string).collect::<Vec<_>>();
    for id in changed {
        result.navigation.remove(id);
        result.counts.remove(id);
        result.picker.remove(id);
        result.ranks.remove(id);
        result.overview_counts.remove(&Some(*id));
    }
    let mut statement = db.prepare(&project_picker_sql())?;
    let projects = statement
        .query_map(params![previous.is_none(), scope.clone()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, bool>(7)?,
                r.get::<_, Option<i32>>(8)?,
                r.get::<_, Option<u64>>(9)?,
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    result
        .overview_counts
        .insert(None, OverviewCounts::default());
    for (id, has_logo, rank, deadline) in projects {
        let project = id.parse().map_err(|_| StoreError::Internal)?;
        if let Some(rank) = rank {
            result.ranks.insert(project, rank);
        }
        let (overview_attention, overview_waiting_acceptance) = overview_attention_from_rank(rank);
        let entry = ProjectPickerEntry {
            has_logo,
            overview_attention,
            overview_waiting_acceptance,
            overview_wait_yellow_at_ms: deadline,
            ..Default::default()
        };
        let counts = intent_counts(db, project)?;
        let navigation = navigation_counts(db, &counts, Some(project), Some(&entry), online)?;
        result.navigation.insert(project, navigation);
        result.counts.insert(project, counts);
        result.picker.insert(project, entry);
        result
            .overview_counts
            .insert(Some(project), OverviewCounts::default());
    }
    let all_rank = result.ranks.values().copied().max();
    let all_deadline = result
        .picker
        .values()
        .filter_map(|entry| entry.overview_wait_yellow_at_ms)
        .min();
    let (overview_attention, overview_waiting_acceptance) = overview_attention_from_rank(all_rank);
    result.all_attention = ProjectPickerEntry {
        overview_attention,
        overview_waiting_acceptance,
        overview_wait_yellow_at_ms: all_deadline,
        ..Default::default()
    };
    // Exactly the same canonical membership as an unfiltered Overview page.
    let query = IntentQuery {
        bucket: Bucket::Active,
        q: String::new(),
        before_time: None,
        before_id: None,
    };
    let (mut filter, mut values) = intent_list_membership(None, &query, true);
    if previous.is_some() {
        filter.push_str(&format!(
            " AND t.project_id=ANY(${}::text[])",
            values.len() + 1
        ));
        values.extend(params![scope]);
    }
    let mut statement = db.prepare(&format!(
        "SELECT t.project_id,t.status,count(*) {filter}
        GROUP BY t.project_id,t.status"
    ))?;
    for row in statement.query_map(values, |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, usize>(2)?,
        ))
    })? {
        let (project, status, count) = row?;
        let project = project.parse().map_err(|_| StoreError::Internal)?;
        {
            let counts = result.overview_counts.entry(Some(project)).or_default();
            use factory_core::IntentOverviewColumn::*;
            match super::super::relational::read_status(&status)?.visible_overview_column() {
                Some(Orchestrator) => counts.orchestrator += count,
                Some(Implementer) => counts.implementer += count,
                Some(Validation) => counts.validation += count,
                Some(Completed) => counts.acceptance += count,
                _ => return Err(StoreError::Internal),
            }
        }
    }
    let mut total = OverviewCounts::default();
    for counts in result.overview_counts.values() {
        total.orchestrator += counts.orchestrator;
        total.implementer += counts.implementer;
        total.validation += counts.validation;
        total.acceptance += counts.acceptance;
    }
    result.overview_counts.insert(None, total);
    Ok(result)
}

pub(super) fn intent_counts(db: &Connection, project: ProjectId) -> Result<IntentCounts> {
    let (active, draft, archive, version) =
        db.query_row(INTENT_COUNTS_SQL, [project.to_string()], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?;
    Ok(IntentCounts {
        project_id: project,
        active,
        draft,
        archive,
        version,
    })
}

pub(super) fn navigation_counts(
    db: &Connection,
    counts: &IntentCounts,
    overview_project: Option<ProjectId>,
    picker_entry: Option<&ProjectPickerEntry>,
    online: &[String],
) -> Result<NavigationCounts> {
    let _timing = crate::read_diagnostics::span(crate::read_diagnostics::Phase::Navigation);
    let project = counts.project_id;
    let mut result = NavigationCounts {
        project_id: project,
        intents: counts.active,
        drafts: counts.draft,
        ..Default::default()
    };
    let (working,activity_working,activity_open)=db.query_row(
        "WITH live AS (
            SELECT COALESCE(a.continuation_root,c.id) AS root,
                COALESCE(a.role,'') IN ('supervisor','memorizer','orchestrator-memory','orchestrator','orchestrator-question') AS activity,
                c.state='accepted' AND COALESCE(progress.phase IN ('starting','running','finalizing','succeeded'),false)
                    AND NOT EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id AND q.state<>'answered')
                    AND NOT EXISTS(SELECT 1 FROM controls control WHERE control.stream_id=c.stream_id
                        AND control.state<>'released')
                    AND NOT EXISTS(SELECT 1 FROM runtime_terminations rt WHERE rt.command_id=c.id) AS working
            FROM commands c JOIN streams s ON s.id=c.stream_id JOIN active_projects p ON p.id=s.project_id
            LEFT JOIN command_agents a ON a.command_id=c.id
            LEFT JOIN command_progress progress ON progress.command_id=c.id
            WHERE s.project_id=$1 AND c.kind='run_agent' AND c.state IN ('pending','accepted')
                AND NOT EXISTS(SELECT 1 FROM session_closures sc WHERE sc.root_command_id=COALESCE(a.continuation_root,c.id))
                AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=c.stream_id AND (d.deleted OR d.release_agent OR d.state='archived'))
        ) SELECT count(DISTINCT root) FILTER(WHERE working),
            count(DISTINCT root) FILTER(WHERE activity AND working),
            count(DISTINCT root) FILTER(WHERE activity AND NOT working) FROM live",
        [project.to_string()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    result.working_sessions = working;
    result.activity_working = activity_working;
    result.activity_open = activity_open;
    let turns = direct_turns(db, project, online)?;
    result.directs_open = Some(turns.len());
    result.working_agents = Some(
        super::super::project_agents::working_count(db, project)? + working_directs(&turns).count(),
    );
    result.directs_attention = Some(DirectsAttention::summarize(
        turns.iter().map(|(_, attention)| *attention),
    ));
    if let Some(entry) = picker_entry {
        result.overview_attention = entry.overview_attention;
        result.overview_waiting_acceptance = entry.overview_waiting_acceptance;
        result.overview_wait_yellow_at_ms = entry.overview_wait_yellow_at_ms;
        return Ok(result);
    }
    let ranks = overview_pill_rank_sql();
    let deadlines = overview_wait_deadline_sql();
    let (rank, deadline): (Option<i32>, Option<u64>) = db.query_row(
        &format!(
            "SELECT max(CASE t.status {ranks} END), min(CASE t.status {deadlines} END)
          FROM tickets t JOIN active_projects p ON p.id=t.project_id
          WHERE ($1::text IS NULL OR t.project_id=$1)
             AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)"
        ),
        [overview_project.map(|id| id.to_string())],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    (
        result.overview_attention,
        result.overview_waiting_acceptance,
    ) = overview_attention_from_rank(rank);
    result.overview_wait_yellow_at_ms = deadline;
    Ok(result)
}

pub(in super::super) fn working_directs(
    turns: &[(DirectAssignment, DirectsAttention)],
) -> impl Iterator<Item = &DirectAssignment> {
    turns.iter().filter_map(|(direct, attention)| {
        (*attention == DirectsAttention::Working).then_some(direct)
    })
}

pub(in super::super) fn direct_turns(
    db: &Connection,
    project: ProjectId,
    online: &[String],
) -> Result<Vec<(DirectAssignment, DirectsAttention)>> {
    // Read only the current turn of each open manual Direct. Historical turns,
    // releases and the current list page cannot affect project navigation.
    let mut stmt = db.prepare("SELECT c.state, progress.phase, d.current_command_id IS NULL,
        d.root_command_id IS NULL,
        d.preparation_failed OR (c.state='pending' AND p.paused) IS TRUE
            OR EXISTS (SELECT 1 FROM session_closures sc WHERE sc.root_command_id=d.root_command_id)
            OR EXISTS (SELECT 1 FROM runtime_terminations rt WHERE rt.command_id=c.id)
            OR EXISTS (SELECT 1 FROM controls control WHERE control.stream_id=c.stream_id
                AND control.state<>'released') AS blocked,
        COALESCE(c.runner_id=$3 OR c.runner_id=ANY($2::text[]),false) AS online,
        EXISTS (SELECT 1 FROM questions q WHERE q.command_id=c.id AND q.state IN ('pending','rejected')
            AND NOT (q.state='pending' AND q.orchestration_note=$4)
            AND NOT EXISTS (SELECT 1 FROM question_native n WHERE n.question_id=q.id
                AND n.permission_action=convert_to($5,'UTF8'))) AS needs_input,
        d.id,d.root_command_id,d.reference,d.current_command_id
        FROM directs d JOIN active_projects p ON p.id=d.project_id
        LEFT JOIN commands c ON c.id=d.current_command_id
        LEFT JOIN command_progress progress ON progress.command_id=c.id
        WHERE d.project_id=$1 AND NOT d.deleted AND NOT d.release_agent AND d.state<>'archived'")?;
    let turns = stmt
        .query_map(
            params![
                project.to_string(),
                online.to_vec(),
                FACTORY_EXECUTOR_ID,
                QUESTION_AUTOMATION_PENDING,
                FACTORY_HANDOFF_ACTION
            ],
            |row| {
                let turn = DirectTurn {
                    state: row.get(0)?,
                    phase: row.get(1)?,
                    no_turn: row.get(2)?,
                    preparing: row.get(3)?,
                    blocked: row.get(4)?,
                    online: row.get(5)?,
                    needs_input: row.get(6)?,
                };
                let direct = DirectAssignment {
                    id: row
                        .get::<_, String>(7)?
                        .parse()
                        .map_err(|_| pg::Error::Conversion)?,
                    root: row
                        .get::<_, Option<String>>(8)?
                        .map(|root| root.parse())
                        .transpose()
                        .map_err(|_| pg::Error::Conversion)?,
                    reference: row.get(9)?,
                    title: None,
                };
                Ok((direct, turn, row.get::<_, Option<String>>(10)?))
            },
        )?
        .collect::<pg::Result<Vec<_>>>()?;
    let ids = turns
        .iter()
        .filter_map(|(_, _, id)| id.clone())
        .collect::<Vec<_>>();
    let decisions = super::super::directs::completed_decisions(db, &ids)?;
    Ok(turns
        .into_iter()
        .map(|(direct, mut turn, id)| {
            turn.needs_input |= id.is_some_and(|id| decisions.contains(&id));
            (direct, turn.attention())
        })
        .collect())
}

impl DirectTurn {
    pub(super) fn attention(&self) -> DirectsAttention {
        use DirectsAttention::*;
        let state = self.state.as_deref();
        let phase = self.phase.as_deref();
        if self.no_turn {
            return Idle;
        }
        if self.blocked || state == Some("failed") {
            return Idle;
        }
        if self.needs_input || state == Some("accepted") && phase == Some("waiting_input") {
            return NeedsInput;
        }
        if self.online
            && (state == Some("pending")
                || self.preparing && state == Some("succeeded")
                || state == Some("accepted")
                    && matches!(
                        phase,
                        None | Some(
                            "starting"
                                | "running"
                                | "finalizing"
                                | "succeeded"
                                | "failed"
                                | "interrupted"
                        )
                    ))
        {
            Working
        } else {
            Idle
        }
    }
}

pub(super) fn overview_visible_states_sql() -> String {
    TicketState::ALL
        .iter()
        .filter(|state| state.visible_overview_column().is_some())
        .map(|state| format!("'{}'", state.code()))
        .collect::<Vec<_>>()
        .join(",")
}

pub(super) fn project_picker_sql() -> String {
    let ranks = overview_pill_rank_sql();
    let deadlines = overview_wait_deadline_sql();
    let visible = overview_visible_states_sql();
    // Background-only, one set-based pass for the active project catalogue.
    // Requests select their bounded metadata page without touching tickets.
    format!(
        "WITH selected_projects AS MATERIALIZED (
        SELECT id,rowid,revision,name,key,created_ms,paused,max_sessions,logo_digest
        FROM projects WHERE NOT deleted AND ($1 OR id=ANY($2::text[]))
        ), attention AS MATERIALIZED (
        SELECT t.project_id,max(CASE t.status {ranks} END) AS rank,
            min(CASE t.status {deadlines} END) AS deadline
        FROM selected_projects selected JOIN tickets t ON t.project_id=selected.id
        WHERE t.status IN ({visible})
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
        GROUP BY t.project_id)
        SELECT p.id,p.revision,p.name,p.key,p.created_ms,p.paused,p.max_sessions,
            p.logo_digest IS NOT NULL,a.rank,a.deadline
        FROM selected_projects p LEFT JOIN attention a ON a.project_id=p.id
        ORDER BY p.rowid,p.id"
    )
}

pub(super) fn overview_attention_from_rank(rank: Option<i32>) -> (Option<OverviewAttention>, bool) {
    let attention = rank.map(|rank| match rank {
        6 => OverviewAttention::Blocked,
        5 | OVERVIEW_ACCEPTANCE_RANK => OverviewAttention::Questions,
        OVERVIEW_WORKING_RANK => OverviewAttention::Working,
        OVERVIEW_WAITING_RANK => OverviewAttention::Waiting,
        _ => OverviewAttention::Completed,
    });
    (attention, rank == Some(OVERVIEW_ACCEPTANCE_RANK))
}

pub(super) fn overview_pill_rank_sql() -> String {
    TicketState::ALL
        .iter()
        .filter(|state| state.visible_overview_column().is_some())
        .map(|state| {
            let rank = match state.pill_status() {
                "error" => 6,
                "user" if state.permits("accept") => OVERVIEW_ACCEPTANCE_RANK,
                "user" => 5,
                "working" => OVERVIEW_WORKING_RANK,
                "technical" => OVERVIEW_WAITING_RANK,
                "ready" => 1,
                status => unreachable!("Hidden overview pill status: {status}"),
            };
            format!("WHEN '{}' THEN {rank}", state.code())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn overview_wait_deadline_sql() -> String {
    TicketState::ALL
        .iter()
        .filter(|state| state.visible_overview_column().is_some())
        .filter_map(|state| {
            state
                .wait_yellow_after_ms()
                .map(|limit| format!("WHEN '{}' THEN t.state_changed_ms + {limit}", state.code()))
        })
        .collect::<Vec<_>>()
        .join(" ")
}
