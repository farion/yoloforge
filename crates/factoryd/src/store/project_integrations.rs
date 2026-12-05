use super::{project_sync as git, *};
use factory_protocol::project_sync::{self as wire, IntegrationStatus as Status};
use std::path::Path;

const FIELDS: &str = "sequence,source,command_id,oid,status,base_oid,resolution_oid,result_oid";

fn decode(row: &pg::Row) -> pg::Result<wire::Integration> {
    Ok(wire::Integration {
        sequence: row.get(0)?, source: row.get(1)?, command: row.get::<_, Option<String>>(2)?
            .map(|s| s.parse().map_err(|_| pg::Error::Conversion)).transpose()?,
        oid: row.get(3)?, status: match row.get::<_, String>(4)?.as_str() {
            "queued" => Status::Queued, "conflict" => Status::Conflict,
            "proposed" => Status::Proposed, "integrated" => Status::Integrated,
            _ => return Err(pg::Error::Conversion),
        }, base: row.get(5)?, resolution: row.get(6)?, result: row.get(7)?, merger_retry_available: false,
    })
}

fn entry(db: &Connection, project: ProjectId, sequence: u64) -> Result<wire::Integration> {
    db.query_row(&format!("SELECT {FIELDS} FROM project_integrations WHERE project_id=$1 AND sequence=$2"),
        params![project.to_string(), sequence], decode).optional()?.ok_or(StoreError::NotFound)
}

pub(super) fn intent_entry(db: &Connection, source: CommandId) -> Result<Option<wire::Integration>> {
    Ok(db.query_row(&format!("SELECT {FIELDS} FROM project_integrations WHERE command_id=$1"),
        [source.to_string()], decode).optional()?)
}

fn base(db: &Connection, project: ProjectId) -> Result<String> {
    db.query_row("SELECT s.head FROM project_sync s JOIN active_projects p ON p.id=s.project_id
        WHERE s.project_id=$1 AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=s.project_id)",
        [project.to_string()], |r| r.get::<_, Option<String>>(0)).optional()?.flatten()
        .ok_or(StoreError::Invalid("Bestätigter Factory-Stand fehlt; Projekt-Sync in der Inbox prüfen"))
}

