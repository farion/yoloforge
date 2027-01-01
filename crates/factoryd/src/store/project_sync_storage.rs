//! Typed primary Git-sync storage. Runtime queries never reconstruct JSON.
use super::*;
use factory_protocol::project_sync as wire;
use std::collections::{BTreeMap, BTreeSet};

mod blockers;
mod delays;
pub(super) use blockers::{apply_integration_blocker, integration_blockers};
pub(super) use delays::sync_delays;

pub(super) fn query(
    db: &Connection,
    suffix: &str,
    values: impl pg::Params,
) -> Result<BTreeMap<ProjectId, wire::State>> {
    let mut states = query_base(db, suffix, values)?;
    if !states.is_empty() {
        activity(db, &mut states)?;
    }
    Ok(states)
}

pub(super) fn query_base(
    db: &Connection,
    suffix: &str,
    values: impl pg::Params,
) -> Result<BTreeMap<ProjectId, wire::State>> {
    // Independent child sets share one statement snapshot. UNION ALL avoids
    // multiplying sources by runners; LEFT JOIN keeps newly created projects.
    let mut statement=db.prepare(&format!("SELECT p.project_id,p.head,p.revision::text,p.bootstrap_ms::text,
        child.source_key,child.observed_oid,child.replaced_oid,child.runner_key,child.blocked_reason,
        child.repair_request,child.oid
        FROM project_sync p LEFT JOIN LATERAL (
            SELECT source_key,observed_oid,replaced_oid,NULL::text AS runner_key,NULL::text AS blocked_reason,
                NULL::text AS repair_request,NULL::text AS oid,NULL::bigint AS position
            FROM active_sync_sources WHERE project_id=p.project_id
            UNION ALL
            SELECT NULL,NULL,NULL,runner_key,blocked_reason,repair_request,NULL,NULL
            FROM active_sync_runner_state WHERE project_id=p.project_id
            UNION ALL
            SELECT NULL,NULL,NULL,NULL,NULL,NULL,oid,position
            FROM project_sync_conflicts WHERE project_id=p.project_id
        ) child ON true {suffix} ORDER BY p.project_id,child.position"))?;
    let mut states = BTreeMap::new();
    for row in statement.query_map(values, |row| {
        let project = row
            .get::<_, String>(0)?
            .parse::<ProjectId>()
            .map_err(|_| pg::Error::Conversion)?;
        let state = match states.entry(project) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => entry.insert(wire::State {
                head: row.get(1)?,
                revision: row
                    .get::<_, String>(2)?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                bootstrap_ms: row
                    .get::<_, String>(3)?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                ..Default::default()
            }),
        };
        if let Some(key) = row.get::<_, Option<String>>(4)? {
            if let Some(oid) = row.get(5)? {
                state.observed.insert(key.clone(), oid);
            }
            if let Some(oid) = row.get(6)? {
                state.replace.insert(key, oid);
            }
        }
        if let Some(key) = row.get::<_, Option<String>>(7)? {
            if let Some(reason) = row.get(8)? {
                state.blocked.insert(key.clone(), reason);
            }
            if let Some(request) = row.get::<_, Option<String>>(9)? {
                state
                    .repairs
                    .insert(key, request.parse().map_err(|_| pg::Error::Conversion)?);
            }
        }
        if let Some(oid) = row.get(10)? {
            state.conflict.push(oid);
        }
        Ok(())
    })? {
        row?;
    }
    Ok(states)
}

pub(super) fn requires_input(db: &Connection, project: ProjectId) -> Result<bool> {
    let blockers = integration_blockers(db, project)?;
    if blockers
        .values()
        .flatten()
        .any(|code| super::factory_merger::blocker_requires_input(code))
    {
        return Ok(true);
    }
    let needs_merger: bool = db.query_row(
        &format!(
            "SELECT EXISTS(SELECT 1 FROM project_integrations i WHERE i.project_id=$1
            AND (i.status='conflict' OR ({})))",
            super::project_integrations::FAILED_CANDIDATE
        ),
        [project.to_string()],
        |row| row.get(0),
    )?;
    if needs_merger {
        let available =
            super::models::role_selection(db, project, MERGER_ROLE).and_then(|selection| {
                if let Some(model) = &selection {
                    super::models::require_available(db, model)?;
                }
                Ok(selection.is_some())
            });
        return match available {
            Ok(available) => Ok(!available),
            Err(StoreError::Invalid(_)) => Ok(true),
            Err(error) => Err(error),
        };
    }
    Ok(false)
}

