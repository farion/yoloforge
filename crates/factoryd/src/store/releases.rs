use super::*;
use factory_protocol::releases::*;

const LEASE_MS: u64 = 7_000;

fn project(db: &Connection, id: ProjectId) -> Result<Project> {
    super::relational::load_project(db,id)
}

pub(super) fn checkout(project: &Project, runner: RunnerId) -> Option<Checkout> {
    let binding = project.runner_bindings.get(&runner)?;
    let path = if !binding.repository_path.is_empty() {
        &binding.repository_path
    } else {
        &project.setup.as_ref()?.repository_source
    };
    if !(Path::new(path).is_absolute()
        || path.as_bytes().get(1) == Some(&b':')
        || path.starts_with("\\\\"))
    {
        return None;
    }
    Some(Checkout {
        project: project.id,
        branch: project.base_branch.clone(),
        path: path.clone(),
    })
}

fn release_checkout(project: &Project, runner: RunnerId) -> Option<Checkout> {
    if managed_repository(&project.repository) {
        project.runner_bindings.get(&runner)?;
        return Some(Checkout {
            project: project.id,
            branch: project.base_branch.clone(),
            path: MANAGED_CHECKOUT.into(),
        });
    }
    checkout(project, runner)
}

#[test]
fn stateless_managed_release_uses_factory_source_not_personal_mirrors() {
    let runner = RunnerId::new();
    let mut project: Project = serde_json::from_value(serde_json::json!({
        "id": ProjectId::new(), "revision": 1, "name": "Managed",
        "repository": "factory:managed", "base_branch": "main", "created_unix_ms": 0,
        "runner_bindings": {runner.to_string(): {"repository_path": "", "service_registration": ""}},
        "mirrors": {runner.to_string(): {"path": "/personal/checkout"}}
    })).unwrap();
    let observed = release_checkout(&project, runner).unwrap();
    assert_eq!(observed.path, MANAGED_CHECKOUT);
    assert_eq!(observed.branch, "main");
    assert!(release_checkout(&project, RunnerId::new()).is_none());
    assert!(checkout(&project, runner).is_none());
    project.repository = "/legacy/source".into();
    project.setup = Some(ProjectSetup {
        repository_source: "/legacy/source".into(), runner_id: runner,
        repository_path: String::new(), service_registration: String::new(), harness: None,
    });
    assert_eq!(release_checkout(&project, runner).unwrap().path, "/legacy/source");
}

pub(super) fn locked(db: &Connection, id: ProjectId) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_releases WHERE project_id=$1 AND active=1)",
        [id.to_string()],
        |r| r.get(0),
    )?)
}

pub(super) fn failure_notices(db: &Connection) -> Result<Vec<FailureNotice>> {
    let mut stmt = db.prepare("SELECT sequence, project_id FROM events
        WHERE kind='release.finished' AND entity_state='failed' AND project_id IS NOT NULL
        ORDER BY sequence DESC LIMIT 40")?;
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

const COMMANDS_BUSY_SQL:&str="SELECT EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
          LEFT JOIN command_progress p ON p.command_id=c.id
          LEFT JOIN command_results r ON r.command_id=c.id
          WHERE s.project_id=$1 AND (c.state IN ('pending','accepted') OR COALESCE(r.agent_phase,p.phase)='unknown')
          AND (c.kind IN ('target_git','integrate_review')
            OR NOT EXISTS(SELECT 1 FROM stream_tickets st WHERE st.stream_id=s.id)
            OR EXISTS(SELECT 1 FROM stream_tickets st WHERE st.stream_id=s.id
                AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=st.ticket_id))))";

fn busy(db: &Connection, id: ProjectId) -> Result<bool> {
    let commands:bool=db.query_row(COMMANDS_BUSY_SQL,[id.to_string()],|r|r.get(0))?;
    Ok(locked(db, id)? || commands || db.query_row(
        "SELECT
          EXISTS(SELECT 1 FROM draft_resets d JOIN streams s ON s.id=d.stream_id WHERE s.project_id=$1 AND d.completed=0)
          OR EXISTS(SELECT 1 FROM runtime_terminations r JOIN streams s ON s.id=r.stream_id WHERE s.project_id=$1 AND r.state<>'stopped')
          OR EXISTS(SELECT 1 FROM project_integrations i WHERE i.project_id=$1 AND i.status<>'integrated')",
        [id.to_string()], |r| r.get(0))?)
}

