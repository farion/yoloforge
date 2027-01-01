use super::*;
use factory_core::statistics::*;
use std::collections::{BTreeMap, BTreeSet};
#[path = "statistics_intervals.rs"]
mod intervals;

pub(super) fn user_prompt(
    tx: &Transaction<'_>,
    request: RequestId,
    kind: &str,
    id: &str,
) -> Result<()> {
    let (table, column, work) = match kind {
        "intent" => ("statistics_intent_prompts", "ticket_id", "intent_prompt"),
        "chat" => ("statistics_chat_prompts", "direct_id", "chat_prompt"),
        _ => return Err(StoreError::Invalid("Invalid prompt statistics scope")),
    };
    if tx.execute(&format!("INSERT INTO {table}(request_id,{column},created_ms) VALUES($1,$2,$3) ON CONFLICT DO NOTHING"),
        params![request.to_string(),id,super::super::unix_ms()])?>0 {
        tx.execute("INSERT INTO statistics_work(kind,source) VALUES($1,$2)
            ON CONFLICT(kind,source) DO UPDATE SET revision=excluded.revision",
            params![work,request.to_string()])?;
    }
    Ok(())
}
pub(super) fn user_prompt_for_command(
    tx: &Transaction<'_>,
    request: RequestId,
    command: CommandId,
) -> Result<()> {
    for (kind, id) in scopes(tx, command)? {
        user_prompt(tx, request, &kind, &id)?;
    }
    Ok(())
}

