use super::*;

impl Store {
    pub(in crate::store) fn verify_git_root(&self, root: &Path) -> anyhow::Result<()> {
        let mut db_lease = self
            .0
            .read()
            .map_err(|_| anyhow::anyhow!("Cannot verify Factory Git storage"))?;
        let db = db_lease.read_transaction()?;
        // A cutover is explicit startup maintenance, not a scheduler query.
        // Read a bounded page and also check the complete object graph in each copied store.
        let mut cursor = String::new();
        loop {
            let projects = db.prepare("SELECT project_id,head FROM project_sync WHERE project_id>$1 ORDER BY project_id LIMIT 32")?
                .query_map([&cursor], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)))?
                .collect::<pg::Result<Vec<_>>>()?;
            if projects.is_empty() {
                break;
            }
            for (project, head) in projects {
                let repo = root.join(&project);
                let mut oid_cursor = String::new();
                let mut first = true;
                loop {
                    let oids = db.prepare("SELECT oid FROM (
                        SELECT head AS oid FROM project_sync WHERE project_id=$1 AND head>$2
                        UNION SELECT observed_oid FROM project_sync_sources WHERE project_id=$1 AND observed_oid>$2
                        UNION SELECT replaced_oid FROM project_sync_sources WHERE project_id=$1 AND replaced_oid>$2
                        UNION SELECT oid FROM project_sync_conflicts WHERE project_id=$1 AND oid>$2
                        UNION SELECT oid FROM project_integrations WHERE project_id=$1 AND oid>$2
                        UNION SELECT resolution_oid FROM project_integrations WHERE project_id=$1 AND resolution_oid>$2
                        UNION SELECT result_oid FROM project_integrations WHERE project_id=$1 AND result_oid>$2
                    ) commits ORDER BY oid LIMIT 128")?.query_map(params![project,oid_cursor], |r| r.get::<_, String>(0))?
                        .collect::<pg::Result<Vec<_>>>()?;
                    if oids.is_empty() {
                        break;
                    }
                    if first {
                        first = false;
                        anyhow::ensure!(
                            git(&repo, &["rev-parse", "--is-bare-repository"]).ok()
                                == Some((true, "true".into())),
                            "Cannot switch Factory Git storage: copy the bare repository to {}",
                            repo.display()
                        );
                    }
                    for oid in oids {
                        let pin = format!("refs/factory/commits/{oid}");
                        anyhow::ensure!(
                            valid_git_oid(&oid)
                                && git(&repo, &["rev-parse", "--verify", &pin]).ok()
                                    == Some((true, oid.clone())),
                            "Cannot switch Factory Git storage: {} lacks retained commit {oid}",
                            repo.display()
                        );
                        oid_cursor = oid;
                    }
                }
                if head.is_some() || !first {
                    anyhow::ensure!(
                        git(&repo, &["fsck", "--full", "--no-dangling"]).is_ok_and(|(ok, _)| ok),
                        "Cannot switch Factory Git storage: copy and verify {}",
                        repo.display()
                    );
                }
                cursor = project;
            }
        }
        Ok(())
    }

    pub(crate) fn repair_sync(&self, id: ProjectId, input: wire::Repair) -> Result<wire::State> {
        if input.runners.len() > 128 {
            return Err(StoreError::Invalid(
                "Zu viele Runner für einen Sync-Auftrag",
            ));
        }
        let result = self.mutate(
            input.request_id,
            &format!("project.sync.repair/{id}"),
            &input,
            |db| {
                let config = project(db, id)?;
                let mut s = state(db, id)?.ok_or(StoreError::NotFound)?;
                // Live queue/target activity is read metadata, not part of a repair
                // receipt. Never duplicate it into historical request storage.
                s.integration = Default::default();
                s.local_targets = Default::default();
                if s.revision != input.revision {
                    return Err(StoreError::WorkConflict);
                }
                let head = if s.head.is_none() && s.conflict.is_empty() && input.selected.is_some()
                {
                    input
                        .selected
                        .clone()
                        .filter(|oid| s.observed.values().any(|tip| tip == oid))
                } else if s.conflict.is_empty() {
                    if input.selected.is_some() {
                        return Err(StoreError::WorkConflict);
                    }
                    s.head.clone()
                } else {
                    Some(
                        input
                            .selected
                            .clone()
                            .filter(|oid| s.conflict.contains(oid))
                            .ok_or(StoreError::Invalid(
                                "In Sync ausdrücklich eine gespeicherte Projektquelle auswählen",
                            ))?,
                    )
                }
                .ok_or(StoreError::Invalid(
                    "Noch kein gespeicherter Projektstand vorhanden",
                ))?;
                let repo = self.sync_repo(id, &head)?;
                keep(&repo, &head)?;
                for (source, tip) in &s.observed {
                    if tip != &head {
                        s.replace.insert(source.clone(), tip.clone());
                    }
                }
                s.head = Some(head);
                s.conflict.clear();
                for runner in &input.runners {
                    let key = runner.to_string();
                    // This job supersedes the earlier checkout attempt. Keep the queue
                    // as the readiness blocker and surface any newly reported failure.
                    s.blocked.remove(&key);
                    s.repairs.insert(key.clone(), input.request_id);
                    db.execute(
                        "DELETE FROM project_sync_ready WHERE project_id=$1 AND runner_id=$2",
                        params![id.to_string(), key],
                    )?;
                }
                s.revision = s.revision.checked_add(1).ok_or(StoreError::Internal)?;
                save(db, id, &s)?;
                mark_managed(db, config, &s)?;
                append_event(db, "project.sync", &id.to_string(), &s.revision)?;
                Ok(s)
            },
        );
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }

    pub(crate) fn complete_sync_repair(
        &self,
        runner: RunnerId,
        id: ProjectId,
        input: wire::RepairReceipt,
    ) -> Result<()> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        project(&db, id)?;
        let mut s = state(&db, id)?.ok_or(StoreError::NotFound)?;
        if s.head.as_deref() != Some(&input.oid) || !s.conflict.is_empty() {
            return Err(StoreError::WorkConflict);
        }
        if !s.repairs.contains_key(&runner.to_string()) {
            // A replay of an old successful receipt must not refresh readiness
            // or clear a failure reported after that job finished.
            return Ok(());
        }
        if let Some(request) = s.repairs.get(&runner.to_string()) {
            if *request != input.request_id {
                return Err(StoreError::WorkConflict);
            }
            s.repairs.remove(&runner.to_string());
            s.blocked.remove(&runner.to_string());
            s.revision = s.revision.checked_add(1).ok_or(StoreError::Internal)?;
            save(&db, id, &s)?;
            append_event(&db, "project.sync", &id.to_string(), &s.revision)?;
        }
        db.execute("INSERT INTO project_sync_ready VALUES($1,$2,$3,$4) ON CONFLICT(project_id,runner_id) DO UPDATE SET oid=excluded.oid,seen_ms=excluded.seen_ms",
            params![id.to_string(), runner.to_string(), input.oid, crate::unix_ms()])?;
        db.commit()?;
        self.wake_scheduler();
        Ok(())
    }
    pub(crate) fn project_sync_status(
        &self,
        project: ProjectId,
    ) -> Result<(Option<wire::State>, Overview, bool, Vec<wire::SyncDelay>)> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let state = state(&tx, project)?;
        let overview = Overview::load_receipts(
            &tx,
            state
                .clone()
                .map(|state| (project, state))
                .into_iter()
                .collect(),
            Some(vec![project.to_string()]),
        )?;
        let requires_input = super::super::project_sync_storage::requires_input(&tx, project)?;
        let delays = super::super::project_sync_storage::sync_delays(&tx, project)?;
        tx.commit()?;
        Ok((state, overview, requires_input, delays))
    }
    pub(in crate::store) fn sync_repo(&self, id: ProjectId, oid: &str) -> Result<PathBuf> {
        let repo = self.2.join(id.to_string());
        fs::create_dir_all(&repo).map_err(|_| StoreError::Internal)?;
        if !repo.join("HEAD").is_file() {
            checked(
                &repo,
                &[
                    "init",
                    "--bare",
                    if oid.len() == 64 {
                        "--object-format=sha256"
                    } else {
                        "--object-format=sha1"
                    },
                ],
            )?;
        }
        Ok(repo)
    }

    pub(crate) fn git_transport_repository(&self, id: ProjectId, format: &str) -> Result<PathBuf> {
        if !matches!(format, "sha1" | "sha256") {
            return Err(StoreError::Invalid("Ungültiges Git-Objektformat"));
        }
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let head = db
            .query_row(
                "SELECT s.head FROM active_projects p LEFT JOIN project_sync s ON s.project_id=p.id
            WHERE p.id=$1",
                [id.to_string()],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .ok_or(StoreError::NotFound)?
            .unwrap_or_else(|| "0".repeat(if format == "sha256" { 64 } else { 40 }));
        drop(db);
        drop(db_lease);
        // Only resolves/initializes the normal project object store. Git's own
        // HTTP backend negotiates and streams directly; no exported copy/cache.
        self.sync_repo(id, &head)
    }

    pub(crate) fn sync_comparison<'a>(
        &self,
        id: ProjectId,
        head: &str,
        commits: impl IntoIterator<Item = &'a str>,
    ) -> wire::CommitComparison {
        let commits = commits
            .into_iter()
            .filter(|oid| *oid != head)
            .collect::<std::collections::BTreeSet<_>>();
        let observations = commits
            .iter()
            .map(|oid| ((*oid).to_owned(), self.distance_observation(id, head, oid)))
            .collect();
        let errors = commits
            .iter()
            .filter_map(|oid| {
                self.distance_error(id, head, oid)
                    .map(|error| ((*oid).to_owned(), error))
            })
            .collect();
        let distances = commits
            .into_iter()
            .filter_map(|oid| {
                self.observed_distance(id, head, oid)
                    .map(|distance| (oid.to_owned(), distance))
            })
            .collect();
        wire::CommitComparison {
            head: head.into(),
            distances,
            observations,
            errors,
        }
    }

    pub(crate) fn sync_projects(&self, runner: RunnerId) -> Result<Vec<wire::Project>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        // Only this runner's paths may leave the Factory. Bootstrap, however,
        // must account for assignments to every runner.
        let projects=db.prepare("SELECT p.id,p.base_branch,p.repository,b.repository_path,m.path,
            CASE WHEN s.runner_id=$1 THEN s.repository_source END,
            s.project_id IS NULL AND NOT EXISTS(SELECT 1 FROM project_runner_bindings WHERE project_id=p.id)
                AND NOT EXISTS(SELECT 1 FROM project_mirrors WHERE project_id=p.id)
            FROM projects p LEFT JOIN project_setups s ON s.project_id=p.id
            LEFT JOIN project_runner_bindings b ON b.project_id=p.id AND b.runner_id=$1
            LEFT JOIN project_mirrors m ON m.project_id=p.id AND m.runner_id=$1
            WHERE NOT p.deleted AND (s.runner_id=$1
            OR p.repository='factory:managed' OR p.repository LIKE 'https://%'
             OR p.repository LIKE 'ssh://%' OR p.repository LIKE 'git@%'
             OR b.project_id IS NOT NULL OR m.project_id IS NOT NULL) ORDER BY p.rowid")?
            .query_map([runner.to_string()],|r|Ok(RunnerSources {
                id:r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                branch:r.get(1)?,repository:r.get(2)?,binding:r.get(3)?,mirror:r.get(4)?,
                setup:r.get(5)?,unassigned:r.get(6)?,
            }))?.collect::<pg::Result<Vec<_>>>()?;
        let mut current_states = super::super::project_sync_storage::query_base(
            &db,
            "WHERE p.project_id=ANY($1::text[])",
            [projects
                .iter()
                .map(|project| project.id.to_string())
                .collect::<Vec<_>>()],
        )?;
        let mut result = Vec::new();
        for p in projects {
            let s = current_states.remove(&p.id).unwrap_or_default();
            let mut spec = p.resolve(s);
            if spec.initialize {
                let preparing: bool = db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
                    JOIN command_workspaces w ON w.command_id=c.id
                    WHERE s.project_id=$1 AND c.state IN ('pending','accepted')
                    AND w.setup_source='factory:managed')",
                    [spec.id.to_string()],
                    |r| r.get(0),
                )?;
                spec.initialize = !preparing;
            }
            result.push(spec);
        }
        Ok(result)
    }

    /// Automatic bootstrap/recovery, never called by runner polling. Compute
    /// against a read snapshot, then recheck both inputs in a short transaction.
    pub fn refresh_project_sync_step(&self, id: ProjectId) -> Result<()> {
        let input = {
            let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
            let db = db_lease
                .read_transaction()
                .map_err(|_| StoreError::Internal)?;
            // A confirmed managed repository has no bootstrap work. In
            // particular checkout receipts cannot change this decision.
            let projects = super::super::relational::query_projects(
                &db,
                "WHERE NOT p.deleted
                AND NOT (p.repository='factory:managed' AND EXISTS(
                    SELECT 1 FROM project_sync s WHERE s.project_id=p.id AND s.head IS NOT NULL
                    AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=p.id)))
                AND p.id=$1 AND (
                    EXISTS(SELECT 1 FROM project_setups s WHERE s.project_id=p.id)
                    OR p.repository='factory:managed' OR p.repository LIKE 'https://%'
                    OR p.repository LIKE 'ssh://%' OR p.repository LIKE 'git@%')
                ORDER BY p.id",
                [id.to_string()],
            )?;
            projects
                .into_iter()
                .map(|p| Ok((state(&db, p.id)?, p)))
                .collect::<Result<Vec<_>>>()?
        };
        for (before, p) in input {
            let mut next = before.clone().unwrap_or_default();
            if !next.conflict.is_empty() || next.head.is_none() && next.bootstrap_ms != 0 {
                evaluate_bootstrap(
                    &self.2.join(p.id.to_string()),
                    &p,
                    &mut next,
                    crate::unix_ms(),
                )?;
            }
            let managed = next
                .head
                .as_deref()
                .filter(|_| next.conflict.is_empty() && p.repository != "factory:managed")
                .is_some_and(|head| {
                    super::super::read_observations::git_output(
                        &self.2.join(p.id.to_string()),
                        &["cat-file", "-e", &format!("{head}^{{commit}}")],
                    )
                    .is_some()
                });
            if before.as_ref() == Some(&next) && !managed {
                continue;
            }
            let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
            let db = connection.transaction()?;
            if project(&db, p.id)?.revision != p.revision || state(&db, p.id)? != before {
                // The committed intervening event has queued another pass.
                continue;
            }
            if before.as_ref() != Some(&next) {
                next.revision = next.revision.checked_add(1).ok_or(StoreError::Internal)?;
                save(&db, p.id, &next)?;
                append_event(&db, "project.sync", &p.id.to_string(), &next.revision)?;
            }
            if managed {
                mark_managed(&db, p, &next)?;
            }
            db.commit()?;
        }
        Ok(())
    }

    pub(crate) fn sync_offer(
        &self,
        runner: RunnerId,
        id: ProjectId,
        input: wire::Input,
    ) -> Result<wire::State> {
        let source_key = |spec: &wire::Project| -> Result<String> {
            if spec.authoritative {
                return Err(StoreError::Invalid("Bestätigter Factory-Stand: Änderungen müssen zur Projektintegration eingereicht werden"));
            }
            if input.source == "external" && spec.external.is_some() {
                Ok("external".into())
            } else if input.source == "cache" || (input.source == "legacy" && spec.legacy.is_some())
            {
                Ok(format!("{runner}/{}", input.source))
            } else if let Some(index) = input
                .source
                .strip_prefix("local-")
                .and_then(|n| n.parse::<usize>().ok())
            {
                let path = spec.local.get(index).ok_or(StoreError::NotFound)?;
                Ok(format!(
                    "{runner}/local/{:x}",
                    Sha256::digest(path.as_bytes())
                ))
            } else {
                Err(StoreError::Invalid("Unbekannte Git-Quelle"))
            }
        };
        if !valid_git_oid(&input.oid) {
            return Err(StoreError::Invalid("Ungültiger Git-Commit"));
        }
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let p = project(&db, id)?;
        let s = state(&db, id)?.unwrap_or_default();
        let key = source_key(&sources(&p, runner, s.clone()))?;
        let previous = s.observed.get(&key).cloned();
        let repo = self.sync_repo(id, &input.oid)?;
        drop(db);
        drop(db_lease);
        if !git(
            &repo,
            &["cat-file", "-e", &format!("{}^{{commit}}", input.oid)],
        )?
        .0
        {
            return Err(StoreError::Invalid(
                "Git-Commit fehlt; zuerst über den Factory-Git-Remote pushen",
            ));
        }
        keep(&repo, &input.oid)?;
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let current = project(&db, id)?;
        let mut s = state(&db, id)?.unwrap_or_default();
        if p.repository != current.repository
            || p.base_branch != current.base_branch
            || source_key(&sources(&current, runner, s.clone()))? != key
        {
            return Err(StoreError::WorkConflict);
        }
        let changed = s.observed.get(&key) != Some(&input.oid);
        if changed {
            if s.observed.get(&key) != previous.as_ref() {
                return Err(StoreError::WorkConflict);
            }
            // Keep the losing tip suppressed until that source reports a different value.
            s.replace.remove(&key);
            s.observed.insert(key, input.oid);
            let now = crate::unix_ms();
            if s.bootstrap_ms == 0 {
                s.bootstrap_ms = now;
            }
            evaluate_bootstrap(&repo, &current, &mut s, now)?;
            s.revision = s.revision.checked_add(1).ok_or(StoreError::Internal)?;
            save(&db, id, &s)?;
            append_event(&db, "project.sync", &id.to_string(), &s.revision)?;
        }
        db.commit()?;
        drop(connection);
        if changed {
            self.wake_scheduler();
        }
        Ok(s)
    }

    pub(crate) fn sync_report(
        &self,
        runner: RunnerId,
        id: ProjectId,
        oid: &str,
        error: Option<&str>,
    ) -> Result<()> {
        if error.is_some_and(|text| text.is_empty() || text.len() > 16_384) {
            return Err(StoreError::Invalid("Ungültiger Projekt-Sync-Blocker"));
        }
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        // Serialize the acknowledgement with head changes. Never rewrite
        // other runners, bootstrap sources or conflicts to record a receipt.
        let (head, conflict) = db
            .query_row(
                "SELECT COALESCE(s.head,''),EXISTS(
            SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=s.project_id)
            FROM project_sync s JOIN active_projects p ON p.id=s.project_id
            WHERE s.project_id=$1 FOR NO KEY UPDATE OF s",
                [id.to_string()],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)),
            )
            .optional()?
            .ok_or(StoreError::NotFound)?;
        if head != oid || error.is_none() && conflict {
            return Err(StoreError::WorkConflict);
        }
        let changed = if let Some(reason) = error {
            db.execute("INSERT INTO project_sync_runner_state AS r(project_id,runner_key,blocked_reason)
                VALUES($1,$2,$3) ON CONFLICT(project_id,runner_key) DO UPDATE SET blocked_reason=excluded.blocked_reason
                WHERE r.blocked_reason IS DISTINCT FROM excluded.blocked_reason",
                params![id.to_string(),runner.to_string(),reason])?>0
        } else {
            db.query_row("WITH cleared AS (DELETE FROM project_sync_runner_state
                WHERE project_id=$1 AND runner_key=$2 AND repair_request IS NULL RETURNING 1),
                retained AS (UPDATE project_sync_runner_state SET blocked_reason=NULL
                WHERE project_id=$1 AND runner_key=$2 AND repair_request IS NOT NULL AND blocked_reason IS NOT NULL RETURNING 1)
                SELECT EXISTS(SELECT 1 FROM cleared) OR EXISTS(SELECT 1 FROM retained)",
                params![id.to_string(),runner.to_string()],|r|r.get::<_,bool>(0))?
        };
        if changed {
            super::super::sync_targets::changed(&db, id)?;
        }
        if error.is_some() {
            db.execute(
                "DELETE FROM project_sync_ready WHERE project_id=$1 AND runner_id=$2",
                params![id.to_string(), runner.to_string()],
            )?;
            db.commit()?;
            return Ok(());
        }
        if !valid_git_oid(oid) {
            return Err(StoreError::WorkConflict);
        }
        let now = crate::unix_ms();
        let was_ready=db.execute("INSERT INTO project_sync_ready AS r VALUES($1,$2,$3,$4)
            ON CONFLICT(project_id,runner_id) DO UPDATE SET oid=excluded.oid,seen_ms=excluded.seen_ms
            WHERE r.oid IS DISTINCT FROM excluded.oid OR r.seen_ms=0",
            params![id.to_string(),runner.to_string(),oid,now])?==0;
        if !was_ready {
            db.sync_project_on_commit(id);
            db.query_row(
                "SELECT factory_background_project($1)",
                [id.to_string()],
                |_| Ok(()),
            )?;
            db.wake_inbox_on_commit(runner);
        }
        db.commit()?;
        drop(connection);
        if !was_ready {
            self.wake_scheduler();
        }
        Ok(())
    }

    pub(crate) fn resolve_sync(&self, id: ProjectId, input: wire::Resolve) -> Result<wire::State> {
        let selected = input.commit.ok_or(StoreError::Invalid(
            "In Sync ausdrücklich eine gespeicherte Projektquelle auswählen",
        ))?;
        self.repair_sync(
            id,
            wire::Repair {
                request_id: RequestId::new(),
                revision: input.revision,
                runners: vec![],
                selected: Some(selected),
            },
        )
    }
}