fn hide_engineer_validation(run: &factory_protocol::project_checks::Run, through: u64) -> bool {
    !matches!(run.state.as_str(), "queued" | "running") && run.finished_ms.unwrap_or(run.started_ms) <= through
}

fn hide_engineer_handoff(handoff: &factory_protocol::project_checks::Handoff, through: u64, release_running: impl FnOnce(RequestId) -> bool) -> bool {
    handoff.at_ms <= through && !handoff.release.is_some_and(release_running)
}

fn timeline_cutoff(db: &Connection, project: ProjectId) -> Result<Option<u64>> {
    Ok(db.query_row("SELECT through_ms FROM project_engineer_timeline_cleanup WHERE project_id=$1",
        [project.to_string()], |r| r.get(0)).optional()?)
}

// Clear only the Engineer projection, not the underlying Factory records. Use
// the same visibility rules as the read so an empty cleanup is not acknowledged.
pub(super) fn clear_engineer_timeline(tx: &Transaction<'_>, project: ProjectId) -> Result<bool> {
    let before = timeline_cutoff(tx, project)?;
    let now = crate::unix_ms();
    let hidden_now = |was_hidden: bool, is_hidden: bool| !was_hidden && is_hidden;
    let validations = super::project_checks::runs(tx, project)?;
    let mut changed = validations.iter().any(|run| hidden_now(
        before.is_some_and(|through| hide_engineer_validation(run, through)), hide_engineer_validation(run, now)));
    if !changed {
        let running = tx.prepare("SELECT id FROM project_releases WHERE project_id=$1 AND status='running'")?
            .query_map([project.to_string()], |r| r.get::<_, String>(0))?.collect::<pg::Result<std::collections::BTreeSet<_>>>()?;
        let release_running = |id: RequestId| running.contains(&id.to_string());
        changed = super::project_checks::handoffs(tx, project, true)?.iter().any(|handoff| hidden_now(
            before.is_some_and(|through| hide_engineer_handoff(handoff, through, release_running)),
            hide_engineer_handoff(handoff, now, release_running)));
    }
    if changed {
        tx.execute("INSERT INTO project_engineer_timeline_cleanup(project_id,through_ms) VALUES($1,$2)
            ON CONFLICT(project_id) DO UPDATE SET through_ms=GREATEST(project_engineer_timeline_cleanup.through_ms,EXCLUDED.through_ms)",
            params![project.to_string(), now])?;
    }
    Ok(changed)
}

fn trim_engineer_timeline(overview: &mut Overview, through: u64) {
    overview.validations.retain(|run| !hide_engineer_validation(run, through));
    overview.handoffs.retain(|handoff| !hide_engineer_handoff(handoff, through, |id|
        overview.history.iter().any(|release| release.id == id && release.status == Status::Running)));
}

#[test]
fn stateless_engineer_cleanup_trims_only_old_factory_timeline_rows() {
    use factory_protocol::project_checks::{Handoff, HandoffReason, Run};

    let project = ProjectId::new();
    let runner = RunnerId::new();
    let run = |integration, state: &str, finished_ms| Run {
        id: RequestId::new(), integration, project, commit: String::new(), state: state.into(),
        runner: Some(runner), started_ms: 10, queued_ms: Some(5), finished_ms, exit_code: None,
        log: "validation log".into(), engineer: None, next_action: String::new(),
    };
    let release = |status| Release {
        id: RequestId::new(), project, runner, status, cancel_requested: false,
        started_unix_ms: 10, script: String::new(), checkout_commit: None,
        checkout_dirty: None, tag: None, attributes: Default::default(),
    };
    let history = vec![release(Status::Succeeded), release(Status::Running)];
    let handoff = |sequence, at_ms, reason, release| Handoff { sequence, at_ms, reason, release, integration: None };
    let mut overview = Overview {
        validations: vec![run(1, "succeeded", Some(80)), run(2, "failed", Some(100)),
            run(3, "running", None), run(4, "queued", None), run(5, "succeeded", Some(101))],
        handoffs: vec![handoff(1, 80, HandoffReason::ProductRepair, None),
            handoff(2, 90, HandoffReason::EngineerRelease, Some(history[0].id)),
            handoff(3, 90, HandoffReason::EngineerRelease, Some(history[1].id)),
            handoff(4, 101, HandoffReason::ValidationRetry, None)],
        history, runners: vec![], busy: true,
    };

    trim_engineer_timeline(&mut overview, 100);

    assert_eq!(overview.validations.iter().map(|r| r.integration).collect::<Vec<_>>(), [3, 4, 5]);
    assert_eq!(overview.handoffs.iter().map(|h| h.sequence).collect::<Vec<_>>(), [3, 4]);
    assert_eq!(overview.history.len(), 2);
    assert!(overview.busy);
}