fn activity(db: &Connection, states: &mut BTreeMap<ProjectId, wire::State>) -> Result<()> {
    let keys = states.keys().map(ToString::to_string).collect::<Vec<_>>();
    let now = super::super::unix_ms();
    let mut statement=db.prepare("SELECT i.project_id,COUNT(*),
            bool_or(i.processing_until_ms>$2 OR
                (c.state='accepted' AND ce.command_id IS NOT NULL AND ce.blocker IS NULL)
                OR (p.state='accepted' AND pe.command_id IS NOT NULL AND pe.blocker IS NULL)),
            bool_or(i.processing_failed OR ce.blocker IS NOT NULL OR pe.blocker IS NOT NULL
                OR (i.status='conflict' AND (c.state IS NOT DISTINCT FROM 'failed' OR p.state IS NOT DISTINCT FROM 'failed'))
                OR (i.status<>'integrated' AND c.id IS NOT NULL AND ce.command_id IS NULL)),
            i.source LIKE 'intent/%'
            FROM project_integrations i LEFT JOIN commands c ON c.id=i.merger_command
            LEFT JOIN commands p ON p.id=i.merger_prepare
            LEFT JOIN factory_merger_executions ce ON ce.command_id=c.id
            LEFT JOIN factory_merger_executions pe ON pe.command_id=p.id
            WHERE i.project_id=ANY($1::text[]) AND i.status<>'integrated'
            GROUP BY i.project_id,(i.source LIKE 'intent/%')")?;
    for row in statement.query_map(params![keys.clone(), now], |r| {
        Ok((
            r.get::<_, String>(0)?,
            wire::IntegrationActivity {
                waiting: r.get(1)?,
                working: r.get::<_, Option<bool>>(2)?.unwrap_or(false),
                blocked: r.get(3)?,
                ..Default::default()
            },
            r.get::<_, bool>(4)?,
        ))
    })? {
        let (id, activity, intent) = row?;
        add_sync_integration_activity(selected(states, &id)?, intent, activity);
    }
    let mut statement=db.prepare("SELECT m.project_id,
            ((c.state='accepted' AND ce.command_id IS NOT NULL AND ce.blocker IS NULL)
                OR (p.state='accepted' AND pe.command_id IS NOT NULL AND pe.blocker IS NULL)),
            (ce.blocker IS NOT NULL OR pe.blocker IS NOT NULL OR c.state IS NOT DISTINCT FROM 'failed'
                OR (ce.command_id IS NULL AND pe.command_id IS NULL))
            FROM project_mergers m
            LEFT JOIN commands c ON c.id=m.command_id JOIN commands p ON p.id=m.prepare_id
            LEFT JOIN factory_merger_executions ce ON ce.command_id=c.id
            LEFT JOIN factory_merger_executions pe ON pe.command_id=p.id
            WHERE m.project_id=ANY($1::text[]) AND (c.state IN ('pending','accepted','failed') OR p.state IN ('pending','accepted'))")?;
    for row in statement.query_map([keys.clone()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<bool>>(1)?.unwrap_or(false),
            r.get::<_, bool>(2)?,
        ))
    })? {
        let (id, working, blocked) = row?;
        add_integrator_activity(selected(states, &id)?, 1, working, blocked);
    }
    let mut statement=db.prepare("SELECT project_id,COUNT(*),bool_or(blocker IS NOT NULL AND blocker<>'busy') FROM project_merger_prompts
            WHERE project_id=ANY($1::text[]) AND command_id IS NULL GROUP BY project_id")?;
    for row in statement.query_map([keys.clone()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, u64>(1)?,
            r.get::<_, bool>(2)?,
        ))
    })? {
        let (id, count, blocked) = row?;
        add_integrator_activity(selected(states, &id)?, count, false, blocked);
    }
    // Only transport presence establishes an active desktop. An unchanged
    // Git receipt neither disconnects a live GUI nor keeps a closed one online.
    let mut statement = db.prepare(LOCAL_ACTIVITY)?;
    for row in statement.query_map(
        activity_values(keys, db.connected_sync_desktops(), now),
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                wire::LocalTargetActivity {
                    waiting: r.get(1)?,
                    working: r.get(2)?,
                    blocked: r.get(3)?,
                    local_changes: r.get(4)?,
                },
            ))
        },
    )? {
        let (id, activity) = row?;
        selected(states, &id)?.local_targets = activity;
    }
    Ok(())
}