fn advance(db: &Transaction<'_>, project: ProjectId, old: &str, new: &str) -> Result<()> {
    if old == new { return Ok(()); }
    let revision: u64 = db.query_row("UPDATE project_sync SET head=$1,revision=revision+1
        WHERE project_id=$2 AND head=$3 RETURNING revision", params![new,project.to_string(),old], |r| r.get(0))?;
    append_event(db, "project.sync", &project.to_string(), &revision)?;
    Ok(())
}

fn validate_resolution(repo: &Path, base: &str, source: &str, resolution: &str) -> Result<()> {
    if !valid_git_oid(base) || !valid_git_oid(resolution)
        || !git::ancestor(repo, base, resolution)? || !git::ancestor(repo, source, resolution)? {
        return Err(StoreError::Invalid("Die Konfliktlösung muss sowohl die gepinnte Factory-Basis als auch den eingereichten Commit enthalten"));
    }
    Ok(())
}

impl Store {
    pub(crate) fn integrations(&self, project: ProjectId, query: wire::IntegrationQuery) -> Result<wire::IntegrationPage> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let mut stmt = db.prepare(&format!("SELECT {FIELDS}, ({PERSONAL_RETRYABLE}) FROM project_integrations i
            WHERE project_id=$1 AND sequence<$2 ORDER BY sequence DESC LIMIT 33"))?;
        let mut entries = stmt.query_map(params![project.to_string(),query.before.unwrap_or(i64::MAX as u64)], |row| {
            let mut item = decode(row)?;
            item.merger_retry_available = row.get(8)?;
            Ok(item)
        })?
            .collect::<pg::Result<Vec<_>>>()?;
        let next_before = if entries.len() == 33 { entries.pop(); entries.last().map(|r| r.sequence) } else { None };
        let repo = self.3.join(project.to_string());
        let factory_git_path = repo.canonicalize().ok().and_then(|path| path.into_os_string().into_string().ok());
        Ok(wire::IntegrationPage { entries, next_before, factory_git_path,
            factory_filesystem: wire::FilesystemScope::current(), runner_storage: Default::default() })
    }

    fn import_integration(&self, project: ProjectId, oid: &str, bundle: &Path) -> Result<std::path::PathBuf> {
        if !valid_git_oid(oid) { return Err(StoreError::Invalid("Ungültiger Commit")); }
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let head = base(&db, project)?;
        drop(db);
        if head.len() != oid.len() { return Err(StoreError::Invalid("Das Git-Objektformat passt nicht zur Factory")); }
        let repo = self.sync_repo(project, &head)?;
        let path = bundle.to_str().ok_or(StoreError::Internal)?;
        let advertised = git::checked(&repo, &["bundle", "list-heads", path])?;
        if advertised.lines().count() != 1 || advertised.split_once(' ').map(|(oid,_)| oid) != Some(oid) {
            return Err(StoreError::Invalid("Bundle enthält nicht genau den eingereichten Commit"));
        }
        if !git::git(&repo, &["cat-file", "-e", oid])?.0 {
            git::checked(&repo, &["bundle", "unbundle", path])?;
        }
        if git::checked(&repo, &["cat-file", "-t", oid])? != "commit" {
            return Err(StoreError::Invalid("Nur Commits können eingereicht werden"));
        }
        git::keep(&repo, oid)?;
        Ok(repo)
    }

    fn queue_integration(db: &Transaction<'_>, project: ProjectId, source: &str, command: Option<CommandId>, oid: &str) -> Result<u64> {
        base(db, project)?;
        let command = command.map(|id| id.to_string());
        db.execute("INSERT INTO project_integrations(project_id,source,command_id,oid) VALUES($1,$2,$3,$4)
            ON CONFLICT(project_id,source,oid) DO NOTHING", params![project.to_string(),source,command,oid])?;
        Ok(db.query_row("SELECT sequence FROM project_integrations WHERE project_id=$1 AND source=$2 AND oid=$3",
            params![project.to_string(),source,oid], |r| r.get(0))?)
    }

    pub(crate) fn submit_personal(&self, project: ProjectId, input: wire::PersonalSubmission, bundle: &Path) -> Result<wire::Integration> {
        self.import_integration(project, &input.oid, bundle)?;
        let mut conn = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = conn.transaction()?;
        let id = Self::queue_integration(&db, project, &format!("personal/{}", input.runner), None, &input.oid)?;
        db.commit()?;
        drop(conn);
        self.wake_scheduler();
        entry(&*self.0.read().map_err(|_| StoreError::Internal)?, project, id)
    }

    pub(crate) fn submit_intent(&self, project: ProjectId, runner: RunnerId, input: wire::IntentSubmission, bundle: &Path) -> Result<wire::Integration> {
        // Check the command before unpacking a potentially large request and
        // repeat the ownership check under the write lock before committing.
        {
            let mut connection = self.0.read().map_err(|_| StoreError::Internal)?;
            let db = connection.read_transaction()?;
            delivery_command(&db, project, runner, &input)?;
        }
        let repo = self.import_integration(project, &input.oid, bundle)?;
        if let Some(pinned) = input.base.as_deref() {
            let mut connection = self.0.read().map_err(|_| StoreError::Internal)?;
            let db = connection.read_transaction()?;
            let cmd = delivery_command(&db, project, runner, &input)?;
            let source = if let Some((_, _, source)) = personal_merger(&cmd) { source.to_owned() }
                else {
                    let (_, source) = merger::reviewed_source(&db, &cmd)?.ok_or(StoreError::WorkConflict)?;
                    intent_entry(&db, source.id)?.ok_or(StoreError::WorkConflict)?.oid
                };
            drop(db);
            drop(connection);
            validate_resolution(&repo, pinned, &source, &input.oid)?;
        }
        let mut conn = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = conn.transaction()?;
        let cmd = delivery_command(&db, project, runner, &input)?;
        if let Some((sequence, pinned, oid)) = personal_merger(&cmd) {
            let row = entry(&db, project, sequence)?;
            if row.status == Status::Proposed && row.resolution.as_deref() == Some(&input.oid) { return Ok(row); }
            if row.status != Status::Conflict || row.base.as_deref() != Some(pinned) || row.oid != oid {
                return Err(StoreError::WorkConflict);
            }
            let row = db.query_row(&format!("UPDATE project_integrations SET status='proposed',resolution_oid=$1
                WHERE sequence=$2 RETURNING {FIELDS}"), params![input.oid,sequence], decode)?;
            db.commit()?;
            self.wake_scheduler();
            return Ok(row);
        }
        let (_, source) = merger::reviewed_source(&db, &cmd)?.ok_or(StoreError::WorkConflict)?;
        let sequence = if direct_merge_source(&cmd).is_some() && input.base.is_none() {
            // A retry can only resubmit the same immutable snapshot.
            if let Some(row) = intent_entry(&db, source.id)? {
                if row.oid != input.oid { return Err(StoreError::WorkConflict); }
                row.sequence
            } else {
                Self::queue_integration(&db, project, &format!("intent/{}", source.id), Some(source.id), &input.oid)?
            }
        } else if reviewed_merger(&cmd) {
            let row = intent_entry(&db, source.id)?.ok_or(StoreError::WorkConflict)?;
            let pinned = input.base.as_deref().ok_or(StoreError::WorkConflict)?;
            if row.status == Status::Integrated || row.status == Status::Proposed && row.resolution.as_deref() == Some(&input.oid) {
                return Ok(row);
            }
            if row.status != Status::Conflict || (row.base.as_deref() != Some(pinned) && base(&db, project)? != pinned) {
                return Err(StoreError::WorkConflict);
            }
            db.execute("UPDATE project_integrations SET status='proposed',resolution_oid=$1,base_oid=$2 WHERE sequence=$3",
                params![input.oid,pinned,row.sequence])?;
            row.sequence
        } else { return Err(StoreError::WorkConflict); };
        db.commit()?;
        drop(conn);
        self.wake_scheduler();
        entry(&*self.0.read().map_err(|_| StoreError::Internal)?, project, sequence)
    }

    /// Git can be expensive. Build the candidate without the database writer
    /// lock, then compare the exact target and queue row before changing either.
    fn process_integration(&self, project: ProjectId, sequence: u64) -> Result<wire::Integration> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let row = entry(&db, project, sequence)?;
        if row.status != Status::Queued { return Ok(row); }
        let head = base(&db, project)?;
        drop(db);
        let repo = self.sync_repo(project, &head)?;
        let merged = git::merge_tips(&repo, &head, std::slice::from_ref(&row.oid))?;
        if let Some(commit) = &merged { git::keep(&repo, commit)?; }
        let mut conn = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = conn.transaction()?;
        let paused: bool = db.query_row("SELECT paused FROM active_projects WHERE id=$1", [project.to_string()], |r| r.get(0))?;
        if paused || entry(&db, project, sequence)?.status != Status::Queued || base(&db, project)? != head {
            return entry(&db, project, sequence);
        }
        if let Some(commit) = &merged { advance(&db, project, &head, commit)?; }
        let row = db.query_row(&format!("UPDATE project_integrations SET status=$1,base_oid=$2,result_oid=$3
            WHERE sequence=$4 RETURNING {FIELDS}"),
            params![if merged.is_some() { "integrated" } else { "conflict" },head,merged,sequence], decode)?;
        db.commit()?;
        self.wake_scheduler();
        Ok(row)
    }

    pub fn integration_tick(&self) -> Result<()> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let now = super::super::unix_ms();
        let rows = db.prepare("SELECT i.project_id,i.sequence FROM project_integrations i
            JOIN active_projects p ON p.id=i.project_id WHERE i.status='queued' AND NOT p.paused
            AND i.retry_after_ms<=$1
            AND EXISTS(SELECT 1 FROM project_sync s WHERE s.project_id=i.project_id AND s.head IS NOT NULL)
            AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=i.project_id)
            AND NOT EXISTS(SELECT 1 FROM project_integrations earlier WHERE earlier.project_id=i.project_id
                AND earlier.sequence<i.sequence AND earlier.status='queued')
            ORDER BY i.sequence LIMIT 16")?.query_map([now], |r| Ok((r.get::<_, String>(0)?,r.get::<_, u64>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        drop(db);
        for (project, sequence) in rows {
            let id = project.parse().map_err(|_| StoreError::Internal)?;
            if let Err(error) = self.process_integration(id, sequence) {
                eprintln!("Projektintegration {project}/{sequence}: {error:?}");
                // A failed repository must not monopolize bounded worker
                // batches or allow a later commit in that project to jump it.
                let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
                let db = connection.transaction()?;
                db.execute(
                    "UPDATE project_integrations SET retry_after_ms=$1 WHERE sequence=$2 AND status='queued'",
                    params![now.saturating_add(30_000), sequence])?;
                db.commit()?;
            }
        }
        self.personal_merger_tick()?;
        Ok(())
    }

    pub(crate) fn approve_resolution(&self, project: ProjectId, sequence: u64, input: wire::ApproveResolution) -> Result<wire::Integration> {
        let mut conn = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = conn.transaction()?;
        let row = entry(&db, project, sequence)?;
        if row.status == Status::Integrated && row.result.as_deref() == Some(&input.resolution) { return Ok(row); }
        if row.status != Status::Proposed || row.base.as_deref() != Some(&input.base)
            || row.resolution.as_deref() != Some(&input.resolution) { return Err(StoreError::WorkConflict); }
        let paused: bool = db.query_row("SELECT paused FROM active_projects WHERE id=$1",
            [project.to_string()], |r| r.get(0))?;
        if paused { return Err(StoreError::Invalid("Projekt ist pausiert; vor der Freigabe fortsetzen")); }
        if base(&db, project)? == input.base {
            advance(&db, project, &input.base, &input.resolution)?;
            db.execute("UPDATE project_integrations SET status='integrated',result_oid=resolution_oid,resolution_oid=NULL WHERE sequence=$1", [sequence])?;
        } else {
            // The original candidate is still pinned. Do not silently use a
            // different tree than the one the operator has just approved.
            db.execute("UPDATE project_integrations SET status='queued',resolution_oid=NULL,merger_prepare=NULL,merger_command=NULL,retry_after_ms=0
                WHERE sequence=$1", [sequence])?;
        }
        let row = entry(&db, project, sequence)?;
        db.commit()?;
        self.wake_scheduler();
        Ok(row)
    }

    pub(crate) fn retry_personal_merger(&self, project: ProjectId, sequence: u64) -> Result<wire::Integration> {
        let mut conn = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = conn.transaction()?;
        if db.execute(&format!("UPDATE project_integrations i SET status='queued',base_oid=NULL,
            merger_prepare=NULL,merger_command=NULL,retry_after_ms=0 WHERE project_id=$1 AND sequence=$2 AND ({PERSONAL_RETRYABLE})"),
            params![project.to_string(), sequence])? != 1 { return Err(StoreError::WorkConflict); }
        let row = entry(&db, project, sequence)?;
        db.commit()?;
        self.wake_scheduler();
        Ok(row)
    }

    fn personal_merger_tick(&self) -> Result<()> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let now = super::super::unix_ms();
        let rows = db.prepare("SELECT i.project_id,i.sequence,i.oid,i.base_oid,i.merger_prepare
            FROM project_integrations i JOIN active_projects p ON p.id=i.project_id
            LEFT JOIN commands c ON c.id=i.merger_prepare
            WHERE i.command_id IS NULL AND i.status='conflict' AND i.merger_command IS NULL AND NOT p.paused
            AND i.retry_after_ms<=$1
            AND (c.id IS NULL OR c.state='succeeded') ORDER BY i.sequence LIMIT 16")?
            .query_map([now], |r| Ok((r.get::<_, String>(0)?,r.get::<_, u64>(1)?,r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,r.get::<_, Option<String>>(4)?)))?.collect::<pg::Result<Vec<_>>>()?;
        for (project, sequence, oid, pinned, prep) in rows {
            // Model/runner availability and preparation are asynchronous. Give
            // later conflicts a turn even when the oldest batch cannot start.
            db.execute("UPDATE project_integrations SET retry_after_ms=$1 WHERE sequence=$2",
                params![now.saturating_add(10_000), sequence])?;
            let id: ProjectId = project.parse().map_err(|_| StoreError::Internal)?;
            if db.query_row("SELECT EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
                JOIN command_agents a ON a.command_id=c.id WHERE s.project_id=$1 AND c.state IN ('pending','accepted') AND a.role=$2)",
                params![project,MERGER_ROLE], |r| r.get::<_, bool>(0))? { continue; }
            if base(&db, id).ok().as_deref() != Some(&pinned) {
                db.execute("UPDATE project_integrations SET status='queued',merger_prepare=NULL,retry_after_ms=0 WHERE sequence=$1", [sequence])?;
                continue;
            }
            let model = match models::role_selection(&db, id, MERGER_ROLE) {
                Ok(Some(model)) => model,
                Ok(None) | Err(StoreError::Invalid(_)) => continue,
                Err(error) => return Err(error),
            };
            if let Some(prep) = prep {
                let prepared = command_storage::load(&db, prep.parse().map_err(|_| StoreError::Internal)?)?;
                let owner = work::stream(&db, prepared.stream_id)?;
                db.execute_batch("SAVEPOINT start_personal_merger")?;
                match Store::enqueue_personal_merger(&db, &owner, &EnqueueCommand {
                    request_id: RequestId::new(), expected_revision: owner.revision, kind: CommandKind::RunAgent,
                    prompt: Some(format!("{PERSONAL_MERGER_PREFIX}{sequence} {pinned} {oid}\n\n{}",
                        embedded_prompt!("merger/project-integration.md", base = pinned, source = oid))),
                }, &model, &prepared) {
                    Ok(command) => { db.execute("UPDATE project_integrations SET merger_command=$1 WHERE sequence=$2",
                        params![command.id.to_string(),sequence])?; }
                    Err(StoreError::Invalid(_) | StoreError::WorkConflict | StoreError::RevisionConflict(_)) => {
                        db.execute_batch("ROLLBACK TO start_personal_merger")?;
                    }
                    Err(error) => return Err(error),
                }
                db.execute_batch("RELEASE start_personal_merger")?;
            } else {
                // One reserved preparation per project; unrelated queue rows
                // can still integrate while this one needs a Merger.
                let reserved: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM project_integrations
                    WHERE project_id=$1 AND status='conflict' AND merger_prepare IS NOT NULL AND merger_command IS NULL
                    AND EXISTS(SELECT 1 FROM commands c WHERE c.id=merger_prepare AND c.state IN ('pending','accepted','succeeded')))",
                    [&project], |r| r.get(0))?;
                if reserved { continue; }
                let Some(runner) = git::ready(&db, id, None, &pinned)?.into_iter().next() else { continue; };
                db.execute_batch("SAVEPOINT prepare_personal_merger")?;
                let result = (|| {
                    let owner = Store::create_stream_in(&db, &CreateStream { request_id: RequestId::new(),
                        project_id: id, goal: format!("Projektintegration #{sequence}"), runner_id: runner, ticket_ids: vec![] })?;
                    Store::enqueue_with_pins(&db, owner.id, &EnqueueCommand { request_id: RequestId::new(),
                        expected_revision: owner.revision, kind: CommandKind::PrepareWorkspace, prompt: None },
                        None, "", None, None, None, false, None)
                })();
                match result {
                    Ok(command) => { db.execute("UPDATE project_integrations SET merger_prepare=$1 WHERE sequence=$2",
                        params![command.id.to_string(),sequence])?; }
                    Err(StoreError::Invalid(_) | StoreError::WorkConflict | StoreError::RevisionConflict(_)) => {
                        db.execute_batch("ROLLBACK TO prepare_personal_merger")?;
                    }
                    Err(error) => return Err(error),
                }
                db.execute_batch("RELEASE prepare_personal_merger")?;
            }
        }
        db.commit()?;
        Ok(())
    }
}

const PERSONAL_RETRYABLE: &str = "i.command_id IS NULL AND i.status='conflict' AND (
    EXISTS(SELECT 1 FROM commands c WHERE c.id=i.merger_command AND c.state IN ('succeeded','failed')) OR
    (i.merger_command IS NULL AND EXISTS(SELECT 1 FROM commands c WHERE c.id=i.merger_prepare AND c.state='failed')))";

fn delivery_command(db: &Transaction<'_>, project: ProjectId, runner: RunnerId, input: &wire::IntentSubmission) -> Result<RunnerCommand> {
    let cmd = work::command(db, input.command, runner, input.epoch)?;
    if cmd.state != CommandState::Accepted || work::stream(db, cmd.stream_id)?.project_id != project {
        return Err(StoreError::WorkConflict);
    }
    if let Some((sequence, base, _)) = personal_merger(&cmd) {
        let linked: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM project_integrations WHERE sequence=$1 AND project_id=$2 AND merger_command=$3)",
            params![sequence,project.to_string(),input.command.to_string()], |r| r.get(0))?;
        if !linked || input.base.as_deref() != Some(base) { return Err(StoreError::WorkConflict); }
    } else if merger::reviewed_source(db, &cmd)?.is_none()
                || input.base.as_deref() != reviewed_integration_base(&cmd) {
        return Err(StoreError::WorkConflict);
    }
    Ok(cmd)
}