impl Store {
    pub(crate) fn active_release_runners(&self) -> Result<std::collections::BTreeSet<(RunnerId, RegistrationId)>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let mut stmt = db.prepare("SELECT DISTINCT runner_id, registration FROM project_releases
            WHERE active=1 AND lease_until>$1")?;
        let rows = stmt.query_map([crate::unix_ms()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.map(|row| {
            let (runner, registration) = row?;
            Ok((runner.parse().map_err(|_| StoreError::Internal)?,
                registration.parse().map_err(|_| StoreError::Internal)?))
        }).collect()
    }

    pub(crate) fn release_checkouts(&self, runner: RunnerId) -> Result<Vec<Checkout>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let projects=super::relational::query_projects(&db,"WHERE NOT p.deleted AND EXISTS(
            SELECT 1 FROM project_runner_bindings r WHERE r.project_id=p.id AND r.runner_id=$1)
            ORDER BY p.rowid",[runner.to_string()])?;
        Ok(projects.iter().filter_map(|p|release_checkout(p,runner)).collect())
    }

    pub(crate) fn release_overview(
        &self,
        id: ProjectId,
        runners: Vec<AvailableRunner>,
    ) -> Result<Overview> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let p = project(&db, id)?;
        let rows = super::catalog_storage::query_releases(
            &db,
            "WHERE project_id=$1 ORDER BY rowid DESC NULLS LAST",
            [id.to_string()],
        )?;
        let through = timeline_cutoff(&db, id)?;
        let mut overview = Overview {
            handoffs:super::project_checks::handoffs(&db,id,true)?,
            validations:super::project_checks::runs(&db,id)?,
            busy: p.paused || busy(&db, id)?,
            runners: runners
                .into_iter()
                .filter(|r| release_checkout(&p, r.id).as_ref() == Some(&r.checkout))
                .collect(),
            history: rows.into_iter().map(|(mut release, log, _)| {
                release.tag = reported_tag(&log).map(str::to_owned);
                release
            }).collect(),
        };
        if let Some(through) = through { trim_engineer_timeline(&mut overview, through); }
        Ok(overview)
    }

