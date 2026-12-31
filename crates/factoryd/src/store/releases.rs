use super::*;
use factory_protocol::releases::*;

// Progress reporting retries for up to 30 seconds. Renewals must leave room
// for that whole window, not just the normal 500 ms reporting interval.
const LEASE_MS: u64 = 45_000;
// Admission can land between polls while discovery refreshes Git observations.
// Once the Runner acknowledges execution, the reporting retry lease applies.
const ADMISSION_LEASE_MS: u64 = 30_000;

fn project(db: &Connection, id: ProjectId) -> Result<Project> {
    super::relational::load_project(db, id)
}

fn release_checkout(project: &Project) -> Checkout {
    Checkout {
        project: project.id,
        branch: project.base_branch.clone(),
        path: PROJECT_CHECKOUT.into(),
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/releases/support/stateless_release_source_ignores_retired_repository_modes_and_personal_paths.rs"));

pub(super) fn locked(db: &Connection, id: ProjectId) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_releases WHERE project_id=$1 AND active=1)",
        [id.to_string()],
        |r| r.get(0),
    )?)
}

pub(super) fn failure_notices(db: &Connection) -> Result<Vec<FailureNotice>> {
    let mut stmt = db.prepare(
        "SELECT COALESCE(delivery, sequence), project_id FROM events
        WHERE kind='release.finished' AND entity_state='failed' AND project_id IS NOT NULL
        ORDER BY COALESCE(delivery, sequence) DESC LIMIT 40",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, u64>(0)?, r.get::<_, String>(1)?)))?;
    rows.map(|row| {
        let (sequence, project) = row?;
        Ok(FailureNotice {
            sequence,
            project: project.parse().map_err(|_| StoreError::Internal)?,
        })
    })
    .collect()
}

fn busy(paused: bool, release_locked: impl FnOnce() -> Result<bool>) -> Result<bool> {
    // Release scripts have private refs and no remote to the project cache.
    // Only another release can compete for their external tags/publication.
    Ok(paused || release_locked()?)
}

fn pinned_commit(observed: &str, confirmed: Option<&str>) -> Option<String> {
    (valid_object(observed) && confirmed == Some(observed)).then(|| observed.to_owned())
}

pub(crate) const WAIT_RUNNER: &str =
    "No connected Runner refreshed its release observation within the release-start retry window";
pub(crate) const WAIT_SYNC: &str = "Runner project cache has not synchronized the confirmed commit within the release-start retry window";
pub(crate) fn retry_admission(message: &str) -> bool {
    matches!(message, WAIT_RUNNER | WAIT_SYNC)
}

fn candidate_error(
    candidate: &AvailableRunner,
    body: &Start,
    bound: &Checkout,
    confirmed: Option<&str>,
) -> Option<&'static str> {
    if candidate.checkout != *bound {
        return Some(WAIT_SYNC);
    }
    if pinned_commit(&candidate.checks.commit, confirmed).is_none() {
        return Some(WAIT_SYNC);
    }
    match &candidate.configuration {
        Configuration::Missing => Some("The confirmed project commit has no .factory/release.sh"),
        Configuration::Invalid => {
            Some("The confirmed project release script or manifest is invalid")
        }
        Configuration::Ready(def) => {
            if def.script != body.script {
                Some("Release script changed on the confirmed commit; review the refreshed configuration before starting")
            } else if def.manifest_blob != body.manifest_blob {
                Some("Release manifest changed on the confirmed commit; review the refreshed form before starting")
            } else if def.manifest.runner_selection != body.runner.is_some() {
                Some("Release Runner selection does not match the confirmed manifest")
            } else {
                None
            }
        }
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/releases/support/stateless_release_admission_distinguishes_sync_script_and_manifest.rs"));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/releases/support/stateless_release_pins_only_verified_objects.rs"
));

fn hide_engineer_validation(run: &factory_protocol::project_checks::Run, through: u64) -> bool {
    !matches!(run.state.as_str(), "queued" | "running")
        && run.finished_ms.unwrap_or(run.started_ms) <= through
}