pub(super) fn scopes(tx: &Connection, command: CommandId) -> Result<Vec<(String, String)>> {
    let rows = tx.prepare("SELECT 'intent',t.id FROM commands c JOIN streams s ON s.id=c.stream_id
        LEFT JOIN command_agents a ON a.command_id=c.id JOIN tickets t ON t.project_id=s.project_id
        WHERE c.id=$1 AND
          (t.id=a.review_of OR (NULLIF(c.intent_key,'') IS NOT NULL AND t.key=c.intent_key)
            OR t.execution_command=c.id OR (NULLIF(c.intent_key,'') IS NULL AND t.id=(
              SELECT min(ticket_id) FROM stream_tickets WHERE stream_id=c.stream_id HAVING count(*)=1)))
        UNION SELECT 'chat',d.id FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id
        JOIN directs d ON d.root_command_id=COALESCE(a.continuation_root,c.id) WHERE c.id=$1")?
        .query_map([command.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<pg::Result<Vec<_>>>()?;
    Ok(rows)
}

pub(super) fn replace(
    tx: &Transaction<'_>,
    scope: &(String, String),
    source: &str,
    order: u64,
    revision: u64,
    observation: &Observation,
) -> Result<bool> {
    let previous: Option<(u64, u64, u64)> = tx
        .query_row(
            "SELECT id,source_order,source_revision FROM statistics_sources
         WHERE scope_kind=$1 AND scope_id=$2 AND source=$3 FOR UPDATE",
            params![scope.0, scope.1, source],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    // A continuation can archive old conversation data after a newer turn.
    if !accepts_source(previous.map(|(_, o, r)| (o, r)), (order, revision)) {
        return Ok(false);
    }
    let id = if let Some((id, _, _)) = previous {
        tx.execute(
            "UPDATE statistics_sources SET source_order=$2,source_revision=$3,version=$4
            WHERE id=$1 AND (source_order,source_revision,version) IS DISTINCT FROM ($2,$3,$4)",
            params![id, order, revision, STATISTICS_VERSION],
        )?;
        id
    } else {
        tx.execute(
            "INSERT INTO statistics_scopes VALUES($1,$2,$3,$4) ON CONFLICT(kind,id) DO NOTHING",
            params![
                scope.0,
                scope.1,
                STATISTICS_VERSION,
                super::super::unix_ms()
            ],
        )?;
        tx.query_row("INSERT INTO statistics_sources(scope_kind,scope_id,source,source_order,source_revision,version)
            VALUES($1,$2,$3,$4,$5,$6) RETURNING id",
            params![scope.0,scope.1,source,order,revision,STATISTICS_VERSION], |r|r.get(0))?
    };
    let old=tx.prepare("SELECT section,metric,dimension,amount::text FROM statistics_values WHERE source_id=$1")?
        .query_map([id],|r|Ok(((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?),r.get::<_,String>(3)?)))?
        .collect::<pg::Result<BTreeMap<_,_>>>()?;
    let mut new: BTreeMap<_, _> = observation
        .counts
        .iter()
        .map(|(key, value)| (key.clone(), value.to_string()))
        .collect();
    if let Some(cost) = observation.reported_cost_usd {
        new.insert(
            ("cost".into(), "reported_usd".into(), "".into()),
            cost.to_string(),
        );
    }
    // Workflow/open-interval sources carry no file material. Their identical
    // observations must not rewrite segments or publish statistics.updated.
    // Message/native fact sources may contain corrected files at equal counts.
    let intervals_changed =
        intervals::replace(tx, scope, id, previous.is_some(), &observation.intervals)?;
    if source.starts_with("execution/")
        || source.starts_with("workflow/")
        || source.starts_with("activity/open/")
        || source.starts_with("native/open/")
    {
        if old == new && !intervals_changed {
            return Ok(false);
        }
    }
    let changes = metric_changes(&old, &new);
    if !changes.is_empty() {
        // Keep decimal precision in PostgreSQL. Missing observations and
        // observations with amount zero have different count deltas.
        let mut sections = Vec::new();
        let mut metrics = Vec::new();
        let mut dimensions = Vec::new();
        let mut previous = Vec::new();
        let mut current = Vec::new();
        for change in changes {
            sections.push(change.key.0);
            metrics.push(change.key.1);
            dimensions.push(change.key.2);
            previous.push(change.before);
            current.push(change.after);
        }
        tx.execute("WITH delta AS MATERIALIZED (
            SELECT * FROM unnest($4::text[],$5::text[],$6::text[],$7::text[],$8::text[])
                AS d(section,metric,dimension,prior,value)
        ), removed AS (
            DELETE FROM statistics_values v USING delta d WHERE v.source_id=$3 AND d.value IS NULL
                AND (v.section,v.metric,v.dimension)=(d.section,d.metric,d.dimension)
        ), updated AS (
            INSERT INTO statistics_values(source_id,section,metric,dimension,amount)
            SELECT $3,section,metric,dimension,value::numeric FROM delta WHERE value IS NOT NULL
            ON CONFLICT(source_id,section,metric,dimension) DO UPDATE SET amount=excluded.amount
        )
            INSERT INTO statistics_totals(scope_kind,scope_id,section,metric,dimension,amount,observations)
            SELECT $1,$2,section,metric,dimension,COALESCE(value::numeric,0)-COALESCE(prior::numeric,0),
                (value IS NOT NULL)::int-(prior IS NOT NULL)::int FROM delta
            ORDER BY section,metric,dimension
            ON CONFLICT(scope_kind,scope_id,section,metric,dimension) DO UPDATE
            SET amount=statistics_totals.amount+excluded.amount,
                observations=statistics_totals.observations+excluded.observations",
            params![scope.0,scope.1,id,sections,metrics,dimensions,previous,current])?;
        tx.execute(
            "DELETE FROM statistics_totals WHERE scope_kind=$1 AND scope_id=$2 AND observations=0",
            params![scope.0, scope.1],
        )?;
    }
    Ok(true)
}

fn prepare_projection(tx: &Transaction<'_>) -> Result<()> {
    let version: u32 = tx.query_row(
        "SELECT version FROM statistics_projection WHERE singleton",
        [],
        |r| r.get(0),
    )?;
    if version == STATISTICS_VERSION {
        return Ok(());
    }
    // Only derived data is discarded. Authoritative requests, archives,
    // workflow history and ingress facts are never modified by a rebuild.
    tx.execute_batch("DELETE FROM statistics_sources; DELETE FROM statistics_scopes;
        DELETE FROM statistics_time_state; DELETE FROM statistics_time_segments;
        DELETE FROM statistics_activity; DELETE FROM statistics_native_waits; DELETE FROM statistics_native_activity; DELETE FROM statistics_file_work; DELETE FROM statistics_notifications;
        UPDATE statistics_event_cursor SET sequence=0;
        UPDATE statistics_projection SET archive_after=0,command_after=0,native_after=0,backfill_complete=false;")?;
    tx.execute(
        "UPDATE statistics_projection SET version=$1 WHERE singleton",
        [STATISTICS_VERSION],
    )?;
    // Ingress facts have no archive equivalent and must participate in rebuilds.
    tx.execute_batch(
        "INSERT INTO statistics_work(kind,source)
        SELECT 'intent_prompt',request_id FROM statistics_intent_prompts
        UNION SELECT 'chat_prompt',request_id FROM statistics_chat_prompts ON CONFLICT DO NOTHING;",
    )?;
    Ok(())
}

fn backfill_page(tx: &Transaction<'_>, work: &mut Vec<(String, String)>) -> Result<()> {
    if work.len() >= 16 {
        return Ok(());
    }
    let (archive_after,command_after,complete):(u64,u64,bool)=tx.query_row(
        "SELECT archive_after,command_after,backfill_complete FROM statistics_projection WHERE singleton",[],
        |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    if complete {
        return Ok(());
    }
    let archives = tx
        .prepare(
            "SELECT sequence FROM archive_messages WHERE sequence>$1 ORDER BY sequence LIMIT $2",
        )?
        .query_map(params![archive_after, 16 - work.len()], |r| {
            r.get::<_, u64>(0)
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let had_archives = !archives.is_empty();
    for sequence in &archives {
        let key = ("archive".to_owned(), sequence.to_string());
        if !work.contains(&key) {
            work.push(key);
        }
    }
    if let Some(last) = archives.last() {
        tx.execute(
            "UPDATE statistics_projection SET archive_after=$1 WHERE singleton",
            [*last],
        )?;
    }
    if work.len() >= 16 {
        return Ok(());
    }
    let commands = tx
        .prepare("SELECT rowid,id FROM commands WHERE rowid>$1 ORDER BY rowid LIMIT $2")?
        .query_map(params![command_after, 16 - work.len()], |r| {
            Ok((r.get::<_, u64>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    for (_, id) in &commands {
        let key = ("command".to_owned(), id.clone());
        if !work.contains(&key) {
            work.push(key);
        }
    }
    if let Some((last, _)) = commands.last() {
        tx.execute(
            "UPDATE statistics_projection SET command_after=$1 WHERE singleton",
            [*last],
        )?;
    } else if !had_archives {
        tx.execute(
            "UPDATE statistics_projection SET backfill_complete=true WHERE singleton",
            [],
        )?;
    }
    Ok(())
}

fn workflow_observation(
    command: &RunnerCommand,
    review: Option<(Option<String>, u64)>,
) -> Observation {
    let factory = command.agent_spec.as_ref().map(|spec| {
        spec.user_prompt
            .as_ref()
            .map(|prompt| prompt.is_empty() && spec.images.is_empty() && spec.files.is_empty())
            .unwrap_or_else(|| {
                !spec.manual_turn
                    && !spec.discussion
                    && matches!(
                        spec.role.as_str(),
                        "reviewer"
                            | "orchestrator"
                            | "orchestrator-question"
                            | "orchestrator-memory"
                            | "supervisor"
                            | "memorizer"
                            | "merger"
                            | "approved-publication"
                    )
            })
    });
    let review_finished = review.is_some()
        && matches!(
            command.state,
            CommandState::Succeeded | CommandState::Failed
        );
    let aborted = review_finished
        && (command
            .agent_progress
            .as_ref()
            .is_some_and(|p| p.phase == AgentPhase::Interrupted)
            || matches!(&command.result,Some(CommandOutput::Agent {agent}) if agent.phase==AgentPhase::Interrupted));
    observe_workflow(false, review_finished, factory, aborted)
}

fn summarize(tx: &Transaction<'_>, scope: &(String, String)) -> Result<()> {
    let now = super::super::unix_ms();
    tx.execute(
        "INSERT INTO statistics_scopes VALUES($1,$2,$3,$4) ON CONFLICT(kind,id)
        DO UPDATE SET version=excluded.version,updated_ms=excluded.updated_ms",
        params![scope.0, scope.1, STATISTICS_VERSION, now],
    )?;
    tx.execute(
        "INSERT INTO statistics_notifications VALUES($1,$2,$3,$3) ON CONFLICT(scope_kind,scope_id)
        DO UPDATE SET updated_ms=excluded.updated_ms",
        params![scope.0, scope.1, now],
    )?;
    Ok(())
}

pub(super) fn replace_files(
    tx: &Transaction<'_>,
    scope: &(String, String),
    source: &str,
    sequence: Option<u64>,
    native: Option<u64>,
    files: &[FileObservation],
) -> Result<()> {
    let id: u64 = tx.query_row(
        "SELECT id FROM statistics_sources WHERE scope_kind=$1 AND scope_id=$2 AND source=$3",
        params![scope.0, scope.1, source],
        |r| r.get(0),
    )?;
    let mut paths = tx
        .prepare("SELECT DISTINCT path FROM statistics_files WHERE source_id=$1")?
        .query_map([id], |r| r.get::<_, String>(0))?
        .collect::<pg::Result<BTreeSet<_>>>()?;
    tx.execute("DELETE FROM statistics_files WHERE source_id=$1", [id])?;
    for file in files {
        paths.insert(file.path.clone());
        let binary = file.binary();
        tx.execute(
            "INSERT INTO statistics_files VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
            params![
                id,
                file.source_position,
                sequence,
                file.path,
                file_type(&file.path, binary),
                binary,
                file.complete.then(|| file.measurement.as_ref().map_or_else(
                    || format!(
                        "{}:{:x}",
                        u8::from(file.before_exists),
                        Sha256::digest(&file.before)
                    ),
                    |m| m.before_hash.clone()
                )),
                file.complete.then(|| file.measurement.as_ref().map_or_else(
                    || format!(
                        "{}:{:x}",
                        u8::from(file.after_exists),
                        Sha256::digest(&file.after)
                    ),
                    |m| m.after_hash.clone()
                )),
                file.at_ms,
                native,
                file.changed()
            ],
        )?;
    }
    for path in paths {
        tx.execute(
            "INSERT INTO statistics_file_work VALUES($1,$2,$3) ON CONFLICT DO NOTHING",
            params![scope.0, scope.1, path],
        )?;
    }
    Ok(())
}

fn summarize_file(tx: &Transaction<'_>, scope: &(String, String), path: &str) -> Result<()> {
    struct File {
        sequence: Option<u64>,
        native: Option<u64>,
        final_boundary: bool,
        change_observed: Option<bool>,
        position: usize,
        path: String,
        ty: String,
        binary: bool,
        before: Option<String>,
        after: Option<String>,
    }
    let files=tx.prepare("SELECT f.archive_sequence,f.position,f.path,f.file_type,f.\"binary\",f.before_hash,f.after_hash,f.native_event_id,
            COALESCE(e.kind='intent.final',false),f.change_observed
         FROM statistics_files f JOIN statistics_sources s ON s.id=f.source_id
         LEFT JOIN statistics_native_events e ON e.id=f.native_event_id
        WHERE s.scope_kind=$1 AND s.scope_id=$2 AND f.path=$3 ORDER BY f.at_ms,s.source_order,e.sequence,e.part,f.position")?
        .query_map(params![scope.0,scope.1,path],|r|Ok(File {sequence:r.get(0)?,position:r.get::<_,u64>(1)? as usize,
             path:r.get(2)?,ty:r.get(3)?,binary:r.get(4)?,before:r.get(5)?,after:r.get(6)?,native:r.get(7)?,
             final_boundary:r.get(8)?,change_observed:r.get(9)?}))?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut observation = Observation::default();
    if files.is_empty() {
        replace(tx, scope, &format!("file/{path}"), 0, 0, &observation)?;
        return Ok(());
    }
    if files.iter().all(|file| file.final_boundary) {
        replace(tx, scope, &format!("file/{path}"), 0, 0, &observation)?;
        return Ok(());
    }
    if let Some(count) = observed_file_count(
        files
            .iter()
            .filter(|file| !file.final_boundary)
            .map(|file| file.change_observed),
    ) {
        observation.count("files", "volume_files", "", count);
    }
    for ty in files
        .iter()
        .filter(|file| !file.final_boundary && file.change_observed == Some(true))
        .map(|f| f.ty.as_str())
        .collect::<BTreeSet<_>>()
    {
        observation.count("files", "volume_files", ty, 1);
    }
    let first = &files[0];
    let last = &files[files.len() - 1];
    let local_summary: Option<(bool, u64, u64)> = tx
        .query_row(
            "SELECT \"binary\",added,removed FROM statistics_local_file_summaries
            WHERE scope_kind=$1 AND scope_id=$2 AND path=$3 AND before_hash=$4 AND after_hash=$5
            ORDER BY revision DESC,runner_id LIMIT 1",
            params![scope.0, scope.1, path, first.before, last.after],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    if !factory_core::statistics_native::file_net_complete(
        &files
            .iter()
            .map(|file| factory_core::statistics_native::FileChainLink {
                before: file.before.clone(),
                after: file.after.clone(),
                final_boundary: file.final_boundary,
            })
            .collect::<Vec<_>>(),
        local_summary.is_some(),
    ) {
        observation.count("coverage", "files_without_contiguous_baseline", "", 1);
        replace(tx, scope, &format!("file/{path}"), 0, 0, &observation)?;
        return Ok(());
    }
    let binary = local_summary
        .as_ref()
        .map_or(first.binary || last.binary, |summary| summary.0);
    let ty = file_type(&first.path, binary);
    let changed = first.before != last.after;
    for dimension in ["", ty.as_str()] {
        observation.count("files", "net_files", dimension, u64::from(changed));
    }
    if binary {
        replace(tx, scope, &format!("file/{path}"), 0, 0, &observation)?;
        return Ok(());
    }
    if let Some((_, added, removed)) = local_summary {
        for dimension in ["", ty.as_str()] {
            observation.count("files", "net_added", dimension, added);
            observation.count("files", "net_removed", dimension, removed);
        }
        replace(tx, scope, &format!("file/{path}"), 0, 0, &observation)?;
        return Ok(());
    }
    // Legacy observations retain content. Native measurements already carry
    // their runner-computed summary and need no archive decoding here.
    let load = |file: &File| -> Result<FileObservation> {
        if let Some(native) = file.native {
            return super::statistics_native::file(tx, native, file.position);
        }
        let sequence = file.sequence.ok_or(StoreError::Internal)?;
        let mut messages =
            super::structured_storage::archive_messages_by_sequences(tx, &[sequence])?;
        let message = messages.remove(&sequence).ok_or(StoreError::Internal)?;
        file_observations(&message, None)
            .get(file.position)
            .cloned()
            .ok_or(StoreError::Internal)
    };
    let initial = load(first)?;
    let final_file = load(last)?;
    if initial.measurement.is_some() || final_file.measurement.is_some() {
        observation.count("coverage", "files_without_contiguous_baseline", "", 1);
        replace(tx, scope, &format!("file/{path}"), 0, 0, &observation)?;
        return Ok(());
    }
    let net = FileObservation {
        measurement: None,
        source_position: 0,
        tool_id: String::new(),
        path: first.path.clone(),
        before: initial.before,
        after: final_file.after,
        at_ms: 0,
        before_exists: initial.before_exists,
        after_exists: final_file.after_exists,
        complete: true,
        reported_delta: None,
        reported_binary: false,
    };
    let (added, removed) = net.delta();
    for dimension in ["", ty.as_str()] {
        observation.count("files", "net_added", dimension, added);
        observation.count("files", "net_removed", dimension, removed);
    }
    replace(tx, scope, &format!("file/{path}"), 0, 0, &observation)?;
    Ok(())
}

fn consume_file_work(tx: &Transaction<'_>, changed: &mut BTreeSet<(String, String)>) -> Result<()> {
    let work=tx.prepare("SELECT scope_kind,scope_id,path FROM statistics_file_work ORDER BY scope_kind,scope_id,path LIMIT 16")?
        .query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    for (kind, id, path) in work {
        let scope = (kind, id);
        summarize_file(tx, &scope, &path)?;
        tx.execute(
            "DELETE FROM statistics_file_work WHERE scope_kind=$1 AND scope_id=$2 AND path=$3",
            params![scope.0, scope.1, path],
        )?;
        changed.insert(scope);
    }
    Ok(())
}

struct StatisticEvent {
    sequence: u64,
    kind: String,
    aggregate: String,
    at: u64,
    command_kind: Option<CommandKind>,
    state: Option<CommandState>,
    phase: Option<AgentPhase>,
    command: Option<String>,
    source: Option<String>,
}

fn event_headers(
    tx: &Transaction<'_>,
    after: u64,
    command: Option<CommandId>,
) -> Result<Vec<StatisticEvent>> {
    // Historical headers are authoritative typed event attributes. Never
    // reconstruct old command prompts/attachments just to read their phase.
    Ok(tx.prepare("SELECT sequence,kind,aggregate_id,created_unix_ms,command_kind,entity_state,agent_phase,command_id,source_command_id FROM factory_event_feed
         WHERE sequence>$1 AND (kind IN ('command.created','command.updated','validation.pending','validation.approved',
              'validation.rework_queued','validation.retry_queued'))
         AND ($2::text IS NULL OR (aggregate_id=$2 AND kind IN ('command.created','command.updated')))
         ORDER BY sequence LIMIT 64")?
        .query_map(params![after,command.map(|id|id.to_string())],|r|Ok(StatisticEvent {
            sequence:r.get(0)?,kind:r.get(1)?,aggregate:r.get(2)?,at:r.get(3)?,
            command_kind:r.get::<_,Option<String>>(4)?.map(|kind|super::command_storage::read_kind(&kind)).transpose()?,
            state:r.get::<_,Option<String>>(5)?.map(|state|super::command_storage::read_state(&state)).transpose()?,
            phase:r.get::<_,Option<String>>(6)?.map(|phase|super::command_storage::read_phase(&phase)).transpose()?,
            command:r.get(7)?,source:r.get(8)?,
        }))?.collect::<pg::Result<Vec<_>>>()?)
}

fn process_statistic_event(
    tx: &Transaction<'_>,
    event: &StatisticEvent,
    changed: &mut BTreeSet<(String, String)>,
) -> Result<()> {
    if event.kind.starts_with("command.") {
        if let (Some(CommandKind::RunAgent), Some(state)) = (event.command_kind, event.state) {
            let command: CommandId = event.aggregate.parse().map_err(|_| StoreError::Internal)?;
            let mut activity = tx
                .query_row(
                    "SELECT sequence,kind,since_ms FROM statistics_activity WHERE command_id=$1",
                    [command.to_string()],
                    |r| {
                        Ok(ActivityCursor {
                            sequence: r.get(0)?,
                            kind: r.get(1)?,
                            since: r.get(2)?,
                        })
                    },
                )
                .optional()?
                .unwrap_or_default();
            if event.sequence <= activity.sequence {
                return Ok(());
            }
            let scopes = scopes(tx, command)?;
            if scopes.is_empty() {
                return Ok(());
            }
            if let Some(interval) = activity.advance(
                event.sequence,
                event.at,
                observed_activity(CommandKind::RunAgent, state, event.phase),
            ) {
                let observation = Observation {
                    intervals: vec![interval],
                    ..Default::default()
                };
                for scope in &scopes {
                    if replace(
                        tx,
                        scope,
                        &format!("activity/{}", event.sequence),
                        0,
                        0,
                        &observation,
                    )? {
                        changed.insert(scope.clone());
                    }
                }
            }
            tx.execute("INSERT INTO statistics_activity VALUES($1,$2,$3,$4)
                    ON CONFLICT(command_id) DO UPDATE SET sequence=excluded.sequence,kind=excluded.kind,since_ms=excluded.since_ms",
                    params![command.to_string(),activity.sequence,activity.kind,activity.since])?;
        }
    } else if event.kind == "validation.pending" {
        if let Some(command) = &event.source {
            let mut observation = Observation::default();
            observation.count("workflow", "implementation_rounds", "", 1);
            let scope = ("intent".to_owned(), event.aggregate.clone());
            if replace(
                tx,
                &scope,
                &format!("workflow/implementation/{command}"),
                0,
                event.sequence,
                &observation,
            )? {
                changed.insert(scope);
            }
        }
    } else {
        let metric = match event.kind.as_str() {
            "validation.approved" => "accepted",
            "validation.rework_queued" => "rework_required",
            _ => "retry_required",
        };
        let mut observation = Observation::default();
        observation.count("reviews", metric, "", 1);
        let scope = ("intent".to_owned(), event.aggregate.clone());
        let reviewer = event
            .command
            .clone()
            .unwrap_or_else(|| event.sequence.to_string());
        if replace(
            tx,
            &scope,
            &format!("review-result/{reviewer}"),
            0,
            event.sequence,
            &observation,
        )? {
            changed.insert(scope);
        }
    }
    Ok(())
}

fn consume_events(
    tx: &Transaction<'_>,
    changed: &mut BTreeSet<(String, String)>,
) -> Result<Vec<String>> {
    let mut commands = Vec::new();
    let cursor: u64 = tx.query_row(
        "SELECT sequence FROM statistics_event_cursor WHERE singleton FOR UPDATE",
        [],
        |r| r.get(0),
    )?;
    for event in event_headers(tx, cursor, None)? {
        if event.kind.starts_with("command.") {
            commands.push(event.aggregate.clone());
        }
        process_statistic_event(tx, &event, changed)?;
        tx.execute(
            "UPDATE statistics_event_cursor SET sequence=$1 WHERE singleton",
            [event.sequence],
        )?;
    }
    Ok(commands)
}

const OPEN_ACTIVITY: &str = "SELECT a.command_id,a.kind,a.since_ms,c.kind,c.state,p.phase FROM statistics_activity a
        JOIN commands c ON c.id=a.command_id LEFT JOIN command_progress p ON p.command_id=c.id
        WHERE a.command_id=ANY($1::text[])
          AND (a.kind IS NOT NULL OR EXISTS(SELECT 1 FROM statistics_sources s WHERE s.source='activity/open/'||a.command_id))
          AND NOT EXISTS(SELECT 1 FROM factory_event_feed e WHERE e.aggregate_id=a.command_id
              AND e.kind IN ('command.created','command.updated') AND e.sequence>a.sequence)
        ORDER BY a.command_id";

fn update_open_activity(
    tx: &Transaction<'_>,
    changed: &mut BTreeSet<(String, String)>,
    commands: &[String],
) -> Result<()> {
    if commands.is_empty() {
        return Ok(());
    }
    let rows = tx
        .prepare(OPEN_ACTIVITY)?
        .query_map([commands.to_vec()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, u64>(2)?,
                super::command_storage::read_kind(&r.get::<_, String>(3)?)?,
                super::command_storage::read_state(&r.get::<_, String>(4)?)?,
                r.get::<_, Option<String>>(5)?
                    .map(|phase| super::command_storage::read_phase(&phase))
                    .transpose()?,
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let now = super::super::unix_ms();
    for (id, kind, since, command_kind, state, phase) in rows {
        let mut observation = Observation::default();
        if kind.as_deref() == observed_activity(command_kind, state, phase) {
            if let Some(kind) = kind {
                observation.intervals.push(Interval {
                    kind,
                    start: since,
                    end: now.max(since),
                });
            }
        }
        for scope in scopes(tx, id.parse().map_err(|_| StoreError::Internal)?)? {
            if observation.intervals.is_empty() {
                replace(
                    tx,
                    &scope,
                    &format!("activity/open/{id}"),
                    0,
                    now,
                    &observation,
                )?;
                let deleted=tx.execute("DELETE FROM statistics_sources WHERE scope_kind=$1 AND scope_id=$2 AND source=$3",
                    params![scope.0,scope.1,format!("activity/open/{id}")])?;
                if deleted > 0 {
                    changed.insert(scope);
                }
                continue;
            }
            if replace(
                tx,
                &scope,
                &format!("activity/open/{id}"),
                0,
                now,
                &observation,
            )? {
                changed.insert(scope);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/statistics/tests.rs"]
mod tests;

mod projection;

mod reads;

fn acknowledgements(work: Vec<(String, String, u64)>) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut kinds = Vec::with_capacity(work.len());
    let mut ids = Vec::with_capacity(work.len());
    let mut revisions = Vec::with_capacity(work.len());
    for (kind, id, revision) in work {
        kinds.push(kind);
        ids.push(id);
        revisions.push(revision.to_string());
    }
    (kinds, ids, revisions)
}

fn publish_if_pending(pending: bool, publish: impl FnOnce() -> Result<usize>) -> Result<usize> {
    if pending {
        publish()
    } else {
        Ok(0)
    }
}

impl Store {
    pub fn publish_statistics_updates(&self) -> Result<usize> {
        // An empty outbox is the common case. Do not acquire the global workflow
        // writer every statistics tick just to discover there is nothing to send.
        let pending = {
            let db = self.0.background("statistics")?;
            let pending: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM statistics_notifications)",
                [],
                |row| row.get(0),
            )?;
            pending
        };
        publish_if_pending(pending, || {
            let mut db = self.0.background("statistics")?;
            let tx = db.transaction()?;
            let notifications = tx
                .prepare(
                    "SELECT scope_kind,scope_id,updated_ms FROM statistics_notifications
            ORDER BY queued_ms,scope_kind,scope_id LIMIT 16 FOR UPDATE SKIP LOCKED",
                )?
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, u64>(2)?,
                    ))
                })?
                .collect::<pg::Result<Vec<_>>>()?;
            for (kind, id, updated) in &notifications {
                event(&tx, "statistics.updated", id.clone(), &Revision(*updated))?;
                tx.execute(
                    "DELETE FROM statistics_notifications WHERE scope_kind=$1 AND scope_id=$2",
                    params![kind, id],
                )?;
            }
            tx.commit()?;
            Ok(notifications.len())
        })
    }
}