    pub(crate) fn release_detail(&self, project_id: ProjectId, id: RequestId) -> Result<Detail> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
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
            super::tasks::require_no_publication_recovery(tx, id)?;
            if p.paused || busy(tx, id)? { return Err(StoreError::WorkConflict); }
            let verified_head=tx.query_row("SELECT head FROM project_sync WHERE project_id=$1",
                [id.to_string()],|r|r.get::<_,Option<String>>(0)).optional()?.flatten();
            let mut candidates = candidates.into_iter().filter_map(|(reg, candidate)| {
                let runner = candidate.id;
                if verified_head.as_ref().is_some_and(|head|candidate.checks.commit!=*head) {return None;}
                let observed_commit=valid_object(&candidate.checks.commit).then_some(candidate.checks.commit.clone());
                let Configuration::Ready(def) = candidate.configuration else { return None; };
                if def.script != body.script || def.manifest_blob != body.manifest_blob
                    || def.manifest.runner_selection != body.runner.is_some()
                    || body.runner.is_some_and(|r| r != runner) { return None; }
                let bound = release_checkout(&p, runner)?;
                if bound != candidate.checkout { return None; }
                Some((runner, reg, def, bound,observed_commit))
            }).collect::<Vec<_>>();
            candidates.sort_by_key(|(runner, _, _, _,_)| (
                p.setup.as_ref().is_none_or(|s| s.runner_id != *runner), *runner,
            ));
            for (runner, registration, definition, checkout,observed_commit) in candidates {
                let held: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM runner_restart_holds WHERE runner_id=$1 AND expires_ms>$2)",
                    params![runner.to_string(), crate::unix_ms()], |r| r.get(0))?;
                if held { continue; }
                definition.manifest.validate().map_err(StoreError::Invalid)?;
                let mut run = Release { id: body.request_id, project: id, runner, status: Status::Running, cancel_requested: false,
                    started_unix_ms: crate::unix_ms(), script: definition.script.clone(), checkout_commit: observed_commit,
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
                        super::catalog_storage::insert_release(tx, registration, run.started_unix_ms + LEASE_MS, &run)?;
                        run.status = Status::Failed;
                        save(tx,&run,&format!("{message}\n"))?;
                        return Ok(run);
                    }
                    other => other?,
                };
                super::catalog_storage::insert_release(tx, registration, run.started_unix_ms + LEASE_MS, &run)?;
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
            Err(StoreError::Invalid("No available runner has this release version; refresh the configuration or connect a runner"))
        })?;
        Ok((release, dispatch))
    }

    pub(crate) fn claim_release_github(&self, runner: RunnerId, registration: RegistrationId, id: RequestId, submitted_checkout: Option<&str>) -> Result<GithubClaim> {
        use factory_protocol::settings_values::{Input, Kind};
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row = tx.query_row("SELECT r.project_id,g.token_key,g.tag_key,g.started,(r.cancelled<>0),r.checkout_commit,r.checkout_dirty IS NOT NULL
            FROM release_github_steps g JOIN project_releases r ON r.id=g.release_id
            WHERE r.id=$1 AND r.runner_id=$2 AND r.registration=$3 AND r.active=1 AND r.lease_until>$4",
            params![id.to_string(),runner.to_string(),registration.to_string(),crate::unix_ms()],
            |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,bool>(3)?,r.get::<_,bool>(4)?,r.get::<_,Option<String>>(5)?,r.get::<_,bool>(6)?))).optional()?;
        let Some((project_id,token,tag,started,cancelled,checkout,verified)) = row else { return Ok(GithubClaim::None); };
        if started { return Ok(GithubClaim::InProgress); }
        if cancelled { return Ok(GithubClaim::Cancelled); }
        if !verified || checkout.is_none() || submitted_checkout.is_some_and(|c| checkout.as_deref() != Some(c)) {
            return Err(StoreError::WorkConflict);
        }
        let project_id = project_id.parse().map_err(|_| StoreError::Internal)?;
        let project = project(&tx,project_id)?;
        let step = GithubStep { token: Input { key: token, kind: Kind::Secret }, tag: Input { key: tag, kind: Kind::Value } };
        let input = self.release_github_inputs(&tx,&project,&step);
        tx.execute("UPDATE release_github_steps SET started=true WHERE release_id=$1", [id.to_string()])?;
        tx.execute("UPDATE project_releases SET lease_until=$2 WHERE id=$1", params![id.to_string(),crate::unix_ms()+45_000])?;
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
            || update
                .checkout
                .as_ref()
                .is_some_and(|(hash, _)| !valid_object(hash))
        {
            return Err(StoreError::Invalid("Invalid release update"));
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row = super::catalog_storage::query_releases(
            &tx,
            "WHERE id=$1 AND registration=$2 AND active=1 AND lease_until>$3",
            params![id.to_string(), registration.to_string(), crate::unix_ms()],
        )?.pop();
        let Some((mut release, mut log, cancel)) = row else {
            return Ok(Directive::Stop);
        };
        if release.runner != runner {
            return Err(StoreError::NotFound);
        }
        if release.checkout_commit.is_none() {
            if let Some((commit, dirty)) = update.checkout {
                release.checkout_commit = Some(commit);
                release.checkout_dirty = Some(dirty);
            }
        }
        else if let Some((commit,dirty))=update.checkout.as_ref() {
            if release.checkout_commit.as_deref()!=Some(commit) {return Err(StoreError::WorkConflict);}
            release.checkout_dirty=Some(*dirty);
        }
        append(&mut log, &update.log);
        if let Some(finish) = update.finish {
            if finish == Status::Cancelled && !cancel {
                return Err(StoreError::Invalid("Release was not cancelled"));
            }
            release.status = finish;
        }
        save(&tx, &release, &log)?;
        if release.status==Status::Failed {
            super::project_checks::request_release_repair(&tx,release.project,release.id)?;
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
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = fail_active(&tx, Some(crate::unix_ms()))?;
        tx.commit()?;
        if changed {
            self.wake_scheduler();
        }
        Ok(())
    }
}

pub(crate) enum GithubClaim {
    None,
    Cancelled,
    InProgress,
    Claimed(Result<super::settings_values::GithubPublish>),
}