fn hide_engineer_handoff(
    handoff: &factory_protocol::project_checks::Handoff,
    through: u64,
    release_running: impl FnOnce(RequestId) -> bool,
) -> bool {
    handoff.at_ms <= through && !handoff.release.is_some_and(release_running)
}

fn timeline_cutoff(db: &Connection, project: ProjectId) -> Result<Option<u64>> {
    Ok(db
        .query_row(
            "SELECT through_ms FROM project_engineer_timeline_cleanup WHERE project_id=$1",
            [project.to_string()],
            |r| r.get(0),
        )
        .optional()?)
}

fn trim_engineer_timeline(overview: &mut Overview, through: u64) {
    overview
        .validations
        .retain(|run| !hide_engineer_validation(run, through));
    overview.handoffs.retain(|handoff| {
        !hide_engineer_handoff(handoff, through, |id| {
            overview
                .history
                .iter()
                .any(|release| release.id == id && release.status == Status::Running)
        })
    });
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/releases/support/stateless_engineer_cleanup_trims_only_old_factory_timeline_rows.rs"));

impl Store {
    pub(super) fn active_release_runners_in(
        &self,
        db: &Connection,
    ) -> Result<std::collections::BTreeSet<(RunnerId, RegistrationId)>> {
        let mut stmt = db.prepare(
            "SELECT DISTINCT runner_id, registration FROM project_releases
            WHERE active=1 AND lease_until>$1",
        )?;
        let rows = stmt.query_map([crate::unix_ms()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.map(|row| {
            let (runner, registration) = row?;
            Ok((
                runner.parse().map_err(|_| StoreError::Internal)?,
                registration.parse().map_err(|_| StoreError::Internal)?,
            ))
        })
        .collect()
    }

    pub(crate) fn release_checkouts(&self, _runner: RunnerId) -> Result<Vec<Checkout>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let mut stmt =
            db.prepare("SELECT id,base_branch FROM projects WHERE NOT deleted ORDER BY rowid")?;
        Ok(stmt
            .query_map([], |row| {
                Ok(Checkout {
                    project: row
                        .get::<_, String>(0)?
                        .parse()
                        .map_err(|_| pg::Error::Conversion)?,
                    branch: row.get(1)?,
                    path: PROJECT_CHECKOUT.into(),
                })
            })?
            .collect::<pg::Result<Vec<_>>>()?)
    }

    pub(crate) fn release_overview_page(
        &self,
        id: ProjectId,
        runners: Vec<AvailableRunner>,
        before: Option<RequestId>,
    ) -> Result<Overview> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let p = project(&db, id)?;
        let mut rows = super::catalog_storage::release_metadata(
            &db,
            "WHERE project_id=$1 AND ($2::text IS NULL OR rowid<
                (SELECT rowid FROM project_releases WHERE id=$2 AND project_id=$1))
             ORDER BY rowid DESC NULLS LAST LIMIT 33",
            params![id.to_string(), before.map(|id| id.to_string())],
        )?;
        let next_before = if rows.len() > 32 {
            rows.pop();
            rows.last().map(|row| row.id)
        } else {
            None
        };
        let through = timeline_cutoff(&db, id)?;
        let mut overview = Overview {
            next_before,
            handoffs: super::project_checks::handoffs(&db, id, true)?,
            validations: super::project_checks::runs_metadata(&db, id, through)?,
            busy: busy(p.paused, || locked(&db, id))?,
            runners,
            history: rows,
        };
        if let Some(through) = through {
            trim_engineer_timeline(&mut overview, through);
        }
        Ok(overview)
    }

    pub(crate) fn release_detail(&self, project_id: ProjectId, id: RequestId) -> Result<Detail> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        project(&db, project_id)?;
        detail(&db, project_id, id)
    }

    pub(crate) fn start_release(
        &self,
        id: ProjectId,
        body: &Start,
        candidates: Vec<(RegistrationId, AvailableRunner)>,
    ) -> Result<(Release, Option<(RegistrationId, Job)>)> {
        let mut dispatch = None;
        let release = self.mutate(body.request_id, &format!("release.start/{id}"), body, |tx| {
            let p = project(tx, id)?;
            // The release pins a confirmed commit in a private checkout.
            // Intent publication recovery does not own that checkout or its refs.
            if busy(p.paused,|| locked(tx,id))? { return Err(StoreError::WorkConflict); }
            let verified_head=tx.query_row("SELECT head FROM project_sync WHERE project_id=$1",
                [id.to_string()],|r|r.get::<_,Option<String>>(0)).optional()?.flatten();
            let mut reason = WAIT_RUNNER;
            let mut allowed=Vec::new();
            for candidate in candidates {
                if super::runner_identities::accepts_intents(tx,candidate.1.id)? { allowed.push(candidate); }
            }
            let mut candidates = allowed.into_iter().filter_map(|(reg, candidate)| {
                let runner = candidate.id;
                if body.runner.is_some_and(|r| r != runner) { return None; }
                let bound = release_checkout(&p);
                if let Some(message) = candidate_error(&candidate, body, &bound, verified_head.as_deref()) {
                    // Prefer concrete configuration errors over transient sync lag.
                    if retry_admission(reason) { reason = message; }
                    return None;
                }
                let observed_commit=Some(pinned_commit(&candidate.checks.commit, verified_head.as_deref())?);
                let Configuration::Ready(def) = candidate.configuration else { return None; };
                Some((runner, reg, def, bound,observed_commit))
            }).collect::<Vec<_>>();
            candidates.sort_by_key(|(runner, _, _, _,_)| (
                p.setup.as_ref().is_none_or(|s| s.runner_id != *runner), *runner,
            ));
            for (runner, registration, definition, checkout,observed_commit) in candidates {
                definition.manifest.validate().map_err(StoreError::Invalid)?;
                let mut run = Release { id: body.request_id, project: id, runner, status: Status::Running, cancel_requested: false,
                    started_unix_ms: crate::unix_ms(), finished_unix_ms: None, script: definition.script.clone(), checkout_commit: observed_commit,
                     checkout_dirty: None, tag: None, attributes: definition.manifest.values(body.attributes.clone()).map_err(StoreError::Invalid)? };
                let engineer_request = tx.query_row("SELECT EXISTS(SELECT 1 FROM project_engineer_release_requests q
                     JOIN commands c ON c.id=q.command_id JOIN streams s ON s.id=c.stream_id
                     WHERE q.command_id=$1 AND s.project_id=$2)",params![run.id.to_string(),id.to_string()],|r|r.get::<_,bool>(0))?;
                let script_inputs = self.release_script_inputs(tx,id,&definition.manifest.inputs).and_then(|values| {
                    if let Some(step) = &definition.manifest.github_publish { self.release_github_inputs(tx,&p,step)?; }
                    Ok(values)
                });
                let script_inputs = match script_inputs {
                    // This admission did not have an interactive API caller. Make the
                    // settings error visible in release history without sending a repair agent.
                    Err(StoreError::ValueInput(message)) if engineer_request => {
                        super::catalog_storage::insert_release(tx, registration, run.started_unix_ms + ADMISSION_LEASE_MS, &run)?;
                        run.finish(Status::Failed, crate::unix_ms());
                        save(tx,&run,&format!("{message}\n"))?;
                        return Ok(run);
                    }
                    other => other?,
                };
                super::catalog_storage::insert_release(tx, registration, run.started_unix_ms + ADMISSION_LEASE_MS, &run)?;
                if let Some(step) = &definition.manifest.github_publish {
                    tx.execute("INSERT INTO release_github_steps(release_id,token_key,tag_key) VALUES($1,$2,$3)",
                        params![run.id.to_string(),&step.token.key,&step.tag.key])?;
                }
                if engineer_request {
                    super::project_checks::record_handoff(tx,id,"engineer_release",Some(run.id),None)?;
                }
                event(tx, "release.started", run.id.to_string(), &run)?;
                dispatch = Some((registration, Job { run: run.clone(), checkout, definition, script_inputs }));
                return Ok(run);
            }
            Err(StoreError::Invalid(reason))
        })?;
        Ok((release, dispatch))
    }

    pub(crate) fn claim_release_github(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: RequestId,
        submitted_checkout: Option<&str>,
    ) -> Result<GithubClaim> {
        use factory_protocol::settings_values::{Input, Kind};
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row = tx.query_row("SELECT r.project_id,g.token_key,g.tag_key,g.started,(r.cancelled<>0),r.checkout_commit,r.checkout_dirty IS NOT NULL
            FROM release_github_steps g JOIN project_releases r ON r.id=g.release_id
            WHERE r.id=$1 AND r.runner_id=$2 AND r.registration=$3 AND r.active=1 AND r.lease_until>$4",
            params![id.to_string(),runner.to_string(),registration.to_string(),crate::unix_ms()],
            |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,bool>(3)?,r.get::<_,bool>(4)?,r.get::<_,Option<String>>(5)?,r.get::<_,bool>(6)?))).optional()?;
        let Some((project_id, token, tag, started, cancelled, checkout, verified)) = row else {
            return Ok(GithubClaim::None);
        };
        if started {
            return Ok(GithubClaim::InProgress);
        }
        if cancelled {
            return Ok(GithubClaim::Cancelled);
        }
        if !verified
            || checkout.is_none()
            || submitted_checkout.is_some_and(|c| checkout.as_deref() != Some(c))
        {
            return Err(StoreError::WorkConflict);
        }
        let project_id = project_id.parse().map_err(|_| StoreError::Internal)?;
        let project = project(&tx, project_id)?;
        let step = GithubStep {
            token: Input {
                key: token,
                kind: Kind::Secret,
            },
            tag: Input {
                key: tag,
                kind: Kind::Value,
            },
        };
        let input = self.release_github_inputs(&tx, &project, &step);
        tx.execute(
            "UPDATE release_github_steps SET started=true WHERE release_id=$1",
            [id.to_string()],
        )?;
        tx.execute(
            "UPDATE project_releases SET lease_until=$2 WHERE id=$1",
            params![id.to_string(), crate::unix_ms() + LEASE_MS],
        )?;
        tx.commit()?;
        Ok(GithubClaim::Claimed(input))
    }

    pub(crate) fn cancel_release(&self, project_id: ProjectId, id: RequestId) -> Result<()> {
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        project(&db, project_id)?;
        detail(&db, project_id, id)?;
        db.execute(
            "UPDATE project_releases SET cancelled=1 WHERE project_id=$1 AND id=$2 AND active=1",
            params![project_id.to_string(), id.to_string()],
        )?;
        Ok(())
    }

    pub(crate) fn update_release(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: RequestId,
        update: Update,
    ) -> Result<Directive> {
        if update.log.len() > 64 * 1024
            || update.finish == Some(Status::Running)
            || (update.failure.is_some() && update.finish != Some(Status::Failed))
            || update
                .checkout
                .as_ref()
                .is_some_and(|(hash, _)| !valid_object(hash))
        {
            return Err(StoreError::Invalid("Invalid release update"));
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if update.log.is_empty() && update.checkout.is_none() && update.finish.is_none() {
            // A lease-only report needs neither the log nor manifest inputs.
            // Check expiry and read cancellation under the same row lock.
            let now = crate::unix_ms();
            let row = tx
                .query_row(
                    "UPDATE project_releases SET lease_until=$4,last_report_id=$5
                WHERE id=$1 AND registration=$2 AND active=1 AND lease_until>$3
                RETURNING runner_id,cancelled<>0",
                    params![
                        id.to_string(),
                        registration.to_string(),
                        now,
                        now + LEASE_MS,
                        update.report_id.map(|id| id.to_string())
                    ],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
                )
                .optional()?;
            let Some((owner, cancel)) = row else {
                return Ok(Directive::Stop);
            };
            if owner != runner.to_string() {
                return Err(StoreError::NotFound);
            }
            tx.commit()?;
            return Ok(if cancel {
                Directive::Cancel
            } else {
                Directive::Continue
            });
        }
        let row = super::catalog_storage::query_releases(
            &tx,
            "WHERE id=$1 AND registration=$2 AND active=1 AND lease_until>$3",
            params![id.to_string(), registration.to_string(), crate::unix_ms()],
        )?
        .pop();
        let Some((mut release, mut log, cancel)) = row else {
            return Ok(Directive::Stop);
        };
        if release.runner != runner {
            return Err(StoreError::NotFound);
        }
        // Replays still have to satisfy checkout and cancellation invariants.
        if let (Some(expected), Some((commit, _))) =
            (release.checkout_commit.as_deref(), update.checkout.as_ref())
        {
            if expected != commit {
                return Err(StoreError::WorkConflict);
            }
        }
        if update.finish == Some(Status::Cancelled) && !cancel {
            return Err(StoreError::Invalid("Release was not cancelled"));
        }
        if let Some(report_id) = update.report_id {
            let previous: Option<String> = tx.query_row(
                "SELECT last_report_id FROM project_releases WHERE id=$1",
                [id.to_string()],
                |row| row.get(0),
            )?;
            if same_report(previous.as_deref(), report_id) {
                // Refresh the lease and re-read cancellation, but never append
                // output twice when the first response was lost in transit.
                save(&tx, &release, &log)?;
                tx.commit()?;
                return Ok(if cancel {
                    Directive::Cancel
                } else {
                    Directive::Continue
                });
            }
        }
        if release.checkout_commit.is_none() {
            if let Some((commit, dirty)) = update.checkout {
                release.checkout_commit = Some(commit);
                release.checkout_dirty = Some(dirty);
            }
        } else if let Some((commit, dirty)) = update.checkout.as_ref() {
            if release.checkout_commit.as_deref() != Some(commit) {
                return Err(StoreError::WorkConflict);
            }
            release.checkout_dirty = Some(*dirty);
        }
        append(&mut log, &update.log);
        if let Some(finish) = update.finish {
            release.finish(finish, crate::unix_ms());
        }
        save(&tx, &release, &log)?;
        if update.finish == Some(Status::Failed) {
            tx.execute(
                "UPDATE project_releases SET failure_kind=$2 WHERE id=$1",
                params![
                    id.to_string(),
                    update.failure.map(|kind| match kind {
                        FailureKind::Product => "product",
                        FailureKind::Infrastructure => "infrastructure",
                    })
                ],
            )?;
        }
        tx.execute(
            "UPDATE project_releases SET last_report_id=$2 WHERE id=$1",
            params![id.to_string(), update.report_id.map(|id| id.to_string())],
        )?;
        if FailureKind::permits_repair(update.finish, update.failure) {
            super::project_checks::request_release_repair(&tx, release.project, release.id)?;
        }
        tx.commit()?;
        if release.status != Status::Running {
            self.wake_scheduler();
        }
        Ok(if cancel {
            Directive::Cancel
        } else {
            Directive::Continue
        })
    }

    pub fn expire_releases(&self) -> Result<()> {
        self.expire_releases_in(None)
    }

    pub(crate) fn expire_project_releases(&self, project: ProjectId) -> Result<()> {
        self.expire_releases_in(Some(project))
    }

    fn expire_releases_in(&self, project: Option<ProjectId>) -> Result<()> {
        let mut db = self.0.background("orchestration")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = fail_active_in(&tx, Some(crate::unix_ms()), project)?;
        tx.commit()?;
        if changed {
            self.wake_scheduler();
        }
        Ok(())
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/releases/support/impl_Store.rs"
));

