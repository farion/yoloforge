use super::*;
use factory_protocol::project_checks as wire;

const LEASE: u64 = 30_000;

// Any connected, capable Runner may pull the pinned candidate.
const CLAIM_CHECK: &str = "SELECT v.id,i.project_id,v.commit_oid,p.base_branch FROM project_validation_runs v
    JOIN project_integrations i ON i.sequence=v.integration JOIN active_projects p ON p.id=i.project_id
    WHERE v.state='queued' AND NOT p.paused AND i.status='proposed' AND i.resolution_oid=v.commit_oid
    ORDER BY v.started_ms,v.sequence LIMIT 1 FOR UPDATE OF v SKIP LOCKED";

fn check_readiness_sql() -> String {
    let candidate = CLAIM_CHECK
        .strip_suffix(" FOR UPDATE OF v SKIP LOCKED")
        .expect("Validation claim locking clause");
    format!("WITH candidate AS ({candidate}) SELECT
        EXISTS(SELECT 1 FROM project_validation_runs WHERE state='running' AND lease_until<$1),
        (SELECT min(lease_until+1) FROM project_validation_runs WHERE state='running' AND lease_until>=$1),
        c.project_id,v.queued_ms FROM (SELECT 1) anchor LEFT JOIN candidate c ON true
        LEFT JOIN project_validation_runs v ON v.id=c.id")
}

// Prefer a free, demonstrably faster validator during the initial queue wake.
// The absolute deadline also covers a missed wake or a stale presence lease.
const PREFERENCE_MS: u64 = 750;
fn validation_ready(
    now: u64,
    queued: u64,
    deadline: Option<u64>,
    own: Option<u64>,
    best: Option<u64>,
) -> (bool, Option<u64>) {
    let until = queued.saturating_add(PREFERENCE_MS);
    if now < until
        && best.is_some_and(|fast| own.is_none_or(|ms| ms > fast.saturating_add(PREFERENCE_MS)))
    {
        return (false, Some(deadline.map_or(until, |due| due.min(until))));
    }
    (true, deadline)
}

const VALIDATOR_TIMES:&str="WITH speeds AS (
    SELECT live.runner_id,percentile_disc(0.5) WITHIN GROUP (ORDER BY recent.duration) AS duration
    FROM live_automatic_runners live CROSS JOIN LATERAL (
        SELECT v.finished_ms-v.started_ms AS duration FROM project_validation_runs v
        JOIN project_integrations i ON i.sequence=v.integration
        WHERE v.runner_id=live.runner_id AND i.project_id=$1 AND v.state='succeeded'
            AND v.finished_ms>=v.started_ms ORDER BY v.sequence DESC LIMIT 3
    ) recent WHERE live.seen_ms>=$2 AND NOT EXISTS(
        SELECT 1 FROM runner_identities r WHERE r.id=live.runner_id AND (r.removed OR r.no_intents))
        AND NOT EXISTS(
        SELECT 1 FROM project_validation_runs busy WHERE busy.runner_id=live.runner_id AND busy.state='running')
    GROUP BY live.runner_id
) SELECT min(duration) FILTER(WHERE runner_id=$3),min(duration) FROM speeds";

