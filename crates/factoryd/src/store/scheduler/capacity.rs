//! Canonical transactional capacity and runner load.
use super::logic::reserves_slot;
use super::*;

const ADMISSION_NEEDED_SQL: &str = "SELECT EXISTS(SELECT 1 FROM tickets t
    WHERE t.project_id=$1 AND NOT t.draft
      AND factory_intent_lifecycle(t.status) IN ('backlog','ready','rework_queued')
      AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id))";

pub(super) fn capacity_for_pending_work<T>(
    pending: bool,
    load: impl FnOnce() -> Result<T>,
) -> Result<Option<T>> {
    if pending {
        load().map(Some)
    } else {
        Ok(None)
    }
}

pub(super) fn admission_needed(tx: &Transaction<'_>, project: ProjectId) -> Result<bool> {
    Ok(tx.query_row(ADMISSION_NEEDED_SQL, [project.to_string()], |r| r.get(0))?)
}

impl Store {
    pub(crate) fn refresh_capacity_projects(&self, changed: &[ProjectId]) -> Result<()> {
        let mut db = self.0.background("capacity")?;
        let tx = db.read_transaction()?;
        let projects = tx
            .prepare(
                "SELECT p.id,p.max_sessions,
            (SELECT count(*) FROM tickets t WHERE t.project_id=p.id
                AND t.status IN ('waiting_capacity','execution_waiting_capacity')
                AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id))
            FROM active_projects p WHERE p.id=ANY($1::text[])",
            )?
            .query_map(
                [changed.iter().map(ToString::to_string).collect::<Vec<_>>()],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, usize>(1)?,
                        r.get::<_, usize>(2)?,
                    ))
                },
            )?
            .collect::<pg::Result<Vec<_>>>()?;
        let mut projection = BTreeMap::new();
        for (project, limit, waiting) in projects {
            let project = project.parse().map_err(|_| StoreError::Internal)?;
            projection.insert(
                project,
                factory_protocol::ProjectCapacity {
                    occupied: capacity(&tx, project)?,
                    waiting,
                    limit,
                },
            );
        }
        tx.commit()?;
        drop(db);
        {
            let mut cache = self.4.lock().map_err(|_| StoreError::Internal)?;
            if publish_capacity(&mut cache.capacity, changed, &projection) {
                cache.desktop_generation = cache
                    .desktop_generation
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
            }
        }
        self.publish_desktop_observations()
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/store/scheduler/capacity_tests.rs"]
mod tests;

// Capacity is a property of the current assignment and outstanding commands,
// not the amount of historical intent data. Count a stream at most once.
// Deletion immediately releases logical capacity; native stop reconciliation
// remains independent and must not reserve a deleted intent's scheduling slot.
// Controller mappings only identify the current Orchestrator. Replaced
// controllers may still have uncertain commands: their role must also fence
// them out, without retiring, replaying or changing those executions.
pub(super) const CAPACITY_SQL: &str = "WITH live_commands AS MATERIALIZED (
    SELECT c.stream_id,
        bool_or(COALESCE(a.role,'') NOT IN ($2,'orchestrator')) AS execution,
        bool_or(COALESCE(a.role IN ($2,'orchestrator'),false)) AS controller,
        bool_or(NULLIF(c.intent_key,'') IS NOT NULL) AS intent_origin
    FROM commands c JOIN streams s ON s.id=c.stream_id
    LEFT JOIN command_agents a ON a.command_id=c.id
    WHERE c.state IN ('pending','accepted') AND ($1::text IS NULL OR s.project_id=$1)
    GROUP BY c.stream_id
    ), reservations AS MATERIALIZED (
    SELECT DISTINCT st.stream_id FROM stream_tickets st JOIN tickets t ON t.id=st.ticket_id
    LEFT JOIN live_commands live ON live.stream_id=st.stream_id
    WHERE ($1::text IS NULL OR t.project_id=$1)
        AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')
        AND NOT COALESCE(live.controller,false)
        AND NOT EXISTS(SELECT 1 FROM scheduler_runs r
            JOIN commands c ON c.id=COALESCE(r.agent_id,r.prepare_id)
            WHERE r.stream_id=st.stream_id AND (c.state IN ('failed','cancelled')
                OR (r.agent_id IS NOT NULL AND c.state='succeeded')))
    ), candidates AS (
    SELECT stream_id FROM live_commands WHERE execution
    UNION SELECT stream_id FROM reservations
    ), eligible AS (
     SELECT s.id,s.runner_id FROM candidates candidate JOIN streams s ON s.id=candidate.stream_id
    WHERE ($1::text IS NULL OR s.project_id=$1)
        AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=s.id)
        AND NOT EXISTS(SELECT 1 FROM orchestrators o WHERE o.stream_id=s.id)
        AND NOT EXISTS(SELECT 1 FROM supervisor_policies p WHERE p.stream_id=s.id)
         AND NOT EXISTS(SELECT 1 FROM validation_controllers v WHERE v.stream_id=s.id)
     ), active AS (
     SELECT s.id,s.runner_id,
         EXISTS(SELECT 1 FROM stream_tickets linked WHERE linked.stream_id=s.id) AS linked,
         EXISTS(SELECT 1 FROM stream_tickets linked WHERE linked.stream_id=s.id
             AND NOT EXISTS(SELECT 1 FROM deleted_intents deleted WHERE deleted.ticket_id=linked.ticket_id)) AS retained,
         COALESCE(live.intent_origin,false) AS intent_origin
     FROM eligible s LEFT JOIN live_commands live ON live.stream_id=s.id
     ) SELECT id,runner_id,linked,retained,intent_origin FROM active";

