// Included in project_checks: durable Intent admission and publication policy.
pub(super) fn validation_required(current: bool, validated: bool, latest: Option<&str>) -> bool {
    current && !validated && latest.is_none()
}

pub(super) fn queue(db: &Transaction<'_>, integration: u64, commit: &str) -> Result<()> {
    // Different commits, integrations and runners lock the same durable tickets.
    let owners = db
        .prepare(
            "SELECT t.id FROM tickets t
        JOIN stream_memberships m ON m.ticket_id=t.id
        JOIN commands c ON c.stream_id=m.stream_id
        JOIN project_integrations i ON i.command_id=c.id
        WHERE i.sequence=$1 AND i.source LIKE 'intent/%'
        ORDER BY t.id FOR NO KEY UPDATE OF t",
        )?
        .query_map([integration], |r| r.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    if owners.is_empty() {
        return Ok(());
    }
    let existing = db
        .query_row(
            "SELECT id FROM project_integration_check_runs
        WHERE owner_integration=$1 ORDER BY sequence DESC LIMIT 1",
            [integration],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    if let Some(run) = existing {
        for ticket in owners {
            db.execute(
                "INSERT INTO project_intent_checks(ticket_id,run_id) VALUES($1,$2)
                ON CONFLICT(ticket_id) DO NOTHING",
                params![ticket, run],
            )?;
        }
        return Ok(());
    }
    let current = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_integrations
        WHERE sequence=$1 AND source LIKE 'intent/%' AND status='proposed' AND resolution_oid=$2)",
        params![integration, commit],
        |r| r.get::<_, bool>(0),
    )?;
    if !validation_required(current, integration_ready(db, integration, commit)?, None) {
        return Ok(());
    }
    let run = RequestId::new().to_string();
    db.execute(
        "INSERT INTO project_validation_runs(id,integration,commit_oid,state,started_ms,queued_ms)
        VALUES($1,$2,$3,'queued',$4,$4)",
        params![run, integration, commit, crate::unix_ms()],
    )?;
    for ticket in owners {
        db.execute(
            "INSERT INTO project_intent_checks(ticket_id,run_id) VALUES($1,$2)",
            params![ticket, run],
        )?;
    }
    db.query_row(
        "SELECT pg_notify('factory_events',
        (current_schemas(false))[array_length(current_schemas(false),1)])",
        [],
        |_| Ok(()),
    )?;
    Ok(())
}

// An integration gate, not a relabeling of a failed check as success. The
// original commit/result remain immutable in the validation journal.
pub(super) const INTEGRATION_READY: &str = "SELECT $2::text IS NOT NULL AND (
    EXISTS(SELECT 1 FROM project_integrations WHERE sequence=$1 AND source NOT LIKE 'intent/%')
    OR (EXISTS(SELECT 1 FROM project_integration_check_runs WHERE owner_integration=$1)
        AND NOT EXISTS(SELECT 1 FROM project_integration_check_runs v
            LEFT JOIN commands repair ON repair.id=v.repair_command
            WHERE v.owner_integration=$1 AND v.state<>'succeeded'
            AND NOT (v.state IN ('failed','script_error','interrupted')
                AND v.repair_applied AND COALESCE(repair.state='succeeded',false)))))";

pub(super) const CANDIDATE_NEEDS_VALIDATION: &str = "SELECT $2::text IS NOT NULL
    AND EXISTS(SELECT 1 FROM project_integrations WHERE sequence=$1 AND source LIKE 'intent/%')
    AND NOT EXISTS(SELECT 1 FROM project_integration_check_runs WHERE owner_integration=$1)";

pub(super) fn integration_ready(db: &Connection, integration: u64, commit: &str) -> Result<bool> {
    let intent: bool = db.query_row(
        "SELECT source LIKE 'intent/%' FROM project_integrations
        WHERE sequence=$1 AND $2::text IS NOT NULL",
        params![integration, commit],
        |r| r.get(0),
    )?;
    if !intent {
        return Ok(true);
    }
    let runs = db.prepare("SELECT v.state,v.repair_applied AND COALESCE(repair.state='succeeded',false)
        FROM project_integration_check_runs v LEFT JOIN commands repair ON repair.id=v.repair_command
        WHERE v.owner_integration=$1")?
        .query_map([integration],|r|Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    Ok(!runs.is_empty()
        && runs
            .iter()
            .all(|(state, repaired)| check_allows_integration(state, *repaired)))
}