// Intent validation and repair are not checkout synchronization. Any shared
// resource dependency must be reported for the affected sync, not inferred from
// simultaneous Intent work or a validation outcome.
fn add_sync_integration_activity(
    state: &mut wire::State,
    intent: bool,
    activity: wire::IntegrationActivity,
) {
    if intent {
        return;
    }
    state.integration.waiting += activity.waiting;
    state.integration.working |= activity.working;
    state.integration.blocked |= activity.blocked;
}

// General jobs and free prompts have no candidate adoption to confirm.
// Keep their metadata available to the Integrator, never to sync consumers.
fn add_integrator_activity(state: &mut wire::State, waiting: u64, working: bool, blocked: bool) {
    state.integrator.waiting += waiting;
    state.integrator.working |= working;
    state.integrator.blocked |= blocked;
}

fn selected<'a>(
    states: &'a mut BTreeMap<ProjectId, wire::State>,
    project: &str,
) -> Result<&'a mut wire::State> {
    let project = project.parse().map_err(|_| StoreError::Internal)?;
    states.get_mut(&project).ok_or(StoreError::Internal)
}

/// Header and relationships must change in the caller's existing transaction.
pub(super) fn save(tx: &Transaction<'_>, id: ProjectId, state: &wire::State) -> Result<()> {
    if tx.execute("INSERT INTO project_sync(project_id,head,revision,bootstrap_ms) VALUES($1,$2,$3,$4)
        ON CONFLICT(project_id) DO UPDATE SET head=EXCLUDED.head,revision=EXCLUDED.revision,bootstrap_ms=EXCLUDED.bootstrap_ms
        WHERE project_sync.revision=EXCLUDED.revision-1",
        params![id.to_string(),state.head,state.revision,state.bootstrap_ms])?!=1 {
        return Err(StoreError::WorkConflict);
    }
    tx.execute(
        "DELETE FROM project_sync_sources WHERE project_id=$1",
        [id.to_string()],
    )?;
    let sources = state
        .observed
        .keys()
        .chain(state.replace.keys())
        .collect::<BTreeSet<_>>();
    for source in sources {
        tx.execute(
            "INSERT INTO project_sync_sources(project_id,source_key,observed_oid,replaced_oid)
            VALUES($1,$2,$3,$4)",
            params![
                id.to_string(),
                source,
                state.observed.get(source),
                state.replace.get(source)
            ],
        )?;
    }
    tx.execute(
        "DELETE FROM project_sync_conflicts WHERE project_id=$1",
        [id.to_string()],
    )?;
    for (position, oid) in state.conflict.iter().enumerate() {
        tx.execute(
            "INSERT INTO project_sync_conflicts(project_id,position,oid) VALUES($1,$2,$3)",
            params![id.to_string(), position, oid],
        )?;
    }
    tx.execute(
        "DELETE FROM project_sync_runner_state WHERE project_id=$1",
        [id.to_string()],
    )?;
    let runners = state
        .blocked
        .keys()
        .chain(state.repairs.keys())
        .collect::<BTreeSet<_>>();
    for runner in runners {
        tx.execute("INSERT INTO project_sync_runner_state(project_id,runner_key,blocked_reason,repair_request)
            VALUES($1,$2,$3,$4)",params![id.to_string(),runner,state.blocked.get(runner),
                state.repairs.get(runner).map(ToString::to_string)])?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/project_sync_storage/tests.rs"]
mod tests;

const LOCAL_ACTIVITY: &str =
    "SELECT t.project_id,COUNT(*) FILTER(WHERE t.commit_oid IS DISTINCT FROM s.head),
            bool_or(t.phase='syncing'),
            bool_or(t.phase='unavailable'),bool_or(t.phase='local_changes')
            FROM (SELECT project_id,commit_oid,phase FROM project_local_targets
                WHERE desktop_id=ANY($2::text[])
                UNION ALL SELECT t.project_id,t.commit_oid,t.phase FROM active_runner_checkouts t
                    JOIN automatic_runner_contacts r ON r.runner_id=t.runner_id
                    WHERE r.seen_ms >= $3) t
            JOIN project_sync s ON s.project_id=t.project_id
            WHERE t.project_id=ANY($1::text[]) GROUP BY t.project_id";

fn activity_values(projects: Vec<String>, desktops: Vec<String>, now: u64) -> Vec<pg::Value> {
    params![
        projects,
        desktops,
        now.saturating_sub(factory_core::RUNNER_LEASE_MS)
    ]
}