fn capacity_slots(
    tx: &Transaction<'_>,
    project: Option<ProjectId>,
) -> Result<Vec<(RunnerId, StreamId)>> {
    let rows = tx
        .prepare(CAPACITY_SQL)?
        .query_map(
            params![project.map(|id| id.to_string()), MERGER_ROLE],
            |row| {
                Ok((
                    row.get::<_, String>("runner_id")?,
                    row.get::<_, String>("id")?,
                    reserves_slot(
                        row.get("linked")?,
                        row.get("retained")?,
                        row.get("intent_origin")?,
                    ),
                ))
            },
        )?
        .collect::<pg::Result<Vec<_>>>()?;
    rows.into_iter()
        .filter(|(_, _, retained)| *retained)
        .map(|(runner, stream, _)| {
            Ok((
                runner.parse().map_err(|_| StoreError::Internal)?,
                stream.parse().map_err(|_| StoreError::Internal)?,
            ))
        })
        .collect()
}

/// Serialize only contenders for a NEW slot on the max_sessions setting.
/// NO KEY UPDATE remains compatible with foreign key checks on project_id.
/// Pending commands reserve a slot before delivery; a continuation of that
/// same stream reuses the reservation, rather than admitting a second session.
pub(in crate::store) fn capacity_available(
    tx: &Transaction<'_>,
    project: ProjectId,
    stream: Option<StreamId>,
) -> Result<bool> {
    if let Some(stream) = stream {
        let reserved = capacity_slots(tx, Some(project))?
            .iter()
            .any(|(_, id)| *id == stream);
        if reserved {
            return Ok(true);
        }
    }
    let limit: usize = tx.query_row(LOCK_CAPACITY, [project.to_string()], |r| r.get(0))?;
    let slots = capacity_slots(tx, Some(project))?;
    Ok(admission_for_slots(
        slots.iter().map(|(_, id)| *id),
        limit,
        stream,
    ))
}

pub(super) const LOCK_CAPACITY: &str =
    "SELECT max_sessions FROM projects WHERE id=$1 AND NOT deleted FOR NO KEY UPDATE";

pub(super) fn admission_for_slots(
    slots: impl IntoIterator<Item = StreamId>,
    limit: usize,
    stream: Option<StreamId>,
) -> bool {
    let mut active = 0;
    let mut reserved = false;
    for id in slots {
        active += 1;
        reserved |= stream == Some(id);
    }
    admit_capacity(active, limit, reserved)
}

pub(super) fn admit_capacity(active: usize, limit: usize, reserved: bool) -> bool {
    reserved || active < limit
}

pub(super) fn capacity(tx: &Transaction<'_>, project: ProjectId) -> Result<usize> {
    Ok(capacity_slots(tx, Some(project))?.len())
}

// Only executing chat turns supplement Intent occupancy, never idle chat roots.
pub(super) fn chat_load_sql() -> String {
    format!("SELECT s.runner_id,s.id,c.state='accepted' AS accepted,progress.phase,
        EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id AND q.state IN ('pending','rejected')) AS waiting
        FROM streams s JOIN directs d ON d.stream_id=s.id
        JOIN commands c ON c.stream_id=s.id
        LEFT JOIN command_agents a ON a.command_id=c.id
        LEFT JOIN command_progress progress ON progress.command_id=c.id
        WHERE c.kind='run_agent' AND ({})", super::desktop::CURRENT_RUNNER_WORK_SQL)
}

pub(super) fn runner_load(tx: &Transaction<'_>) -> Result<BTreeMap<RunnerId, logic::Load>> {
    let mut slots = Vec::new();
    // Same reservations as project admission, but across ALL projects.
    for (runner, stream) in capacity_slots(tx, None)? {
        slots.push((runner, stream, true));
    }
    for row in tx.prepare(&chat_load_sql())?.query_map([], |row| {
        Ok((
            row.get::<_, String>("runner_id")?,
            row.get::<_, String>("id")?,
            row.get::<_, bool>("accepted")?,
            row.get::<_, Option<String>>("phase")?,
            row.get::<_, bool>("waiting")?,
        ))
    })? {
        let (runner, stream, accepted, phase, waiting) = row?;
        if logic::working_chat(accepted, phase.as_deref(), waiting) {
            slots.push((
                runner.parse().map_err(|_| StoreError::Internal)?,
                stream.parse().map_err(|_| StoreError::Internal)?,
                false,
            ));
        }
    }
    Ok(logic::occupancy(slots))
}

fn publish_capacity(
    cache: &mut BTreeMap<ProjectId, factory_protocol::ProjectCapacity>,
    changed: &[ProjectId],
    projection: &BTreeMap<ProjectId, factory_protocol::ProjectCapacity>,
) -> bool {
    let mut different = false;
    for project in changed {
        match projection.get(project).copied() {
            Some(value) => {
                different |= cache.get(project) != Some(&value);
                cache.insert(*project, value);
            }
            None => different |= cache.remove(project).is_some(),
        }
    }
    different
}