fn same_report(previous: Option<&str>, report_id: RequestId) -> bool {
    previous == Some(report_id.to_string().as_str())
}

pub(crate) enum GithubClaim {
    None,
    Cancelled,
    InProgress,
    Claimed(Result<super::settings_values::GithubPublish>),
}

pub(super) fn cancel_on_removal(tx: &Transaction<'_>, runner: RunnerId) -> Result<()> {
    for (mut release, mut log, _) in super::catalog_storage::query_releases(
        tx,
        "WHERE runner_id=$1 AND active=1",
        [runner.to_string()],
    )? {
        release.finish(Status::Cancelled, crate::unix_ms());
        append(&mut log, "\nRelease abgebrochen: Runner entfernt.\n");
        save(tx, &release, &log)?;
    }
    Ok(())
}

pub(super) fn fail_active(tx: &Transaction<'_>, expired_at: Option<u64>) -> Result<bool> {
    fail_active_in(tx, expired_at, None)
}

fn fail_active_in(
    tx: &Transaction<'_>,
    expired_at: Option<u64>,
    project: Option<ProjectId>,
) -> Result<bool> {
    let rows = super::catalog_storage::query_releases(
        tx,
        &format!(
            "WHERE {} AND active=1 AND ($1::bigint IS NULL OR lease_until<=$1)",
            crate::background::project_scope(project, "project_id")
        ),
        [expired_at],
    )?;
    let changed = !rows.is_empty();
    for (mut release, mut log, _) in rows {
        release.finish(Status::Failed, crate::unix_ms());
        let reason = if expired_at.is_some() {
            "Runner connection lost."
        } else {
            "Factory restarted."
        };
        append(
            &mut log,
            &format!("\n{reason} The release script may still be running.\n"),
        );
        save(tx, &release, &log)?;
    }
    Ok(changed)
}