fn claim_ready_check<T>(
    ready: bool,
    deadline: Option<u64>,
    claim: impl FnOnce() -> Result<Option<T>>,
) -> Result<(Option<T>, Option<u64>)> {
    if ready {
        Ok((claim()?, deadline))
    } else {
        Ok((None, deadline))
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/project_checks/support/stateless_empty_validation_queue_never_takes_a_writer_and_keeps_real_lease_deadlines.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/project_checks/support/stateless_project_validation_is_independent_of_checkout_placement_and_intent_capacity.rs"));

/// Read the same script the Runner executes, from the immutable Factory head.
/// A failed Git read must not be reported as a missing script.
pub(super) fn validation_script(repository: &std::path::Path, head: &str) -> Option<bool> {
    if !valid_git_oid(head) {
        return None;
    }
    let listing =
        super::read_observations::git_output(repository, &["ls-tree", head, "--", wire::SCRIPT])?;
    Some(listing.lines().any(|entry| {
        entry.split_once('\t').is_some_and(|(object, path)| {
            path == wire::SCRIPT
                && (object.starts_with("100644 blob ") || object.starts_with("100755 blob "))
        })
    }))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/project_checks/support/stateless_validate_script_presence_comes_from_the_requested_commit_not_working_files.rs"));

fn chat_validation_reader(runner: RunnerId, command: &RunnerCommand, owner: &Workstream) -> bool {
    command.runner_id == runner
        && owner.runner_id == runner
        && command.stream_id == owner.id
        && command.ownership_epoch == owner.ownership_epoch
        && command.state == CommandState::Accepted
        && command.kind == CommandKind::RunAgent
        && command
            .agent_spec
            .as_ref()
            .is_some_and(|spec| spec.role == factory_protocol::directs::ROLE)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/project_checks/support/stateless_chat_validation_history_is_bound_to_the_active_owned_command.rs"));

fn append_output(log: &mut Vec<u8>, input: &wire::Update) -> Result<bool> {
    let offset = usize::try_from(input.offset).map_err(|_| StoreError::WorkConflict)?;
    if offset > log.len() {
        return Err(StoreError::WorkConflict);
    }
    if offset < log.len() {
        let end = offset
            .checked_add(input.log.len())
            .ok_or(StoreError::WorkConflict)?;
        if log.get(offset..end) != Some(input.log.as_bytes()) {
            return Err(StoreError::WorkConflict);
        }
        return Ok(false);
    }
    log.extend_from_slice(input.log.as_bytes());
    Ok(true)
}

// Compatibility for Runner versions that encoded transport loss as script exit 2.
// Match only our exact generated diagnostic, never arbitrary validator output.
fn legacy_lease_interruption(state: &str, exit: Option<i32>, log: &[u8]) -> bool {
    state == "script_error"
        && exit == Some(2)
        && [
            "Runner validation lease could not be renewed; execution stopped",
            "Validation ownership expired; stop this execution",
            "Factory unavailable; validation stopped without publishing success",
        ]
        .iter()
        .any(|message| {
            log.ends_with(format!("\nValidation execution error: {message}\n").as_bytes())
        })
}

// The orchestration deadline must consume expired leases even when no
// runner is connected. Claim and deadline share the same atomic state fence.
pub(super) fn expire_leases(db: &Transaction<'_>, project: Option<ProjectId>) -> Result<()> {
    interrupt_checks(db, &expired_lease_scope(project), [crate::unix_ms()])
}

fn expired_lease_scope(project: Option<ProjectId>) -> String {
    let scope = crate::background::project_scope(project, "i.project_id");
    format!("{scope} AND v.lease_until<$1")
}

pub(super) fn interrupt_runner(db: &Transaction<'_>, runner: RunnerId) -> Result<()> {
    interrupt_checks(
        db,
        "v.runner_id=$2",
        params![crate::unix_ms(), runner.to_string()],
    )
}

fn interrupt_checks(db: &Transaction<'_>, scope: &str, values: impl pg::Params) -> Result<()> {
    let expired = db
        .prepare(&format!(
            "UPDATE project_validation_runs v SET state='interrupted',finished_ms=$1
        FROM project_integrations i WHERE i.sequence=v.integration AND {scope}
        AND v.state='running' RETURNING v.integration,v.commit_oid"
        ))?
        .query_map(values, |r| {
            Ok((r.get::<_, u64>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    for (integration, commit) in expired {
        queue(db, integration, &commit)?;
    }
    Ok(())
}

pub(super) fn recover_lease_interruptions(
    db: &Transaction<'_>,
    project: Option<ProjectId>,
) -> Result<()> {
    let scope = crate::background::project_scope(project, "i.project_id");
    let rows=db.prepare(&format!("SELECT v.id,i.sequence,i.project_id,v.commit_oid,v.state,v.exit_code,v.log_utf8,
            i.merger_command
        FROM project_integrations i JOIN active_projects p ON p.id=i.project_id
        JOIN LATERAL (SELECT * FROM project_validation_runs v WHERE v.integration=i.sequence
            AND v.commit_oid=i.resolution_oid ORDER BY v.sequence DESC LIMIT 1) v ON true
        WHERE {scope} AND NOT p.paused AND i.status IN ('proposed','conflict') AND v.state='script_error'
            AND v.exit_code=2 AND position($1::bytea IN v.log_utf8)>0
        ORDER BY i.sequence LIMIT 16 FOR UPDATE OF i SKIP LOCKED"))?
        .query_map([b"\nValidation execution error: ".as_slice()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u64>(1)?,r.get::<_,String>(2)?,
            r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,Option<i32>>(5)?,
            r.get::<_,Vec<u8>>(6)?,r.get::<_,Option<String>>(7)?)))?.collect::<pg::Result<Vec<_>>>()?;
    for (run, integration, project, commit, state, exit, log, repair) in rows {
        if !legacy_lease_interruption(&state, exit, &log) {
            continue;
        }
        if let Some(repair) = repair {
            // Never interrupt a native repair turn or replay an attempted prompt.
            let safe: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM commands c
                JOIN factory_merger_executions e ON e.command_id=c.id
                WHERE c.id=$1 AND c.runner_id=$2 AND c.state='pending'
                    AND NOT e.prompt_attempted AND NOT e.prompt_admitted)",
                params![repair, super::factory_merger::actor().to_string()],
                |r| r.get(0),
            )?;
            if !safe {
                continue;
            }
            db.query_row(
                "SELECT id FROM commands WHERE id=$1 FOR UPDATE",
                [&repair],
                |r| r.get::<_, String>(0),
            )?;
            let mut command = super::command_storage::load(
                db,
                repair.parse().map_err(|_| StoreError::Internal)?,
            )?;
            if command.state != CommandState::Pending {
                continue;
            }
            let progress=AgentProgress {session_id:command.session_id(),message_id:agent_message_id(command.id),
                phase:AgentPhase::Failed,summary:"Reparatur vor dem Start beendet: Die Runner-Verbindung brach ab, nicht das Projektskript. Die Factory wiederholt die Prüfung automatisch.".into()};
            command.state = CommandState::Failed;
            command.agent_progress = Some(progress.clone());
            command.result = Some(CommandOutput::Agent { agent: progress });
            super::work::save_command(db, &command, "failed")?;
            let mut owner = super::work::stream(db, command.stream_id)?;
            super::work::save_stream(db, &mut owner, StreamState::Blocked)?;
        }
        db.execute(
            "UPDATE project_validation_runs SET state='interrupted',exit_code=NULL WHERE id=$1",
            [run],
        )?;
        db.execute(
            "UPDATE project_integrations SET status='proposed',merger_prepare=NULL,
            merger_command=NULL,retry_after_ms=0 WHERE sequence=$1",
            [integration],
        )?;
        queue(db, integration, &commit)?;
        super::sync_targets::changed(db, project.parse().map_err(|_| StoreError::Internal)?)?;
    }
    Ok(())
}

fn validation_required(current: bool, validated: bool, latest: Option<&str>) -> bool {
    current && !validated && matches!(latest, None | Some("interrupted"))
}

pub(super) fn queue(db: &Transaction<'_>, integration: u64, commit: &str) -> Result<()> {
    let (current,latest)=db.query_row("SELECT
        EXISTS(SELECT 1 FROM project_integrations WHERE sequence=$1 AND status='proposed' AND resolution_oid=$2),
        (SELECT v.state FROM project_validation_runs v
            JOIN project_integrations checked ON checked.sequence=v.integration
            JOIN project_integrations owner ON owner.project_id=checked.project_id
            WHERE owner.sequence=$1 AND v.commit_oid=$2 ORDER BY v.sequence DESC LIMIT 1)",
        params![integration,commit],|r|Ok((r.get::<_,bool>(0)?,r.get::<_,Option<String>>(1)?)))?;
    if !validation_required(
        current,
        succeeded(db, integration, commit)?,
        latest.as_deref(),
    ) {
        return Ok(());
    }
    let inserted=db.execute("INSERT INTO project_validation_runs(id,integration,commit_oid,state,started_ms,queued_ms)
        VALUES($1,$2,$3,'queued',$4,$4)
        ON CONFLICT(integration,commit_oid) WHERE state IN ('queued','running','succeeded') DO NOTHING",
        params![RequestId::new().to_string(),integration,commit,crate::unix_ms()])?;
    if inserted > 0 {
        // Existing committed invalidation transport; no synthetic workflow
        // event and no timer are needed to admit a newly queued validation.
        db.query_row(
            "SELECT pg_notify('factory_events',
            (current_schemas(false))[array_length(current_schemas(false),1)])",
            [],
            |_| Ok(()),
        )?;
    }
    Ok(())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/project_checks/support/stateless_shared_candidate_validation_has_one_run_and_only_interruptions_are_repeated.rs"));

// Validation belongs to the immutable candidate, not to the submission that
// happened to introduce it. Reuse its latest completed result within this
// project; a later failure invalidates an earlier success. Keep the original
// run and log rather than manufacturing duplicate successful runs.
pub(super) const CANDIDATE_SUCCEEDED: &str = "SELECT COALESCE((SELECT v.state='succeeded'
    FROM project_integrations candidate
    JOIN project_integrations checked ON checked.project_id=candidate.project_id
    JOIN project_validation_runs v ON v.integration=checked.sequence
    WHERE candidate.sequence=$1 AND v.commit_oid=$2
        AND v.state IN ('succeeded','failed','script_error')
    ORDER BY v.sequence DESC LIMIT 1),false)";

// A proposal without a validation must be executable too. Otherwise the
// scheduler waits forever for a success from a run it never queued.
pub(super) const CANDIDATE_NEEDS_VALIDATION: &str = "SELECT COALESCE((SELECT v.state='interrupted'
    FROM project_integrations candidate
    JOIN project_integrations checked ON checked.project_id=candidate.project_id
    JOIN project_validation_runs v ON v.integration=checked.sequence
    WHERE candidate.sequence=$1 AND v.commit_oid=$2
    ORDER BY v.sequence DESC LIMIT 1),true)";

pub(super) fn succeeded(db: &Connection, integration: u64, commit: &str) -> Result<bool> {
    Ok(
        db.query_row(CANDIDATE_SUCCEEDED, params![integration, commit], |r| {
            r.get(0)
        })?,
    )
}

pub(super) fn runs(db: &Connection, project: ProjectId) -> Result<Vec<wire::Run>> {
    runs_matching(db, project, None, true, None, None, None)
}

pub(super) fn runs_metadata(
    db: &Connection,
    project: ProjectId,
    through: Option<u64>,
) -> Result<Vec<wire::Run>> {
    runs_matching(db, project, None, false, through, None, None)
}

pub(super) fn integration_runs_metadata(
    db: &Connection,
    project: ProjectId,
    ids: &[String],
) -> Result<Vec<wire::Run>> {
    runs_matching(db, project, None, false, None, None, Some(ids))
}

fn runs_matching(
    db: &Connection,
    project: ProjectId,
    run: Option<RequestId>,
    detail: bool,
    through: Option<u64>,
    before: Option<RequestId>,
    integrations: Option<&[String]>,
) -> Result<Vec<wire::Run>> {
    // Keep an indexable equality for historical timelines even when PostgreSQL
    // switches this frequently reused statement to a generic plan.
    let mut values = params![
        project.to_string(),
        run.map(|id| id.to_string()),
        detail,
        through,
        before.map(|id| id.to_string())
    ];
    let (outer, scope, order) = if let Some(ids) = integrations {
        values.extend(params![ids.to_vec()]);
        (
            "SELECT runs.* FROM unnest($6::text[]) batch(id) CROSS JOIN LATERAL (",
            "AND v.integration=batch.id::bigint",
            ") runs ORDER BY runs.integration,runs.sequence DESC",
        )
    } else {
        ("", "", "")
    };
    let rows=db.prepare(&format!("{outer} SELECT v.id,v.integration,v.commit_oid,v.state,v.runner_id,v.started_ms,
        v.finished_ms,v.exit_code,CASE WHEN $3 THEN v.log_utf8 ELSE ''::bytea END,d.direct_id,v.repair_command,v.engineer_command,
        (i.status='integrated' OR EXISTS(SELECT 1 FROM project_validation_runs newer
            WHERE newer.integration=v.integration AND newer.sequence>v.sequence)),v.queued_ms,v.sequence
        FROM project_validation_runs v JOIN project_integrations i ON i.sequence=v.integration
        LEFT JOIN release_agents d ON d.project_id=i.project_id AND v.engineer_command IS NOT NULL
          WHERE i.project_id=$1 AND ($2::text IS NULL OR v.id=$2)
            AND ($4::numeric IS NULL OR v.state IN ('queued','running') OR COALESCE(v.finished_ms,v.started_ms)>$4)
             AND ($5::text IS NULL OR v.sequence<(SELECT sequence FROM project_validation_runs WHERE id=$5))
             {scope}
          ORDER BY v.sequence DESC LIMIT 32 {order}"))?
          .query_map(values,|r| {
            let state:String=r.get(3)?;
            let engineer:Option<String>=r.get(9)?;
            let repair:Option<String>=r.get(10)?;
            let script_repair:Option<String>=r.get(11)?;
            let superseded:bool=r.get(12)?;
            let next_action=match state.as_str() {
                "failed"|"script_error"|"interrupted" if superseded=>"rechecked",
                "queued"=>"waiting_runner",
                "running"=>"running",
                "succeeded"=>"validated",
                "failed"|"script_error" if repair.is_some() && script_repair.is_some()=>"repair_integration",
                "failed"|"script_error" if repair.is_some()=>"repair_product",
                 "failed"|"script_error"=>"validation_failed",
                "interrupted"=>"runner_reconnect",
                _=>"diagnosing",
            }.to_owned();
            Ok(wire::Run {id:r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                integration:r.get(1)?,project,commit:r.get(2)?,state,
                runner:r.get::<_,Option<String>>(4)?.map(|s|s.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
                 started_ms:r.get(5)?,queued_ms:r.get(13)?,finished_ms:r.get(6)?,exit_code:r.get(7)?,
                log:String::from_utf8_lossy(&r.get::<_,Vec<u8>>(8)?).into_owned(),
                engineer:engineer.map(|s|s.parse().map_err(|_|pg::Error::Conversion)).transpose()?,next_action})
        })?.collect::<pg::Result<Vec<_>>>()?;
    Ok(rows)
}

pub(super) fn request_release_repair(
    db: &Transaction<'_>,
    project: ProjectId,
    release: RequestId,
) -> Result<()> {
    let product: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_releases
        WHERE id=$1 AND project_id=$2 AND status='failed' AND failure_kind='product')",
        params![release.to_string(), project.to_string()],
        |r| r.get(0),
    )?;
    if !product {
        return Ok(());
    }
    record_handoff(db, project, "release_failed", Some(release), None)?;
    db.execute("INSERT INTO project_engineer_requests(project_id,reason_utf8,validation_run,release_id,requested_ms)
        VALUES($1,NULL,NULL,$2,$3) ON CONFLICT(project_id) DO UPDATE SET reason_utf8=excluded.reason_utf8,
        validation_run=excluded.validation_run,release_id=excluded.release_id,
         requested_ms=excluded.requested_ms,
         command_id=CASE WHEN project_engineer_requests.release_id IS NOT DISTINCT FROM excluded.release_id
             AND project_engineer_requests.validation_run IS NOT DISTINCT FROM excluded.validation_run
             THEN project_engineer_requests.command_id ELSE NULL END",
        release_request(project,release,crate::unix_ms()))?;
    Ok(())
}

pub(super) fn record_handoff(
    db: &Transaction<'_>,
    project: ProjectId,
    reason: &str,
    release: Option<RequestId>,
    integration: Option<u64>,
) -> Result<()> {
    db.execute(
        "INSERT INTO project_handoffs(project_id,at_ms,reason,release_id,integration)
        VALUES($1,$2,$3,$4,$5)",
        params![
            project.to_string(),
            crate::unix_ms(),
            reason,
            release.map(|id| id.to_string()),
            integration
        ],
    )?;
    Ok(())
}

pub(super) fn handoffs(
    db: &Connection,
    project: ProjectId,
    include_releases: bool,
) -> Result<Vec<wire::Handoff>> {
    handoffs_matching(db, project, include_releases, None)
}

pub(super) fn integration_handoffs(
    db: &Connection,
    project: ProjectId,
    ids: &[String],
) -> Result<Vec<wire::Handoff>> {
    handoffs_matching(db, project, false, Some(ids))
}

fn handoffs_matching(
    db: &Connection,
    project: ProjectId,
    include_releases: bool,
    integrations: Option<&[String]>,
) -> Result<Vec<wire::Handoff>> {
    use wire::HandoffReason::*;
    let mut values = params![project.to_string(), include_releases];
    let (outer, scope, order) = if let Some(ids) = integrations {
        values.extend(params![ids.to_vec()]);
        (
            "SELECT h.* FROM unnest($3::text[]) batch(id) CROSS JOIN LATERAL (",
            "AND integration=batch.id::bigint",
            ") h ORDER BY h.integration,h.sequence DESC",
        )
    } else {
        ("", "", "")
    };
    Ok(db
        .prepare(&format!(
            "{outer} SELECT sequence,at_ms,reason,release_id,integration FROM project_handoffs
        WHERE project_id=$1 AND ($2 OR release_id IS NULL)
          {scope} ORDER BY sequence DESC LIMIT 64 {order}"
        ))?
        .query_map(values, |r| {
            let reason = match r.get::<_, String>(2)?.as_str() {
                "release_failed" => ReleaseFailed,
                "engineer_release" => EngineerRelease,
                "script_changes" => ScriptChanges,
                "script_conflict" => ScriptConflict,
                "validation_retry" => ValidationRetry,
                "product_repair" => ProductRepair,
                _ => return Err(pg::Error::Conversion),
            };
            Ok(wire::Handoff {
                sequence: r.get(0)?,
                at_ms: r.get(1)?,
                reason,
                release: r
                    .get::<_, Option<String>>(3)?
                    .map(|s| s.parse().map_err(|_| pg::Error::Conversion))
                    .transpose()?,
                integration: r.get(4)?,
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?)
}

fn release_request(project: ProjectId, release: RequestId, now: u64) -> Vec<pg::Value> {
    params![project.to_string(), release.to_string(), now]
}

fn cleanup_requests_sql(project: Option<ProjectId>) -> String {
    let scope = crate::background::project_scope(project, "project_id");
    format!("DELETE FROM project_engineer_requests WHERE {scope} AND validation_run IS NULL AND release_id IS NULL")
}

pub(super) fn excerpt(bytes: &[u8]) -> String {
    let mut start = bytes.len().saturating_sub(32 * 1024);
    while start < bytes.len() && bytes[start] & 0xc0 == 0x80 {
        start += 1;
    }
    format!(
        "{}{}",
        if start > 0 {
            "[Output tail; the complete log remains in the run history]\n"
        } else {
            ""
        },
        String::from_utf8_lossy(&bytes[start..])
    )
}

impl Store {
    pub(crate) fn claim_project_check(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> Result<Option<wire::Job>> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        if !super::runner_identities::accepts_intents(&db, runner)? {
            return Ok(None);
        }
        // Restart/disconnect retries get a new run identity. A delayed result
        // from the old attempt can never authorize the new attempt.
        expire_leases(&db, None)?;
        let row = db
            .query_row(CLAIM_CHECK, [], |r| {
                Ok(wire::Job {
                    id: r
                        .get::<_, String>(0)?
                        .parse()
                        .map_err(|_| pg::Error::Conversion)?,
                    project: r
                        .get::<_, String>(1)?
                        .parse()
                        .map_err(|_| pg::Error::Conversion)?,
                    commit: r.get(2)?,
                    branch: r.get(3)?,
                })
            })
            .optional()?;
        if let Some(job) = &row {
            let integration:u64=db.query_row("UPDATE project_validation_runs SET state='running',runner_id=$1,registration=$2,
                 lease_until=$3,queued_ms=COALESCE(queued_ms,started_ms),started_ms=$4 WHERE id=$5 RETURNING integration",
                params![runner.to_string(),registration.to_string(),crate::unix_ms()+LEASE,crate::unix_ms(),job.id.to_string()],|r|r.get(0))?;
            super::intent_state::integration_transition(&db, job.project, integration)?;
            super::sync_targets::changed(&db, job.project)?;
        }
        db.commit()?;
        Ok(row)
    }

    pub(crate) fn update_project_check(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: RequestId,
        input: wire::Update,
    ) -> Result<bool> {
        let state = input.state().map_err(StoreError::Invalid)?;
        if input.log.len() > 64 * 1024 {
            return Err(StoreError::Invalid("Invalid validation output"));
        }
        if state == "running" && input.log.is_empty() {
            return self.renew_project_check(runner, registration, id, input.offset);
        }
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = if state == "running" {
            connection.observation_transaction()?
        } else {
            connection.transaction()?
        };
        // A terminal acknowledgement can be lost. Recognize an identical
        // replay without changing the result or executing the script again.
        if state != "running" {
            let duplicate: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM project_validation_runs
                WHERE id=$1 AND runner_id=$2 AND registration=$3 AND state=$8
                AND exit_code IS NOT DISTINCT FROM $4::integer AND octet_length(log_utf8)=$5
                AND substring(log_utf8 FROM $6::integer)=$7::bytea)",
                params![
                    id.to_string(),
                    runner.to_string(),
                    registration.to_string(),
                    input.exit_code,
                    input.offset.saturating_add(input.log.len() as u64),
                    input.offset.saturating_add(1),
                    input.log.as_bytes(),
                    state
                ],
                |r| r.get(0),
            )?;
            if duplicate {
                return Ok(true);
            }
        }
        let row=db.query_row("SELECT v.integration,i.project_id,v.commit_oid,v.log_utf8
            FROM project_validation_runs v JOIN project_integrations i ON i.sequence=v.integration
            WHERE v.id=$1 AND v.runner_id=$2 AND v.registration=$3 AND v.state='running'
            AND v.lease_until>=$4 AND i.status='proposed' AND i.resolution_oid=v.commit_oid FOR UPDATE OF v",
            params![id.to_string(),runner.to_string(),registration.to_string(),crate::unix_ms()],
            |r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Vec<u8>>(3)?))).optional()?;
        let Some((integration, project, commit, mut log)) = row else {
            return Ok(false);
        };
        if !append_output(&mut log, &input)? {
            db.execute(
                "UPDATE project_validation_runs SET lease_until=$1 WHERE id=$2",
                params![crate::unix_ms() + LEASE, id.to_string()],
            )?;
            db.commit()?;
            return Ok(true);
        }
        db.execute(
            "UPDATE project_validation_runs SET state=$1,log_utf8=$2,exit_code=$3,
            finished_ms=$4,lease_until=$5 WHERE id=$6",
            params![
                state,
                log,
                input.exit_code,
                (state != "running").then(crate::unix_ms),
                crate::unix_ms() + LEASE,
                id.to_string()
            ],
        )?;
        if state == "interrupted" {
            queue(&db, integration, &commit)?;
        }
        let project: ProjectId = project.parse().map_err(|_| StoreError::Internal)?;
        if state != "running" {
            super::intent_state::integration_transition(&db, project, integration)?;
            super::sync_targets::changed(&db, project)?;
        }
        db.commit()?;
        if state != "running" {
            self.wake_scheduler();
        }
        Ok(true)
    }

    fn renew_project_check(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: RequestId,
        offset: u64,
    ) -> Result<bool> {
        let mut connection = self.0.observation().map_err(|_| StoreError::Internal)?;
        let db = connection.observation_transaction()?;
        let now = crate::unix_ms();
        let length = db
            .query_row(
                "SELECT octet_length(v.log_utf8) FROM project_validation_runs v
            JOIN project_integrations i ON i.sequence=v.integration
            WHERE v.id=$1 AND v.runner_id=$2 AND v.registration=$3 AND v.state='running'
              AND v.lease_until>=$4 AND i.status='proposed' AND i.resolution_oid=v.commit_oid
            FOR UPDATE OF v",
                params![
                    id.to_string(),
                    runner.to_string(),
                    registration.to_string(),
                    now
                ],
                |r| r.get::<_, u64>(0),
            )
            .optional()?;
        let Some(length) = length else {
            return Ok(false);
        };
        if offset > length {
            return Err(StoreError::WorkConflict);
        }
        db.execute(
            "UPDATE project_validation_runs SET lease_until=$1 WHERE id=$2",
            params![now + LEASE, id.to_string()],
        )?;
        db.commit()?;
        Ok(true)
    }

    pub(super) fn integrator_maintenance_tick_in(&self, project: Option<ProjectId>) -> Result<()> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        super::agent_policy::retire_untriggered(&mut connection, project)?;
        let db = connection.transaction()?;
        // Drop legacy proactive setup requests, including their retry source.
        // Keep repair requests tied to an actual validation or release failure.
        db.execute(&cleanup_requests_sql(project), [])?;
        let scope = crate::background::project_scope(project, "q.project_id");
        let rows=db.prepare(&format!("SELECT q.project_id,q.reason_utf8,q.release_id,cr.agent_summary_utf8 FROM project_engineer_requests q
            JOIN active_projects p ON p.id=q.project_id
            JOIN project_releases release ON release.id=q.release_id
            LEFT JOIN commands c ON c.id=q.command_id
            LEFT JOIN command_results cr ON cr.command_id=c.id AND cr.kind='agent'
            WHERE {scope} AND NOT p.paused AND q.validation_run IS NULL AND q.requested_ms<=$1
            AND q.command_id IS NULL AND release.status='failed' AND release.failure_kind='product'
            AND NOT EXISTS(SELECT 1 FROM project_integrations i WHERE i.project_id=q.project_id AND i.status<>'integrated')
            ORDER BY q.requested_ms LIMIT 16 FOR UPDATE OF q SKIP LOCKED"))?
            .query_map([crate::unix_ms()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<Vec<u8>>>(1)?,
                r.get::<_,Option<String>>(2)?,r.get::<_,Option<Vec<u8>>>(3)?)))?.collect::<pg::Result<Vec<_>>>()?;
        for (project, reason, release, previous_failure) in rows {
            let id = project.parse().map_err(|_| StoreError::Internal)?;
            let Some(release_id) = release
                .as_ref()
                .map(|id| id.parse::<RequestId>().map_err(|_| StoreError::Internal))
                .transpose()?
            else {
                continue;
            };
            let cause = super::agent_policy::Repair::Release(release_id);
            if !super::agent_policy::available(&db, cause)? {
                continue;
            }
            db.execute(
                "UPDATE project_engineer_requests SET requested_ms=$2 WHERE project_id=$1",
                params![project, crate::unix_ms().saturating_add(30_000)],
            )?;
            let head = match super::project_sync::confirmed_checkout_base(&db, id) {
                Ok(head) => head,
                Err(StoreError::Invalid(_)) => continue,
                Err(error) => return Err(error),
            };
            let reason = match release {
                Some(release_id) => {
                    let (release, log, _) = super::catalog_storage::query_releases(
                        &db,
                        "WHERE project_id=$1 AND id=$2",
                        params![project, release_id],
                    )?
                    .pop()
                    .ok_or(StoreError::NotFound)?;
                    Some(format!("Release {} failed. Diagnose and repair technical script/tooling errors without \
                        weakening checks. Fix product defects as well if they caused the failure. Preserve the run history. \
                        Do not rerun release or repeat any external effects. \
                        Previous attributes: {}\nOutput:\n{}",release.id,serde_json::to_string(&release.attributes)?,excerpt(log.as_bytes())))
                }
                None => reason.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()),
            };
            let Some(mut reason) = reason else {
                continue;
            };
            if let Some(failure) = previous_failure {
                reason.push_str("\n\nThe previous automatic attempt failed. Resolve this concrete cause before retrying the original repair:\n");
                reason.push_str(&excerpt(&failure));
            }
            db.execute_batch("SAVEPOINT integrator_maintenance")?;
            let policy = factory_core::embedded_prompt!("merger/maintenance.md");
            match super::project_merger::enqueue(
                &db,
                id,
                format!("{PROJECT_MERGER_PREFIX}{head}\n\n{policy}\n\n{reason}"),
            ) {
                Ok(Some(command)) => {
                    super::agent_policy::claim(&db, cause, command.id)?;
                    db.execute(
                        "UPDATE project_engineer_requests SET command_id=$2 WHERE project_id=$1",
                        params![project, command.id.to_string()],
                    )?;
                }
                Ok(None) => {}
                Err(
                    StoreError::WorkConflict
                    | StoreError::Invalid(_)
                    | StoreError::RevisionConflict(_),
                ) => {
                    db.execute_batch("ROLLBACK TO integrator_maintenance")?;
                }
                Err(error) => return Err(error),
            }
            db.execute_batch("RELEASE integrator_maintenance")?;
        }
        db.commit()?;
        Ok(())
    }
}

pub(super) fn retry_failed_candidate(
    db: &Transaction<'_>,
    integration: u64,
    commit: &str,
) -> Result<()> {
    db.execute("INSERT INTO project_validation_runs(id,integration,commit_oid,state,started_ms,queued_ms)
        SELECT $1,$2,$3,'queued',$4,$4 WHERE EXISTS(SELECT 1 FROM project_validation_runs v
            JOIN project_integrations checked ON checked.sequence=v.integration
            JOIN project_integrations candidate ON candidate.project_id=checked.project_id
            WHERE candidate.sequence=$2 AND v.commit_oid=$3 AND v.state IN ('failed','script_error'))
        ON CONFLICT(integration,commit_oid) WHERE state IN ('queued','running','succeeded') DO NOTHING",
        params![RequestId::new().to_string(),integration,commit,crate::unix_ms()])?;
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/project_checks/tests.rs"]
mod tests;

mod reads;