pub(super) fn fail_active(tx: &Transaction<'_>, expired_at: Option<u64>) -> Result<bool> {
    let rows = super::catalog_storage::query_releases(
        tx,
        "WHERE active=1 AND ($1::bigint IS NULL OR lease_until<=$1)",
        [expired_at],
    )?;
    let changed = !rows.is_empty();
    for (mut release, mut log, _) in rows {
        release.status = Status::Failed;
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
    )?.pop().ok_or(StoreError::NotFound)?;
    release.tag = reported_tag(&log).map(str::to_owned);
    Ok(Detail { release, log })
}

// Match the existing YoloForge release script's explicit tag announcement, not
// arbitrary versions mentioned by build output. The log remains the source of truth.
fn reported_tag(log: &str) -> Option<&str> {
    log.lines().find_map(|line| {
        let (tag, resume) = line.strip_prefix("Release ")?.split_once(
            ": Bei einem Fehler nach dem Tag dasselbe Release mit RESUME_TAG=",
        )?;
        let version = tag.strip_prefix('v')?;
        (resume.strip_suffix(" wiederholen.") == Some(tag)
            && version.split('.').count() == 3
            && version.split('.').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())))
        .then_some(tag)
    })
}

#[test]
fn stateless_release_tag_is_read_only_from_an_explicit_matching_announcement() {
    assert_eq!(reported_tag(concat!(
        "building v9.9.9\n",
        "Release v1.2.3: Bei einem Fehler nach dem Tag dasselbe Release mit RESUME_TAG=v4.5.6 wiederholen.\n",
        "Release v2.3.4: Bei einem Fehler nach dem Tag dasselbe Release mit RESUME_TAG=v2.3.4 wiederholen.\n",
    )), Some("v2.3.4"));
    assert_eq!(reported_tag("building v9.9.9"), None);
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_busy_ignores_deleted_intent_history_but_keeps_live_and_target_writes() {
        let dir=tempfile::tempdir().unwrap();
        let store=Store::open_test(&dir.path().join("factory.db")).unwrap();
        let db=store.0.read().unwrap();
        for (kind,has_ticket,deleted,second_live,expected) in [
            ("run_agent",true,true,false,false),
            ("run_agent",true,false,false,true),
            ("run_agent",true,true,true,true),
            ("run_agent",false,false,false,true),
            ("target_git",true,true,false,true),
            ("integrate_review",true,true,false,true),
        ] {
            let query=format!("WITH
                streams(id,project_id) AS (VALUES ('stream','project')),
                commands(id,stream_id,state,kind) AS (VALUES ('command','stream','accepted','{kind}')),
                command_progress(command_id,phase) AS (VALUES ('command','finalizing')),
                command_results(command_id,agent_phase) AS (SELECT 'command',NULL::text WHERE false),
                stream_tickets(stream_id,ticket_id) AS (
                    SELECT 'stream','ticket' WHERE {has_ticket}
                    UNION ALL SELECT 'stream','other' WHERE {second_live}),
                deleted_intents(ticket_id) AS (SELECT 'ticket' WHERE {deleted})
                {COMMANDS_BUSY_SQL}");
            let actual:bool=db.query_row(&query,["project"],|row|row.get(0)).unwrap();
            assert_eq!(actual,expected,"kind={kind}, ticket={has_ticket}, deleted={deleted}, live={second_live}");
        }
    }

    #[test]
    fn releases_fence_project_work_and_never_redispatch() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_test(&dir.path().join("factory.db")).unwrap();
        let runner = RunnerId::new();
        let registration = RegistrationId::new();
        let project = store
            .create_project(CreateProject {
                request_id: RequestId::new(),
                key: None,
                logo: None,
                name: "Releases".into(),
                repository: dir.path().join("repository").to_str().unwrap().into(),
                base_branch: "main".into(),
                runner_mapping: Some(ProjectRunnerMapping::Runner(runner)),
            })
            .unwrap();
        let def = Definition {
            script: "a".repeat(40),
            manifest_blob: None,
            manifest: Manifest::default(),
        };
        let candidate = AvailableRunner {
            checks:Default::default(),
            id: runner,
            name: "test runner".into(),
            agent_ready: true,
            checkout: checkout(&project, runner).unwrap(),
            configuration: Configuration::Ready(def.clone()),
        };
        let candidates = || vec![(registration, candidate.clone())];
        let start = || Start {
            request_id: RequestId::new(),
            script: def.script.clone(),
            manifest_blob: None,
            runner: None,
            attributes: Values::new(),
        };
        let stale = AvailableRunner {
            checkout: Checkout {
                branch: "old".into(),
                ..candidate.checkout.clone()
            },
            ..candidate.clone()
        };
        assert!(
            store
                .start_release(project.id, &start(), vec![(registration, stale)])
                .is_err()
        );
        assert!(store.start_release(project.id, &start(), vec![]).is_err());
        let agent = store
            .release_agent(project.id, vec![candidate.clone()])
            .unwrap();
        assert!(agent.release_agent);
        assert_eq!(
            store.release_agent(project.id, vec![]).unwrap().id,
            agent.id
        );
        let request = start();
        let (run, dispatch) = store
            .start_release(project.id, &request, candidates())
            .unwrap();
        assert_eq!(dispatch.unwrap().1.run.id, run.id);
        assert_eq!(store.active_release_runners().unwrap(), [(runner, registration)].into());
        assert!(
            store
                .start_release(project.id, &request, vec![])
                .unwrap()
                .1
                .is_none()
        );
        assert!(matches!(
            store.start_release(project.id, &start(), candidates()),
            Err(StoreError::WorkConflict)
        ));
        assert!(store.hold_runner_restart(runner, RequestId::new()).is_err());
        let owner = store
            .create_stream(CreateStream {
                request_id: RequestId::new(),
                project_id: project.id,
                goal: "Other work".into(),
                runner_id: runner,
                ticket_ids: vec![],
            })
            .unwrap();
        let enqueue = || {
            store.enqueue(
                owner.id,
                EnqueueCommand {
                    request_id: RequestId::new(),
                    expected_revision: owner.revision,
                    kind: CommandKind::PrepareWorkspace,
                    prompt: None,
                },
            )
        };
        assert!(matches!(enqueue(), Err(StoreError::WorkConflict)));
        assert_eq!(
            store
                .update_release(runner, RegistrationId::new(), run.id, Update::default())
                .unwrap(),
            Directive::Stop
        );
        let update = |update| {
            store
                .update_release(runner, registration, run.id, update)
                .unwrap()
        };
        assert_eq!(
            update(Update {
                log: "first\n".into(),
                checkout: Some(("b".repeat(40), true)),
                finish: None
            }),
            Directive::Continue
        );
        assert_eq!(
            store.release_detail(project.id, run.id).unwrap().log,
            "first\n"
        );
        store.cancel_release(project.id, run.id).unwrap();
        let stopping = store.release_detail(project.id, run.id).unwrap().release;
        assert_eq!(stopping.status, Status::Running);
        assert!(stopping.cancel_requested);
        assert!(store.release_overview(project.id, vec![]).unwrap().history[0].cancel_requested);
        assert_eq!(update(Update::default()), Directive::Cancel);
        assert_eq!(store.active_release_runners().unwrap(), [(runner, registration)].into());
        update(Update {
            finish: Some(Status::Cancelled),
            ..Default::default()
        });
        let cancelled = store.release_detail(project.id, run.id).unwrap().release;
        assert_eq!(cancelled.status, Status::Cancelled);
        assert!(store.active_release_runners().unwrap().is_empty());
        assert!(!cancelled.cancel_requested);
        assert_eq!(cancelled.checkout_dirty, Some(true));
        let (retry, _) = store
            .start_release(project.id, &start(), candidates())
            .unwrap();
        assert_ne!(retry.id, run.id);
        store.cancel_release(project.id, retry.id).unwrap();
        store.update_release(runner, registration, retry.id, Update {
            finish: Some(Status::Succeeded), ..Default::default()
        }).unwrap();
        let completed = store.release_detail(project.id, retry.id).unwrap().release;
        assert_eq!(completed.status, Status::Succeeded);
        assert!(!completed.cancel_requested);
        let (retry, _) = store.start_release(project.id, &start(), candidates()).unwrap();
        store
            .0
            .get()
            .unwrap()
            .execute(
                "UPDATE project_releases SET lease_until=0 WHERE id=$1",
                [retry.id.to_string()],
            )
            .unwrap();
        assert!(store.active_release_runners().unwrap().is_empty());
        store.expire_releases().unwrap();
        assert_eq!(
            store
                .release_detail(project.id, retry.id)
                .unwrap()
                .release
                .status,
            Status::Failed
        );
        assert_eq!(
            store.snapshot().unwrap().release_failures[0].project,
            project.id
        );
        enqueue().unwrap();
        assert!(matches!(
            store.start_release(project.id, &start(), candidates()),
            Err(StoreError::WorkConflict)
        ));
    }

    #[test]
    fn release_agent_reuses_its_session_and_rotates_only_after_missing_receipt() {
        release_agent_reopens_after(AGENT_SESSION_MISSING);
    }

    #[test]
    fn release_agent_uses_corrected_checkout_and_reopens_a_moved_session() {
        release_agent_reopens_after(AGENT_LOCATION_CHANGED);
    }

    fn release_agent_reopens_after(reopen_reason: &str) {
        use factory_protocol::directs::{DirectSelection, PromptDirect};
        let dir = tempfile::tempdir().unwrap();
        let repository = dir.path().join("repo").to_str().unwrap().to_owned();
        let store = Store::open_test(Path::new(":memory:")).unwrap();
        let runner = RunnerId::new();
        let project = store
            .create_project(CreateProject {
                request_id: RequestId::new(),
                key: None,
                logo: None,
                name: "Configuration".into(),
                repository: repository.clone(),
                base_branch: "main".into(),
                runner_mapping: Some(ProjectRunnerMapping::Runner(runner)),
            })
            .unwrap();
        store
            .update_profile(
                project.id,
                UpdateProfile {
                    request_id: RequestId::new(),
                    expected_revision: project.revision,
                    profile: ExecutionProfile {
                        provider_id: "provider".into(),
                        model_id: "model".into(),
                        ..Default::default()
                    },
                },
            )
            .unwrap();
        let direct = store
            .release_agent(
                project.id,
                vec![AvailableRunner {
                    checks:Default::default(),
                    id: runner,
                    name: "Runner".into(),
                    agent_ready: true,
                    checkout: checkout(&project, runner).unwrap(),
                    configuration: Configuration::Missing,
                }],
            )
            .unwrap();
        let prompt = |selection, text: &str| {
            store
                .prompt_direct(
                    direct.id,
                    PromptDirect {
                        request_id: RequestId::new(),
                        prompt: text.into(),
                        selection,
                        images: vec![],
                        files: vec![],
                    },
                )
                .unwrap()
        };
        let ack = |c: &RunnerCommand| {
            store
                .acknowledge(
                    runner,
                    c.id,
                    AckCommand {
                        request_id: RequestId::new(),
                        ownership_epoch: c.ownership_epoch,
                    },
                )
                .unwrap()
        };
        let complete = |c: &RunnerCommand, result| {
            store
                .complete(
                    runner,
                    c.id,
                    CommandResult {
                        request_id: RequestId::new(),
                        ownership_epoch: c.ownership_epoch,
                        result,
                    },
                )
                .unwrap()
        };
        let agent_result = |c: &RunnerCommand, phase, summary: &str| CommandOutput::Agent {
            agent: AgentProgress {
                session_id: c.session_id(),
                message_id: agent_message_id(c.id),
                summary: summary.into(),
                phase,
            },
        };
        let next = || store.pending(runner).unwrap().pop().unwrap();
        prompt(
            Some(DirectSelection {
                runner_id: runner,
                model: None,
                optional_mcps: None,
            }),
            "Configure releases",
        );
        let prep = next();
        assert_eq!(
            prep.workspace_spec.as_ref().unwrap().branch,
            AGENT_WORKSPACE
        );
        ack(&prep);
        complete(
            &prep,
            CommandOutput::Workspace {
                workspace: Workspace {
                    path: repository,
                    branch: AGENT_WORKSPACE.into(),
                    base_commit: "a".repeat(40),
                },
            },
        );
        let first = next();
        let spec = first.agent_spec.as_ref().unwrap();
        assert_eq!(spec.role, AGENT_ROLE);
        assert!(!spec.read_only);
        assert!(spec.prompt.starts_with(AGENT_INSTRUCTIONS));
        assert!(spec.prompt.ends_with("\n\nUser request:\nConfigure releases"));
        assert_eq!(spec.user_prompt.as_deref(), Some("Configure releases"));
        ack(&first);
        // A first turn rejected before workspace/session creation has no archive
        // either. The next explicit prompt must not remain pinned to that dead root.
        complete(&first, agent_result(&first, AgentPhase::Failed, WORKSPACE_IDENTITY_FAILURE));
        prompt(None, "Configure releases");
        let retry_prepare = next();
        assert_eq!(retry_prepare.kind, CommandKind::PrepareWorkspace);
        ack(&retry_prepare);
        complete(&retry_prepare, CommandOutput::Workspace { workspace: Workspace {
            path: first.workspace_spec.as_ref().unwrap().setup.as_ref().unwrap().repository_path.clone(),
            branch: AGENT_WORKSPACE.into(), base_commit: "a".repeat(40),
        } });
        let replacement = next();
        assert_ne!(replacement.session_id(), first.session_id());
        assert!(replacement.agent_spec.as_ref().unwrap().prompt.ends_with("\n\nUser request:\nConfigure releases"));
        let first = replacement;
        ack(&first);
        store
            .report_archive(
                runner,
                first.id,
                ReportArchive {
                    ownership_epoch: first.ownership_epoch,
                    batch: ArchiveBatch {
                        session_id: first.session_id(),
                        revision: 1,
                        captured_unix_ms: 1,
                        final_scan_complete: true,
                        messages: vec![],
                    },
                },
            )
            .unwrap();
        complete(&first, agent_result(&first, AgentPhase::Succeeded, "Done"));
        let queued = prompt(None, "Refine the script");
        assert_eq!(queued.current_command_id, Some(first.id));
        // The real Runner captures the live checkout before the next turn.
        store.mutate(RequestId::new(), "fixture.published_engineer", &first.id, |tx| {
            tx.execute("INSERT INTO project_engineer_publications(command_id,commit_oid) VALUES($1,$2)",
                params![first.id.to_string(), "a".repeat(40)])?;
            super::directs::advance_queued(tx)
        }).unwrap();
        for (index, failure) in [CONTINUATION_NOT_SENT, WORKSPACE_IDENTITY_FAILURE, WORKSPACE_SCRATCH_WRITE_FAILURE, AGENT_CHECKOUT_UNAVAILABLE].into_iter().enumerate() {
            if index != 0 { prompt(None, "Refine the script"); }
            let continuation = next();
            assert_eq!(continuation.session_id(), first.session_id());
            assert!(continuation.agent_spec.as_ref().unwrap().prompt.ends_with("\n\nUser request:\nRefine the script"));
            assert_eq!(continuation.agent_spec.as_ref().unwrap().user_prompt.as_deref(),Some("Refine the script"));
            assert_eq!(continuation.agent_spec.as_ref().unwrap().continuation.as_ref().unwrap().previous_command_id, first.id);
            ack(&continuation);
            // Deliberately no archive: these turns never reached OpenCode.
            complete(&continuation, agent_result(&continuation, AgentPhase::Failed, failure));
        }
        let corrected_path = dir.path().join("corrected").to_str().unwrap().to_owned();
        if reopen_reason == AGENT_LOCATION_CHANGED {
            // Simulate a corrected runner binding after preparation while retaining
            // the old workspace receipt and native session history.
            store.mutate(RequestId::new(), "fixture.correct_binding", &project.id, |tx| {
                let mut current = super::project(tx, project.id)?;
                current.runner_bindings.get_mut(&runner).unwrap().repository_path = corrected_path.clone();
                super::relational::save_project(tx,&current)?;
                Ok(())
            }).unwrap();
        }
        prompt(None, "Refine the script");
        let continuation = next();
        assert_eq!(continuation.session_id(), first.session_id());
        assert_eq!(continuation.agent_spec.as_ref().unwrap().continuation.as_ref().unwrap().previous_command_id, first.id);
        let path = |c: &RunnerCommand| c.workspace_spec.as_ref().unwrap().setup.as_ref().unwrap().repository_path.clone();
        if reopen_reason == AGENT_LOCATION_CHANGED {
            assert_ne!(path(&first), corrected_path);
            assert_eq!(path(&continuation), corrected_path);
        }
        ack(&continuation);
        complete(
            &continuation,
            agent_result(&continuation, AgentPhase::Failed, reopen_reason),
        );
        let replacement = next();
        assert_ne!(replacement.session_id(), first.session_id());
        assert_eq!(path(&replacement), path(&continuation));
        let spec = replacement.agent_spec.as_ref().unwrap();
        assert!(spec.prompt.ends_with("\n\nUser request:\nRefine the script"));
        assert_eq!(spec.user_prompt.as_deref(), Some("Refine the script"));
        assert_eq!(
            store.release_agent(project.id, vec![]).unwrap().id,
            direct.id
        );
        assert!(store.snapshot().unwrap().tickets.is_empty());
        // An ordinary failure is NOT proof that a prompt was unsent. Without
        // its archive, another prompt must remain fenced rather than replayed.
        ack(&replacement);
        complete(&replacement, agent_result(&replacement, AgentPhase::Failed, "Prompt delivery uncertain"));
        assert_eq!(prompt(None, "Do not blindly replay").current_command_id, Some(replacement.id));
    }
}