pub(crate) fn valid_object(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn detail(db: &Connection, project: ProjectId, id: RequestId) -> Result<Detail> {
    let (mut release, log, _) = super::catalog_storage::query_releases(
        db,
        "WHERE project_id=$1 AND id=$2",
        params![project.to_string(), id.to_string()],
    )?
    .pop()
    .ok_or(StoreError::NotFound)?;
    release.tag = reported_tag(&log).map(str::to_owned);
    Ok(Detail { release, log })
}

// Match the existing YoloForge release script's explicit tag announcement, not
// arbitrary versions mentioned by build output. The log remains the source of truth.
fn reported_tag(log: &str) -> Option<&str> {
    log.lines().find_map(|line| {
        let (tag, resume) = line
            .strip_prefix("Release ")?
            .split_once(": Bei einem Fehler nach dem Tag dasselbe Release mit RESUME_TAG=")?;
        let version = tag.strip_prefix('v')?;
        (resume.strip_suffix(" wiederholen.") == Some(tag)
            && version.split('.').count() == 3
            && version
                .split('.')
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())))
        .then_some(tag)
    })
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/releases/support/stateless_release_tag_is_read_only_from_an_explicit_matching_announcement.rs"));

fn append(log: &mut String, chunk: &str) {
    log.push_str(chunk);
    if log.len() > LOG_LIMIT {
        let notice = "[Earlier output truncated]\n";
        let mut boundary = log.len() - LOG_LIMIT + notice.len();
        while !log.is_char_boundary(boundary) {
            boundary += 1;
        }
        log.replace_range(..boundary, notice);
    }
}

fn save(tx: &Transaction<'_>, run: &Release, log: &str) -> Result<()> {
    let active = run.status == Status::Running;
    super::catalog_storage::update_release_row(tx, active, crate::unix_ms() + LEASE_MS, run, log)?;
    if !active {
        event(tx, "release.finished", run.id.to_string(), run)?;
    }
    Ok(())
}

pub(super) fn append_return_log(tx: &Transaction<'_>, id: RequestId, message: &str) -> Result<()> {
    let (release, mut log, _) =
        super::catalog_storage::query_releases(tx, "WHERE id=$1", [id.to_string()])?
            .pop()
            .ok_or(StoreError::NotFound)?;
    append(&mut log, message);
    // Keep deployment status and its original checkout receipt unchanged.
    // Project integration events refresh both clients; do not emit a second
    // release.finished event for a delayed source-result return.
    super::catalog_storage::update_release_row(tx, false, 0, &release, &log)
}
#[cfg(test)]
#[path = "../../tests/unit/store/releases/tests.rs"]
mod tests;
