use super::{project_sync as git, *};
use factory_protocol::project_sync::{self as wire, IntegrationStatus as Status};
use wire::MergerIntegrationStep;
use std::path::Path;

const FIELDS: &str = "sequence,source,command_id,oid,status,base_oid,resolution_oid,result_oid";
pub(super) const PROCESSING_RETRY_MS:u64=30_000;

// A failed immutable candidate remains an integration job, not a Git conflict.
// Only its latest check can request repair; historical failures cannot restart
// an agent after a replacement candidate has been queued or validated.
pub(super) const FAILED_CANDIDATE: &str = "i.status='proposed' AND
    (SELECT v.state IN ('failed','script_error') FROM project_validation_runs v
     JOIN project_integrations checked ON checked.sequence=v.integration
     WHERE checked.project_id=i.project_id AND v.commit_oid=i.resolution_oid
     ORDER BY v.sequence DESC LIMIT 1)";

fn validation_repair_prompt(base: &str, source: &str, log: &[u8]) -> String {
    format!("Repair the failed integration check in the isolated worktree. \
        This is a validation failure, not a Git conflict. The immutable Factory base is `{base}` \
        and the candidate to repair is `{source}`. Merge both into the worktree without losing \
        existing work. Diagnose the concrete failure below and fix its cause in product code, \
        generated files or tooling as appropriate. Do not weaken, skip or remove checks. \
        Run the failing check and relevant regression tests. Finish with committed changes and a \
        clean worktree containing both pinned commits. Do not push or publish: the Factory \
        validates the result again before integration.\n\nValidation output:\n{}",
        super::project_checks::excerpt(log))
}

fn integration_repair_prompt(status: &str, base: &str, source: &str, check: Option<(&str,&[u8])>) -> Option<String> {
    match (status,check) {
        ("conflict",_)=>Some(embedded_prompt!("merger/project-integration.md",base=base,source=source).to_string()),
        ("proposed",Some(("failed"|"script_error",log)))=>Some(validation_repair_prompt(base,source,log)),
        _=>None,
    }
}

fn automatic_merger_retry(state: &str, blocker: Option<&str>, waiting_input: bool, stopped: bool) -> bool {
    matches!(state,"failed"|"succeeded") && !waiting_input && !stopped
        && blocker.is_none_or(|code|!super::factory_merger::blocker_requires_input(code))
}

#[test]
fn stateless_terminal_merger_turns_resume_only_without_input_or_technical_blockers() {
    for state in ["succeeded","failed"] {
        assert!(automatic_merger_retry(state,None,false,false));
        assert!(automatic_merger_retry(state,Some("agent_failed"),false,false));
        assert!(!automatic_merger_retry(state,None,true,false));
        assert!(!automatic_merger_retry(state,None,false,true));
        for blocker in ["git_failed","model_missing","claude_agent_unconfigured","unknown"] {
            assert!(!automatic_merger_retry(state,Some(blocker),false,false),"{blocker}");
        }
    }
    for state in ["pending","accepted"] {
        assert!(!automatic_merger_retry(state,None,false,false));
    }
}
pub(super) const FACTORY_INTEGRATED_SQL: &str = "i.status='integrated' AND i.result_oid IS NOT NULL";

// Pick one ready batch per project, then rotate by submission sequence.
// An earlier conflict, validation, upload or expired owner is not a dependency.
const READY_INTEGRATIONS: &str = "SELECT project_id,sequence FROM (
    SELECT DISTINCT ON (i.project_id) i.project_id,i.sequence FROM project_integrations i
    JOIN active_projects p ON p.id=i.project_id WHERE i.status='queued' AND NOT p.paused
      AND i.retry_after_ms<=$1 AND i.processing_until_ms<=$1
      AND EXISTS(SELECT 1 FROM project_sync s WHERE s.project_id=i.project_id AND s.head IS NOT NULL)
      AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=i.project_id)
    ORDER BY i.project_id,i.sequence) ready ORDER BY sequence LIMIT 16";

fn decode(row: &pg::Row) -> pg::Result<wire::Integration> {
    Ok(wire::Integration {
        target_confirmed:false,delivery_reason:None,
        sequence: row.get(0)?, source: row.get(1)?, command: row.get::<_, Option<String>>(2)?
            .map(|s| s.parse().map_err(|_| pg::Error::Conversion)).transpose()?,
        oid: row.get(3)?, status: match row.get::<_, String>(4)?.as_str() {
            "queued" => Status::Queued, "conflict" => Status::Conflict,
            "proposed" => Status::Proposed, "integrated" => Status::Integrated,
            _ => return Err(pg::Error::Conversion),
        }, base: row.get(5)?, resolution: row.get(6)?, result: row.get(7)?, merger_retry_available: false, working: false, blocker:None,
    })
}

pub(super) fn entry(db: &Connection, project: ProjectId, sequence: u64) -> Result<wire::Integration> {
    db.query_row(&format!("SELECT {FIELDS} FROM project_integrations WHERE project_id=$1 AND sequence=$2"),
        params![project.to_string(), sequence], decode).optional()?.ok_or(StoreError::NotFound)
}

pub(super) fn intent_entry(db: &Connection, source: CommandId) -> Result<Option<wire::Integration>> {
    let fields=FIELDS.split(',').map(|field|format!("i.{field}")).collect::<Vec<_>>().join(",");
    let mut item=db.query_row(&format!("SELECT {fields},(i.processing_token IS NOT NULL AND i.processing_until_ms>$2
            OR EXISTS(SELECT 1 FROM commands c
            WHERE c.id IN (i.merger_prepare,i.merger_command) AND c.state IN ('pending','accepted')
               AND NOT EXISTS(SELECT 1 FROM factory_merger_executions e WHERE e.command_id=c.id AND e.blocker IS NOT NULL))),
            ({PERSONAL_RETRYABLE}),i.processing_failed,
            CASE WHEN i.status<>'integrated'
                 THEN COALESCE(me.blocker,CASE WHEN mc.state='failed' THEN 'agent_failed' END) END,
             v.state,v.exit_code
        FROM project_integrations i
        LEFT JOIN factory_merger_executions me ON me.command_id=COALESCE(i.merger_command,i.merger_prepare)
        LEFT JOIN commands mc ON mc.id=i.merger_command
        LEFT JOIN LATERAL (SELECT v.state,v.exit_code FROM project_validation_runs v
            JOIN project_integrations checked ON checked.sequence=v.integration
            WHERE checked.project_id=i.project_id AND v.commit_oid=i.resolution_oid AND i.status='proposed'
            ORDER BY v.sequence DESC LIMIT 1) v ON true
        WHERE i.command_id=$1"),
        params![source.to_string(),crate::unix_ms()], |row| {
            let mut item=decode(row)?;
            item.working=row.get(8)?;
            item.merger_retry_available=row.get(9)?;
            if item.status!=Status::Integrated && row.get::<_,bool>(10)? {item.blocker=Some("git_failed".into());}
            if let Some(code)=row.get::<_,Option<String>>(11)? {
                item.delivery_reason=Some(super::factory_merger::blocker_reason(&code).into());
                item.blocker=Some(code);
            }
            // The immutable check remains failed in its journal. An assigned,
            // unblocked repair command owns the current operation instead;
            // a new execution blocker must still be reported immediately.
            if candidate_failure_blocks(row.get::<_,Option<String>>(12)?.as_deref(),item.working,item.blocker.as_deref()) {
                item.blocker=Some("validation_failed".into());
                item.delivery_reason=Some(format!("Validierung des Integrationskandidaten fehlgeschlagen (Exit {}). \
                    Details im Validierungsprotokoll; der Kandidat bleibt gespeichert.",
                    row.get::<_,Option<i32>>(13)?.map_or_else(||"Signal".into(),|code|code.to_string())));
            }
            Ok(item)
        }).optional()?;
    if let Some(item)=item.as_mut().filter(|item|item.blocker.as_deref()==Some("git_failed")) {
        let (project,retry):(String,u64)=db.query_row("SELECT project_id,retry_after_ms FROM project_integrations WHERE sequence=$1",
            [item.sequence],|r|Ok((r.get(0)?,r.get(1)?)))?;
        item.delivery_reason=super::git_journal::integration_failure(db,project.parse().map_err(|_|StoreError::Internal)?,
            item.sequence,retry.saturating_sub(PROCESSING_RETRY_MS))?;
        if item.delivery_reason.is_none() {
            item.blocker=Some("internal_failure".into());
            item.delivery_reason=Some("Die Factory konnte die Projektintegration nicht verarbeiten und wiederholt denselben Verarbeitungsschritt automatisch.".into());
        }
    }
    Ok(item)
}

fn candidate_failure_blocks(validation:Option<&str>,repair_working:bool,execution_blocker:Option<&str>)->bool {
    execution_blocker.is_none() && !repair_working && matches!(validation,Some("failed"|"script_error"))
}

pub(super) fn merger_progress(db: &Connection, project: ProjectId, paused: bool, blocker: Option<&str>)
    -> Result<Option<wire::MergerIntegrationProgress>> {
    integration_progress(db,project,paused,blocker,None)
}

pub(super) fn integration_progress(db: &Connection, project: ProjectId, paused: bool, blocker: Option<&str>, sequence: Option<u64>)
    -> Result<Option<wire::MergerIntegrationProgress>> {
    Ok(progress_items(db,project,paused,blocker,sequence,None)?.into_iter().next())
}

pub(super) fn progress_for_integrations(db: &Connection, project: ProjectId, paused: bool, ids: &[u64])
    -> Result<std::collections::BTreeMap<u64,wire::MergerIntegrationProgress>> {
    if ids.is_empty() {return Ok(Default::default());}
    Ok(progress_items(db,project,paused,None,None,Some(ids))?.into_iter().map(|item|(item.integration,item)).collect())
}

fn progress_items(db: &Connection, project: ProjectId, paused: bool, blocker: Option<&str>, sequence: Option<u64>, selected: Option<&[u64]>)
    -> Result<Vec<wire::MergerIntegrationProgress>> {
    let fields=FIELDS.split(',').map(|field|format!("i.{field}")).collect::<Vec<_>>().join(",");
    // Prefer actual work over queued entries. If nothing runs, show the head
    // of the queue, not the newest submission behind it.
    let limit=if selected.is_some() {""} else {"LIMIT 1"};
    let items=db.prepare(&format!("WITH candidates AS (
         SELECT * FROM project_integrations WHERE project_id=$1 AND ($3::bigint IS NULL OR sequence=$3)
            AND ($4::text[] IS NULL OR sequence=ANY($4::text[]::bigint[])) AND status<>'integrated'
         UNION ALL (SELECT * FROM project_integrations WHERE project_id=$1 AND status='integrated'
              AND $4::text[] IS NULL
             AND ($3::bigint IS NULL OR sequence=$3)
            ORDER BY sequence DESC LIMIT 1))
        SELECT {fields},activity.working,i.processing_failed,
        EXISTS(SELECT 1 FROM project_sync s WHERE s.project_id=i.project_id AND s.head IS NOT NULL)
            AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=i.project_id),
         ({PERSONAL_RETRYABLE}),p.base_branch,
          v.state,COALESCE(ce.blocker,pe.blocker)
        FROM candidates i JOIN projects p ON p.id=i.project_id
         LEFT JOIN LATERAL (SELECT v.state FROM project_validation_runs v
             JOIN project_integrations checked ON checked.sequence=v.integration
             WHERE checked.project_id=i.project_id AND v.commit_oid=i.resolution_oid AND i.status='proposed'
             ORDER BY v.sequence DESC LIMIT 1) v ON true
        LEFT JOIN commands mc ON mc.id=i.merger_command
        LEFT JOIN commands mp ON mp.id=i.merger_prepare
        LEFT JOIN factory_merger_executions ce ON ce.command_id=mc.id
        LEFT JOIN factory_merger_executions pe ON pe.command_id=mp.id
        CROSS JOIN LATERAL (SELECT COALESCE(CASE i.status
            WHEN 'queued' THEN i.processing_until_ms>$2
            WHEN 'proposed' THEN v.state='running'
                OR (mc.state='accepted' AND ce.command_id IS NOT NULL AND ce.blocker IS NULL)
                OR (mp.state='accepted' AND pe.command_id IS NOT NULL AND pe.blocker IS NULL)
            WHEN 'conflict' THEN (mc.state='accepted' AND ce.command_id IS NOT NULL AND ce.blocker IS NULL)
                OR (mp.state='accepted' AND pe.command_id IS NOT NULL AND pe.blocker IS NULL)
            ELSE false END,false) AS working) activity
         ORDER BY activity.working DESC, (i.status='integrated'), i.sequence ASC {limit}"))?
          .query_map(params![project.to_string(),crate::unix_ms(),sequence,
              selected.map(|ids|ids.iter().map(ToString::to_string).collect::<Vec<_>>())], |row| {
            let item=decode(row)?;
            let working:bool=row.get(8)?;
            let failed:bool=row.get(9)?;
            let sync_ready:bool=row.get(10)?;
            let retryable:bool=row.get(11)?;
            let execution_blocker:Option<String>=row.get(14)?;
            let reason=if item.factory_integrated() {None}
                else if paused {Some("paused")}
                else if !sync_ready {Some("factory_state")}
                else if item.status==Status::Integrated {item.blocker.as_deref()}
                else if failed {Some("git_failed")}
                else if !working && execution_blocker.is_some() {execution_blocker.as_deref()}
                else if item.status==Status::Proposed && candidate_failure_blocks(
                    row.get::<_,Option<String>>(13)?.as_deref(),working,execution_blocker.as_deref()) {Some("validation_failed")}
                else if item.status==Status::Conflict && !working {
                    execution_blocker.as_deref().or(blocker).or(retryable.then_some("agent_failed"))
                }
                else {None};
            Ok(wire::MergerIntegrationProgress {integration:item.sequence,status:item.status,
                commit:Some(item.result.or(item.resolution).unwrap_or(item.oid)),validation_state:row.get(13)?,
                branch:row.get(12)?,target_confirmed:item.target_confirmed,working,
                blocker:reason.map(str::to_owned),delivery_reason:item.delivery_reason})
        })?.collect::<pg::Result<Vec<_>>>()?;
    let mut items=items;
    if items.iter().any(|item|item.status==Status::Conflict && !item.working && item.blocker.is_none()) {
        let available=models::role_selection(db,project,MERGER_ROLE).and_then(|selection| {
            if let Some(model)=&selection {models::require_available(db,model)?;}
            Ok(selection.is_some())
        });
        match available {
            Ok(true)=>{},
            Ok(false)|Err(StoreError::Invalid(_))=>for item in items.iter_mut()
                .filter(|item|item.status==Status::Conflict && !item.working && item.blocker.is_none()) {
                item.blocker=Some("model_missing".into());
            },
            Err(error)=>return Err(error),
        }
    }
    Ok(items)
}

fn base(db: &Connection, project: ProjectId) -> Result<String> {
    db.query_row("SELECT s.head FROM project_sync s JOIN active_projects p ON p.id=s.project_id
        WHERE s.project_id=$1 AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=s.project_id)",
        [project.to_string()], |r| r.get::<_, Option<String>>(0)).optional()?.flatten()
        .ok_or(StoreError::Invalid("Bestätigter Factory-Stand fehlt; Projekt-Sync in der Projektsynchronisierung prüfen"))
}

/// A failed/rebased candidate is the next required source, not a new
/// submission identity. Keep oid unchanged for receipt replay and deduplication.
fn repair_source(row: &wire::Integration) -> &str {
    row.resolution.as_deref().unwrap_or(&row.oid)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProposalAction { Validate, Rebase, Advance }

fn proposal_action(base: &str, head: &str, validated: bool) -> ProposalAction {
    if base!=head {ProposalAction::Rebase}
    else if !validated {ProposalAction::Validate}
    else {ProposalAction::Advance}
}

fn advance(db: &Transaction<'_>, project: ProjectId, old: &str, new: &str) -> Result<()> {
    if old == new { return Ok(()); }
    let revision: u64 = db.query_row("UPDATE project_sync SET head=$1,revision=revision+1
        WHERE project_id=$2 AND head=$3 RETURNING revision::text", params![new,project.to_string(),old], super::sync_targets::decode_revision)?;
    append_event(db, "project.sync", &project.to_string(), &revision)?;
    db.wake_sync_on_commit();
    Ok(())
}

fn validate_resolution(repo: &Path, base: &str, source: &str, resolution: &str) -> Result<()> {
    if !valid_git_oid(base) || !valid_git_oid(resolution)
        || !git::ancestor(repo, base, resolution)? || !git::ancestor(repo, source, resolution)? {
        return Err(StoreError::Invalid("Die Konfliktlösung muss sowohl die gepinnte Factory-Basis als auch den eingereichten Commit enthalten"));
    }
    Ok(())
}

// The first tip owns the candidate and must be included. Later conflicting
// tips stay queued for their own pass; they cannot hold up independent tips.
// Only the final candidate is validated; intermediate trees never become main.
fn merge_queue(
    base: &str, tips: impl IntoIterator<Item=String>,
    mut merge: impl FnMut(&str, &str) -> Result<Option<String>>,
) -> Result<Option<String>> {
    let mut candidate=None;
    for tip in tips {
        match merge(candidate.as_deref().unwrap_or(base),&tip) {
            Ok(Some(next))=>candidate=Some(next),
            Ok(None) if candidate.is_none()=>return Ok(None),
            Ok(None)=>{},
            // Preserve a valid prefix. The failed tip gets its own processing
            // pass and technical retry; it cannot poison the earlier owner.
            Err(_) if candidate.is_some()=>break,
            Err(error)=>return Err(error),
        };
    }
    Ok(candidate)
}

impl Store {
    pub(crate) fn integrations(&self, project: ProjectId, query: wire::IntegrationQuery) -> Result<wire::IntegrationPage> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let boundary=if query.pending_only {"AND i.status<>'integrated' ORDER BY i.sequence ASC LIMIT 1"}
            else {"ORDER BY i.sequence DESC LIMIT 33"};
        let fields=FIELDS.split(',').map(|field|format!("i.{field}")).collect::<Vec<_>>().join(",");
        let mut stmt = db.prepare(&format!("SELECT {fields}, ({PERSONAL_RETRYABLE}),
            (i.processing_until_ms>$3 OR EXISTS(SELECT 1 FROM commands c
                WHERE c.id IN (i.merger_prepare,i.merger_command) AND c.state='accepted'
                AND (EXISTS(SELECT 1 FROM factory_merger_executions e WHERE e.command_id=c.id AND e.blocker IS NULL)
                    OR EXISTS(SELECT 1 FROM live_automatic_runners w WHERE w.runner_id=c.runner_id AND w.seen_ms>=$3-30000)))),
            i.processing_failed
            FROM project_integrations i
            WHERE i.project_id=$1 AND i.sequence<$2 {boundary}"))?;
        let mut entries = stmt.query_map(params![project.to_string(),query.before.unwrap_or(i64::MAX as u64),super::super::unix_ms()], |row| {
            let mut item = decode(row)?;
            item.merger_retry_available = row.get(8)?;
            item.working = row.get(9)?;
            if item.status!=Status::Integrated && row.get::<_,bool>(10)? {item.blocker=Some("git_failed".into());}
            Ok(item)
        })?
            .collect::<pg::Result<Vec<_>>>()?;
        let next_before = if entries.len() == 33 { entries.pop(); entries.last().map(|r| r.sequence) } else { None };
        let paused:bool=db.query_row("SELECT paused FROM active_projects WHERE id=$1",[project.to_string()],|r|r.get(0))?;
        let worker=true; // Execution is owned by this Factory, not a registered Runner.
        let previous_failed:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM project_mergers m JOIN commands c ON c.id=m.command_id
            WHERE m.project_id=$1 AND c.state='failed')",[project.to_string()],|r|r.get(0))?;
        let execution_blocker=db.query_row("SELECT e.blocker FROM project_mergers m JOIN factory_merger_executions e
            ON e.command_id=COALESCE(m.command_id,m.prepare_id) WHERE m.project_id=$1",
            [project.to_string()],|r|r.get::<_,Option<String>>(0)).optional()?.flatten();
        let model=match models::role_selection(&db,project,MERGER_ROLE).and_then(|selection| {
            if let Some(model)=&selection {models::require_available(&db,model)?;}
            Ok(selection)
        }) {
            Ok(Some(_))=>true,Ok(None)|Err(StoreError::Invalid(_))=>false,Err(e)=>return Err(e),
        };
        for item in &mut entries {
            if item.status==Status::Integrated {continue;}
            if paused {item.blocker=Some("paused".into());}
            else if !item.working && item.status==Status::Conflict {
                item.blocker=execution_blocker.clone().or_else(||Some(if item.merger_retry_available {"agent_failed"}
                    else if !worker {"worker_missing"} else if !model {"model_missing"}
                    else if previous_failed {"project_merger_failed"} else {"preparing"}.into()));
            }
        }
        let repo = self.2.join(project.to_string());
        let factory_git_path = repo.canonicalize().ok().and_then(|path| path.into_os_string().into_string().ok());
        Ok(wire::IntegrationPage { entries, next_before, factory_git_path,
            factory_filesystem: wire::FilesystemScope::current(), runner_storage: Default::default() })
    }

    pub(super) fn import_integration(&self, project: ProjectId, oid: &str) -> Result<std::path::PathBuf> {
        if !valid_git_oid(oid) { return Err(StoreError::Invalid("Ungültiger Commit")); }
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let head = base(&db, project)?;
        drop(db);
        if head.len() != oid.len() { return Err(StoreError::Invalid("Das Git-Objektformat passt nicht zur Factory")); }
        let repo = self.sync_repo(project, &head)?;
        if !git::git(&repo,&["cat-file","-e",&format!("{oid}^{{commit}}")])?.0 {
            return Err(StoreError::Invalid("Git-Objekt fehlt; zuerst über den Factory-Git-Remote pushen"));
        }
        if git::checked(&repo, &["cat-file", "-t", oid])? != "commit" {
            return Err(StoreError::Invalid("Nur Commits können eingereicht werden"));
        }
        git::keep(&repo, oid)?;
        Ok(repo)
    }

    pub(super) fn queue_integration(db: &Transaction<'_>, project: ProjectId, source: &str, command: Option<CommandId>, oid: &str) -> Result<u64> {
        base(db, project)?;
        let command = command.map(|id| id.to_string());
        let inserted=db.execute("INSERT INTO project_integrations(project_id,source,command_id,oid) VALUES($1,$2,$3,$4)
            ON CONFLICT(project_id,source,oid) DO NOTHING", params![project.to_string(),source,command,oid])?;
        if inserted>0 {super::sync_targets::changed(db,project)?;}
        Ok(db.query_row("SELECT sequence FROM project_integrations WHERE project_id=$1 AND source=$2 AND oid=$3",
            params![project.to_string(),source,oid], |r| r.get(0))?)
    }

    pub(crate) fn submit_personal(&self, project: ProjectId, input: wire::PersonalSubmission) -> Result<wire::Integration> {
        self.import_integration(project, &input.oid)?;
        let mut conn = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = conn.transaction()?;
        let source=match (input.desktop,input.runner) {
            (Some(id),_)=>format!("desktop/{id}"),
            (None,Some(id))=>format!("personal/{id}"),
            _=>return Err(StoreError::Invalid("Identität der lokalen Kopie fehlt")),
        };
        let id = Self::queue_integration(&db, project, &source, None, &input.oid)?;
        db.commit()?;
        drop(conn);
        self.wake_scheduler();
        entry(&*self.0.read().map_err(|_| StoreError::Internal)?, project, id)
    }

    pub(crate) fn submit_intent(&self, project: ProjectId, runner: RunnerId, input: wire::IntentSubmission) -> Result<wire::Integration> {
        // Check the command before unpacking a potentially large request and
        // repeat the ownership check under the write lock before committing.
        {
            let mut connection = self.0.read().map_err(|_| StoreError::Internal)?;
            let db = connection.read_transaction()?;
            delivery_command(&db, project, runner, &input)?;
        }
        let repo = self.import_integration(project, &input.oid)?;
        if let Some(pinned) = input.base.as_deref() {
            let mut connection = self.0.read().map_err(|_| StoreError::Internal)?;
            let db = connection.read_transaction()?;
            let cmd = delivery_command(&db, project, runner, &input)?;
            let source = if let Some((_, _, source)) = personal_merger(&cmd) { source.to_owned() }
                else {
                    let (_, source) = merger::reviewed_source(&db, &cmd)?.ok_or(StoreError::WorkConflict)?;
                    repair_source(&intent_entry(&db, source.id)?.ok_or(StoreError::WorkConflict)?).to_owned()
                };
            drop(db);
            drop(connection);
            validate_resolution(&repo, pinned, &source, &input.oid)?;
        }
        let mut conn = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = conn.transaction()?;
        let cmd = delivery_command(&db, project, runner, &input)?;
        if project_merger_base(&cmd).is_some() {
            let sequence=Self::queue_integration(&db,project,&format!("merger/{}",cmd.id),Some(cmd.id),&input.oid)?;
            db.commit()?;
            drop(conn);
            self.wake_scheduler();
            return entry(&*self.0.read().map_err(|_|StoreError::Internal)?,project,sequence);
        }
        if let Some((sequence, pinned, oid)) = personal_merger(&cmd) {
            let row = entry(&db, project, sequence)?;
            if row.status == Status::Proposed && row.resolution.as_deref() == Some(&input.oid) { return Ok(row); }
            if row.status != Status::Conflict || row.base.as_deref() != Some(pinned) || repair_source(&row) != oid {
                return Err(StoreError::WorkConflict);
            }
            let row = db.query_row(&format!("UPDATE project_integrations SET status='proposed',resolution_oid=$1
                WHERE sequence=$2 RETURNING {FIELDS}"), params![input.oid,sequence], decode)?;
            super::project_checks::queue(&db,sequence,&input.oid)?;
            super::sync_targets::changed(&db,project)?;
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
            super::project_checks::queue(&db,row.sequence,&input.oid)?;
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
        let token=RequestId::new().to_string();
        let (row,head,tips)={
            let mut conn=self.0.get().map_err(|_|StoreError::Internal)?;
            let db=conn.transaction()?;
            // Only this submission is claimed. Uploads and conflict agents do
            // not own the bare repository's target ref. advance() checks that
            // ref atomically after validation.
            db.query_row("SELECT sequence FROM project_integrations
                WHERE project_id=$1 AND sequence=$2 FOR UPDATE",
                params![project.to_string(),sequence],|r|r.get::<_,u64>(0))?;
            let row=entry(&db,project,sequence)?;
            let now=super::super::unix_ms();
            let busy: bool=db.query_row("SELECT processing_until_ms>$2 OR retry_after_ms>$2
                FROM project_integrations WHERE sequence=$1",
                params![sequence,now],|r|r.get(0))?;
            if row.status!=Status::Queued || busy {return Ok(row);}
            let head=base(&db,project)?;
            // Snapshot a bounded queue batch, independent of other proposals
            // and conflicts. Those keep their own pinned base and validation.
            let tips=db.prepare("SELECT sequence,COALESCE(resolution_oid,oid) FROM project_integrations i
                WHERE project_id=$1 AND sequence>=$2 AND status='queued'
                AND processing_until_ms<=$3 AND retry_after_ms<=$3
                ORDER BY sequence LIMIT 64")?
                .query_map(params![project.to_string(),sequence,now],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?)))?
                .collect::<pg::Result<Vec<_>>>()?;
            db.execute("UPDATE project_integrations SET processing_token=$1,processing_until_ms=$2,processing_failed=false
                WHERE sequence=$3",params![token,now.saturating_add(600_000),sequence])?;
            super::intent_state::integration_transition(&db,project,sequence)?;
            super::sync_targets::changed(&db,project)?;
            db.commit()?;
            (row,head,tips)
        };
        let capture=super::git_journal::Capture::start();
        let mut included=Vec::new();
        let candidate=(|| {
            let repo = self.sync_repo(project, &head)?;
            let mut owners=tips.iter();
            let merged = merge_queue(&head,tips.iter().map(|(_,tip)|tip.clone()).collect::<Vec<_>>(),|base,tip| {
                let (owner,_)=owners.next().expect("one owner per queued tip");
                let result=super::git_journal::for_integration(*owner,||git::merge_tips(&repo,base,&[tip.to_owned()]));
                if matches!(&result,Ok(Some(_))) {included.push((*owner,tip.to_owned()));}
                result
            })?;
            if let Some(commit) = &merged {
                git::keep(&repo, commit)?;
                // This diagnostic is journaled even if Git cannot produce it;
                // it does not affect the candidate or its validation.
                let _ = git::git(&repo,&["log","-n","8","--oneline","--no-decorate",commit,"--"]);
            }
            Ok::<_,StoreError>(merged)
        })();
        let mut conn = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = conn.transaction()?;
        capture.save(&db,project,Some(sequence))?;
        if candidate.is_err() {
            db.commit()?;
            return Err(candidate.err().expect("failed candidate"));
        }
        let merged=candidate?;
        let paused: bool = db.query_row("SELECT paused FROM active_projects WHERE id=$1", [project.to_string()], |r| r.get(0))?;
        let claimed: bool=db.query_row("SELECT processing_token=$1 FROM project_integrations WHERE sequence=$2",
            params![token,sequence],|r|r.get::<_,Option<bool>>(0).map(|v|v.unwrap_or(false)))?;
        if !claimed {return entry(&db,project,sequence);}
        if paused || entry(&db, project, sequence)?.status != Status::Queued || base(&db, project)? != head {
            db.execute("UPDATE project_integrations SET processing_token=NULL,processing_until_ms=0 WHERE sequence=$1",[sequence])?;
            db.commit()?;
            return entry(&*self.0.read().map_err(|_|StoreError::Internal)?,project,sequence);
        }
        // A merge candidate is not yet a new project base. Only the exact
        // candidate's successful Runner validation can authorize advance().
        if merged.is_none() {
            super::git_journal::milestone(&db,project,sequence,MergerIntegrationStep::Conflict,repair_source(&row),None,None)?;
        }
        let row = db.query_row(&format!("UPDATE project_integrations SET status=$1,base_oid=$2,result_oid=$3,
            resolution_oid=COALESCE($5,resolution_oid),
            processing_token=NULL,processing_until_ms=0,processing_failed=false
            WHERE sequence=$4 RETURNING {FIELDS}"),
            params![if merged.is_some() { "proposed" } else { "conflict" },head,None::<String>,sequence,merged], decode)?;
        if let Some(commit)=row.resolution.as_deref().filter(|_|row.status==Status::Proposed) {
            // Every included submission references the same immutable candidate.
            // Its one validation is shared, not re-enqueued by each queue row.
            // A conflicting or technically failed tip was never included.
            for (id,tip) in included.into_iter().filter(|(id,_)|*id!=sequence) {
                if db.execute("UPDATE project_integrations SET status='proposed',base_oid=$1,resolution_oid=$2,
                    processing_token=NULL,processing_until_ms=0,processing_failed=false,retry_after_ms=0
                    WHERE project_id=$3 AND sequence=$4 AND status='queued' AND COALESCE(resolution_oid,oid)=$5",
                    params![head,commit,project.to_string(),id,tip])?>0 {
                    super::intent_state::integration_transition(&db,project,id)?;
                }
            }
            super::project_checks::queue(&db,sequence,commit)?;
        }
        super::intent_state::integration_transition(&db,project,sequence)?;
        super::sync_targets::changed(&db,project)?;
        db.commit()?;
        self.wake_scheduler();
        Ok(row)
    }

    pub fn integration_tick(&self) -> Result<()> {
        self.integration_tick_in(None)
    }

    pub(crate) fn integration_project_tick(&self,project:ProjectId)->Result<()> {
        self.integration_tick_in(Some(project))
    }

    fn integration_tick_in(&self,project:Option<ProjectId>)->Result<()> {
        self.finish_proposals(project)?;
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let now = super::super::unix_ms();
        let query=READY_INTEGRATIONS.replace("WHERE i.status='queued'",
            &format!("WHERE {} AND i.status='queued'",crate::background::project_scope(project,"i.project_id")));
        let rows = db.prepare(&query)?.query_map([now], |r| Ok((r.get::<_, String>(0)?,r.get::<_, u64>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        drop(db);
        for (project, sequence) in rows {
            let id = project.parse().map_err(|_| StoreError::Internal)?;
            if let Err(error) = self.process_integration(id, sequence) {
                eprintln!("Projektintegration {project}/{sequence}: {error:?}");
                // Retry only this submission. Later independent commits do
                // not depend on its technical failure or backoff.
                let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
                let db = connection.transaction()?;
                db.execute(
                    "UPDATE project_integrations SET retry_after_ms=$1,processing_failed=true,
                        processing_token=NULL,processing_until_ms=0 WHERE sequence=$2 AND status='queued'",
                      params![now.saturating_add(PROCESSING_RETRY_MS), sequence])?;
                super::intent_state::integration_transition(&db,id,sequence)?;
                super::sync_targets::changed(&db,id)?;
                db.commit()?;
            }
        }
        self.integrator_maintenance_tick_in(project)?;
        self.personal_merger_tick(project)?;
        Ok(())
    }

    fn finish_proposals(&self,project:Option<ProjectId>) -> Result<()> {
        let rows={
            let db=self.0.read().map_err(|_|StoreError::Internal)?;
            // Waiting/failed validations own no queue slot. Missing/interrupted
            // validations do have an executable next step: queue the candidate.
            let validated=super::project_checks::CANDIDATE_SUCCEEDED
                .replace("$1","i.sequence").replace("$2","i.resolution_oid");
            let needs_validation=super::project_checks::CANDIDATE_NEEDS_VALIDATION
                .replace("$1","i.sequence").replace("$2","i.resolution_oid");
            let scope=crate::background::project_scope(project,"i.project_id");
            let rows=db.prepare(&format!("SELECT i.project_id,i.sequence,i.base_oid,i.resolution_oid
                FROM project_integrations i JOIN active_projects p ON p.id=i.project_id
                JOIN project_sync s ON s.project_id=i.project_id
                WHERE {scope} AND i.status='proposed' AND NOT p.paused
                AND i.retry_after_ms<=$1
                AND s.head IS NOT NULL AND (i.base_oid IS DISTINCT FROM s.head OR ({validated}) OR ({needs_validation}))
                AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=i.project_id)
                ORDER BY i.sequence LIMIT 16"))?
                .query_map([crate::unix_ms()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u64>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?)))?
                .collect::<pg::Result<Vec<_>>>()?;
            rows
        };
        for (project,sequence,base,resolution) in rows {
            if let Err(error)=self.approve_resolution(project.parse().map_err(|_|StoreError::Internal)?,sequence,
                wire::ApproveResolution {base:base.clone(),resolution:resolution.clone()}) {
                // One broken proposal must not suppress the queue and other
                // projects' validated results on every scheduler tick.
                eprintln!("Projektfreigabe {project}/{sequence}: {error:?}");
                let db=self.0.get().map_err(|_|StoreError::Internal)?;
                db.execute("UPDATE project_integrations SET retry_after_ms=$1
                    WHERE sequence=$2 AND status='proposed' AND base_oid=$3 AND resolution_oid=$4",
                    params![crate::unix_ms().saturating_add(PROCESSING_RETRY_MS),sequence,base,resolution])?;
            }
        }
        Ok(())
    }

    pub(crate) fn approve_resolution(&self, project: ProjectId, sequence: u64, input: wire::ApproveResolution) -> Result<wire::Integration> {
        // While validation runs, do not repeatedly walk the entire backlog's
        // Git history on every scheduler tick. Recheck the gate below before
        // advancing main, including when a result arrives concurrently.
        {
            let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
            let db=connection.transaction()?;
            let row=entry(&db,project,sequence)?;
            let paused:bool=db.query_row("SELECT paused FROM active_projects WHERE id=$1",
                [project.to_string()],|r|r.get(0))?;
            if !paused && row.status==Status::Proposed && row.base.as_deref()==Some(&input.base)
                && row.resolution.as_deref()==Some(&input.resolution)
                && proposal_action(&input.base,&base(&db,project)?,
                    super::project_checks::succeeded(&db,sequence,&input.resolution)?)==ProposalAction::Validate {
                super::project_checks::queue(&db,sequence,&input.resolution)?;
                db.commit()?;
                return Ok(row);
            }
        }
        // Git ancestry determines which submissions the validated candidate
        // contains, including an earlier candidate repaired by this result.
        // Do expensive Git reads outside the writer; recheck rows when applying.
        let queued={
            let db=self.0.read().map_err(|_|StoreError::Internal)?;
            let rows=db.prepare("SELECT sequence,COALESCE(resolution_oid,oid) FROM project_integrations
                WHERE project_id=$1 AND status IN ('queued','proposed') ORDER BY sequence")?
                .query_map([project.to_string()],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?)))?
                .collect::<pg::Result<Vec<_>>>()?;
            rows
        };
        let mut covered=Vec::new();
        if !queued.is_empty() {
            let repo=self.sync_repo(project,&input.resolution)?;
            for (id,oid) in queued {
                match git::ancestor(&repo,&oid,&input.resolution) {
                    Ok(true)=>covered.push((id,oid)),
                    Ok(false)=>{},
                    // This other submission retains its own Git error/retry.
                    // A missing unrelated object cannot block a valid result.
                    Err(error)=>eprintln!("Integrationsabdeckung {project}/{id}: {error:?}"),
                }
            }
        }
        // Script repair merges must retain both the original candidate and the
        // Engineer's commit. Run ancestry checks before acquiring a DB writer.
        let repair_commits=self.engineer_repair_commits(project,sequence)?;
        if !repair_commits.is_empty() {
            let repo=self.sync_repo(project,&input.resolution)?;
            for commit in repair_commits {
                if !git::ancestor(&repo,&commit,&input.resolution)? {
                    return Err(StoreError::Invalid("Merger result must contain the Engineer's script repair commit"));
                }
            }
        }
        let mut conn = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = conn.transaction()?;
        let row = entry(&db, project, sequence)?;
        if row.status == Status::Integrated && row.result.as_deref() == Some(&input.resolution) { return Ok(row); }
        if row.status != Status::Proposed || row.base.as_deref() != Some(&input.base)
            || row.resolution.as_deref() != Some(&input.resolution) { return Err(StoreError::WorkConflict); }
        let paused: bool = db.query_row("SELECT paused FROM active_projects WHERE id=$1",
            [project.to_string()], |r| r.get(0))?;
        if paused { return Err(StoreError::Invalid("Projekt ist pausiert; vor der Freigabe fortsetzen")); }
        let action=proposal_action(&input.base,&base(&db,project)?,
            super::project_checks::succeeded(&db,sequence,&input.resolution)?);
        if action==ProposalAction::Validate {
            super::project_checks::queue(&db,sequence,&input.resolution)?;
            db.commit()?;
            return entry(&*self.0.read().map_err(|_|StoreError::Internal)?,project,sequence);
        }
        if action==ProposalAction::Advance {
            advance(&db, project, &input.base, &input.resolution)?;
            db.execute("UPDATE project_integrations SET status='integrated',result_oid=resolution_oid,resolution_oid=NULL WHERE sequence=$1", [sequence])?;
            super::git_journal::milestone(&db,project,sequence,MergerIntegrationStep::FactoryMerged,&input.resolution,None,None)?;
            for (id,oid) in covered {
                if db.execute("UPDATE project_integrations SET status='integrated',base_oid=$1,result_oid=$2,resolution_oid=NULL,
                    processing_token=NULL,processing_until_ms=0,processing_failed=false,retry_after_ms=0
                    WHERE project_id=$3 AND sequence=$4 AND COALESCE(resolution_oid,oid)=$5 AND status IN ('queued','proposed')",
                    params![input.base,input.resolution,project.to_string(),id,oid])?>0 {
                    super::git_journal::milestone(&db,project,id,MergerIntegrationStep::FactoryMerged,&input.resolution,None,None)?;
                    super::intent_state::integration_transition(&db,project,id)?;
                }
            }
        } else {
            // The original candidate is still pinned. Do not silently use a
            // different tree than the one the operator has just approved.
            db.execute("UPDATE project_integrations SET status='queued',merger_prepare=NULL,merger_command=NULL,retry_after_ms=0
                WHERE sequence=$1", [sequence])?;
        }
        let row = entry(&db, project, sequence)?;
        super::intent_state::integration_transition(&db,project,sequence)?;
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
        super::agent_policy::authorize(&db,super::agent_policy::Repair::Integration(sequence))?;
        super::intent_state::integration_transition(&db,project,sequence)?;
        let row = entry(&db, project, sequence)?;
        db.commit()?;
        self.wake_scheduler();
        Ok(row)
    }

    fn personal_merger_tick(&self,project:Option<ProjectId>) -> Result<()> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        super::project_checks::recover_lease_interruptions(&db,project)?;
        let now = super::super::unix_ms();
        let scope=crate::background::project_scope(project,"i.project_id");
        // A failed check is not a Git conflict. Keep its exact candidate,
        // failure and log; repair it below while retaining status='proposed'.
        // Restore legacy validation-derived conflicts only if no agent owns
        // them and no later Git conflict/script-merge superseded the failure.
        let restored=db.prepare(&format!("UPDATE project_integrations i SET status='proposed'
            WHERE {scope} AND i.status='conflict' AND i.merger_command IS NULL AND i.resolution_oid IS NOT NULL
            AND EXISTS(SELECT 1 FROM active_projects p WHERE p.id=i.project_id AND NOT p.paused)
            AND EXISTS(SELECT 1 FROM project_validation_runs v
                WHERE v.id=(SELECT id FROM project_validation_runs
                    WHERE integration=i.sequence AND commit_oid=i.resolution_oid ORDER BY sequence DESC LIMIT 1)
                AND v.state IN ('failed','script_error')
                AND v.engineer_command IS NULL
                AND NOT EXISTS(SELECT 1 FROM project_merger_git_operations g
                    WHERE g.integration_sequence=i.sequence AND g.integration_step='conflict'
                      AND g.started_ms>=v.finished_ms))
            RETURNING i.project_id,i.sequence"))?
            .query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u64>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (project,sequence) in restored {
            let project=project.parse().map_err(|_|StoreError::Internal)?;
            super::intent_state::integration_transition(&db,project,sequence)?;
            super::sync_targets::changed(&db,project)?;
        }
        // A terminal command is history, not an owner of unfinished work.
        // Recover legacy parked conflicts as well as newly failed turns, while
        // retaining their worktree, journal and command history. Never override
        // a native question, explicit interruption or concrete technical fault.
        let finished=db.prepare(&format!("SELECT i.project_id,i.sequence,c.state,e.blocker,
                EXISTS(SELECT 1 FROM questions q WHERE q.command_id=c.id AND q.state IN ('pending','rejected')),
                EXISTS(SELECT 1 FROM session_interrupts s WHERE s.command_id=c.id)
                    OR EXISTS(SELECT 1 FROM agent_policy_stops s WHERE s.command_id=c.id)
            FROM project_integrations i JOIN active_projects p ON p.id=i.project_id
            JOIN commands c ON c.id=i.merger_command
            LEFT JOIN factory_merger_executions e ON e.command_id=c.id
            WHERE {scope} AND (i.status='conflict' OR ({FAILED_CANDIDATE})) AND NOT p.paused AND i.retry_after_ms<=$1
                AND c.state IN ('succeeded','failed')
            ORDER BY i.sequence LIMIT 16 FOR UPDATE OF i"))?
            .query_map([now],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u64>(1)?,
                r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?,
                r.get::<_,bool>(4)?,r.get::<_,bool>(5)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (project,sequence,state,blocker,waiting_input,stopped) in finished {
            // Blocked older conflicts must not monopolize this bounded batch.
            db.execute("UPDATE project_integrations SET retry_after_ms=$1 WHERE sequence=$2",
                params![now.saturating_add(PROCESSING_RETRY_MS),sequence])?;
            if !automatic_merger_retry(&state,blocker.as_deref(),waiting_input,stopped) {continue;}
            db.execute("UPDATE project_integrations SET merger_command=NULL,merger_prepare=NULL WHERE sequence=$1",
                [sequence])?;
            let project=project.parse().map_err(|_|StoreError::Internal)?;
            super::intent_state::integration_transition(&db,project,sequence)?;
            super::sync_targets::changed(&db,project)?;
        }
        let rows = db.prepare(&format!("SELECT i.project_id,i.sequence,COALESCE(i.resolution_oid,i.oid),i.base_oid,i.status
            FROM project_integrations i JOIN active_projects p ON p.id=i.project_id
            WHERE (i.status='conflict' OR ({FAILED_CANDIDATE})) AND i.merger_command IS NULL AND NOT p.paused
            AND i.retry_after_ms<=$1
            ORDER BY i.sequence LIMIT 16 FOR UPDATE OF i SKIP LOCKED"))?
            .query_map([now], |r| Ok((r.get::<_, String>(0)?,r.get::<_, u64>(1)?,r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,r.get::<_,String>(4)?)))?.collect::<pg::Result<Vec<_>>>()?;
        for (project, sequence, oid, pinned, status) in rows {
            // Model/runner availability and preparation are asynchronous. Give
            // later conflicts a turn even when the oldest batch cannot start.
            db.execute("UPDATE project_integrations SET retry_after_ms=$1 WHERE sequence=$2",
                params![now.saturating_add(10_000), sequence])?;
            let id: ProjectId = project.parse().map_err(|_| StoreError::Internal)?;
            if base(&db, id).ok().as_deref() != Some(&pinned) {
                db.execute("UPDATE project_integrations SET status='queued',merger_prepare=NULL,retry_after_ms=0 WHERE sequence=$1", [sequence])?;
                super::intent_state::integration_transition(&db,id,sequence)?;
                continue;
            }
            let cause=super::agent_policy::Repair::Integration(sequence);
            if !super::agent_policy::available(&db,cause)? {continue;}
            let failure=db.query_row("SELECT v.state,v.log_utf8 FROM project_validation_runs v
                JOIN project_integrations checked ON checked.sequence=v.integration
                JOIN project_integrations i ON i.project_id=checked.project_id
                WHERE i.sequence=$1 AND i.status='proposed' AND v.commit_oid=i.resolution_oid
                ORDER BY v.sequence DESC LIMIT 1",
                [sequence],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Vec<u8>>(1)?))).optional()?;
            let Some(instruction)=integration_repair_prompt(&status,&pinned,&oid,
                failure.as_ref().map(|(state,log)|(state.as_str(),log.as_slice()))) else {continue;};
            let repairs=db.prepare("SELECT DISTINCT p.commit_oid FROM project_validation_runs v
                JOIN project_engineer_publications p ON p.command_id=v.engineer_command
                WHERE v.integration=$1")?.query_map([sequence],|r|r.get::<_,String>(0))?
                .collect::<pg::Result<Vec<_>>>()?;
            let script_repairs=if repairs.is_empty(){String::new()}else{format!(
                "\nAlso merge these Project Engineer script-repair commits and preserve them as ancestors of \
                your result: {}. Resolve the script integration conflict without weakening validation or tests.",
                repairs.join(", "))};
            let previous=db.query_row("SELECT c.id FROM integration_merger_commands h
                JOIN commands c ON c.id=h.command_id WHERE h.integration=$1
                AND c.state IN ('succeeded','failed') ORDER BY c.rowid DESC LIMIT 1",
                [sequence],|r|r.get::<_,String>(0)).optional()?;
            let recovery=if let Some(previous)=previous {
                let command=super::command_storage::load(&db,previous.parse().map_err(|_|StoreError::Internal)?)?;
                let summary=match &command.result {
                    Some(CommandOutput::Agent {agent})=>agent.summary.as_str(),
                    _=>command.agent_progress.as_ref().map_or("",|agent|agent.summary.as_str()),
                };
                format!("\n\nA previous integration-repair attempt ended without an integrated result. \
                    Inspect the existing worktree and diagnose the previous failure before continuing. \
                    Preserve useful existing changes; do not blindly repeat failed steps. \
                    If a concrete technical problem prevents progress, report its exact cause. \
                    Previous command: {previous}\nPrevious result:\n{summary}")
            } else {String::new()};
            db.execute_batch("SAVEPOINT start_project_merger")?;
            match super::project_merger::enqueue_integration(&db,id,sequence,
                format!("{PERSONAL_MERGER_PREFIX}{sequence} {pinned} {oid}\n\n{instruction}{script_repairs}{recovery}")) {
                Ok(command)=>{
                    if let Some(command)=&command {
                        super::agent_policy::claim(&db,cause,command.id)?;
                        if failure.is_some() {
                            db.execute("UPDATE project_validation_runs SET repair_command=$1
                                WHERE id=(SELECT v.id FROM project_validation_runs v
                                    JOIN project_integrations checked ON checked.sequence=v.integration
                                    WHERE checked.project_id=$2 AND v.commit_oid=$3
                                    ORDER BY v.sequence DESC LIMIT 1)",
                                params![command.id.to_string(),project,oid])?;
                        }
                    }
                    db.execute("UPDATE project_integrations SET merger_prepare=(SELECT prepare_id FROM project_mergers WHERE project_id=$1),
                        merger_command=$2 WHERE sequence=$3",
                        params![project,command.as_ref().map(|c|c.id.to_string()),sequence])?;
                    super::intent_state::integration_transition(&db,id,sequence)?;
                },
                Err(StoreError::Invalid(_)|StoreError::WorkConflict|StoreError::RevisionConflict(_))=>{
                    db.execute_batch("ROLLBACK TO start_project_merger")?;
                },
                Err(error)=>return Err(error),
            }
            db.execute_batch("RELEASE start_project_merger")?;
        }
        db.commit()?;
        Ok(())
    }
}

const PERSONAL_RETRYABLE: &str = "i.status='conflict' AND (
    EXISTS(SELECT 1 FROM commands c WHERE c.id=i.merger_command AND c.state IN ('succeeded','failed')) OR
    (i.merger_command IS NULL AND EXISTS(SELECT 1 FROM commands c WHERE c.id=i.merger_prepare AND c.state='failed')))";

fn delivery_command(db: &Transaction<'_>, project: ProjectId, runner: RunnerId, input: &wire::IntentSubmission) -> Result<RunnerCommand> {
    let cmd = work::command(db, input.command, runner, input.epoch)?;
    if cmd.state != CommandState::Accepted {
        return Err(StoreError::WorkState("Publication command is not accepted; reconcile its current result through ACK"));
    }
    if work::stream(db, cmd.stream_id)?.project_id != project {
        return Err(StoreError::WorkOwnership("Publication command belongs to a different project assignment"));
    }
    if super::controls::holds_execution(super::controls::load(db,cmd.stream_id)?.map(|control|control.state)) {
        return Err(StoreError::WorkBusy("Git publication is held by a stream control; reconcile the pause before resubmitting the retained snapshot"));
    }
    if let Some((sequence, base, _)) = personal_merger(&cmd) {
        let linked: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM project_integrations WHERE sequence=$1 AND project_id=$2 AND merger_command=$3)",
            params![sequence,project.to_string(),input.command.to_string()], |r| r.get(0))?;
        if !linked || input.base.as_deref() != Some(base) { return Err(StoreError::WorkState("Personal Merger submission does not match its saved integration and pinned base")); }
    } else if project_merger_base(&cmd).is_some() {
        let linked:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM project_mergers WHERE project_id=$1 AND command_id=$2)",
            params![project.to_string(),cmd.id.to_string()],|r|r.get(0))?;
        if !linked || input.base.is_some() {return Err(StoreError::WorkState("Project Merger submission does not match its current command binding"));}
    } else if merger::reviewed_source(db, &cmd)?.is_none()
                || input.base.as_deref() != reviewed_integration_base(&cmd) {
        return Err(StoreError::WorkState("Publication source approval or pinned integration base is no longer current; retain the snapshot for Factory reconciliation"));
    }
    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_failed_validation_is_history_only_while_unblocked_repair_owns_work() {
        for failed in ["failed","script_error"] {
            assert!(candidate_failure_blocks(Some(failed),false,None));
            assert!(!candidate_failure_blocks(Some(failed),true,None));
            // Stopping/failing recovery exposes the unchanged failed check.
            assert!(candidate_failure_blocks(Some(failed),false,None));
            for blocker in ["workspace_failed","internal_failure","model_missing"] {
                assert!(!candidate_failure_blocks(Some(failed),false,Some(blocker)),
                    "The new execution error must not be overwritten by the old validation failure");
            }
        }
        for state in [None,Some("queued"),Some("running"),Some("succeeded")] {
            for working in [false,true] {
                assert!(!candidate_failure_blocks(state,working,None));
            }
        }
    }

    #[test]
    fn stateless_repair_assignment_updates_intent_in_the_owning_transaction() {
        let source=include_str!("project_integrations.rs");
        let assignment=source.split_once("UPDATE project_integrations SET merger_prepare=(SELECT prepare_id").unwrap().1
            .split_once("Err(StoreError::Invalid").unwrap().0;
        assert!(assignment.contains("super::intent_state::integration_transition(&db,id,sequence)?"));
        let rebase=source.split_once("if base(&db, id).ok().as_deref() != Some(&pinned)").unwrap().1
            .split_once("continue;").unwrap().0;
        assert!(rebase.contains("super::intent_state::integration_transition(&db,id,sequence)?"));
    }

    #[test]
    fn stateless_failed_candidate_keeps_submission_identity_even_if_already_submitted() {
        let original = "a".repeat(40);
        let failed = "b".repeat(40);
        let mut row: wire::Integration = serde_json::from_value(serde_json::json!({
            "sequence": 698, "source": "desktop/client", "oid": original,
            "status": "proposed", "base": "c".repeat(40), "resolution": failed
        })).unwrap();
        let receipts = std::collections::BTreeSet::from([
            (row.source.clone(), original.clone()), (row.source.clone(), failed.clone())
        ]);
        for state in [Status::Conflict, Status::Queued, Status::Proposed] {
            row.status = state;
            assert_eq!(repair_source(&row), failed);
            assert_eq!(row.oid, original);
            assert!(receipts.contains(&(row.source.clone(), row.oid.clone())));
        }
        row.resolution = None;
        assert_eq!(repair_source(&row), original);
        let migration = include_str!("../../postgres/118_integration_candidate_identity.sql");
        assert!(migration.contains("status <> 'proposed' OR resolution_oid IS NOT NULL"));
        assert!(migration.contains("status <> 'integrated' OR resolution_oid IS NULL"));
        assert!(!migration.contains("UNIQUE"));
    }

    #[test]
    fn stateless_queue_combines_real_git_branches_without_advancing_main() {
        let directory=tempfile::tempdir().unwrap();
        let repo=directory.path();
        git::checked(repo,&["init","--bare","--object-format=sha1"]).unwrap();
        let tree=git::checked(repo,&["mktree"]).unwrap();
        let root=git::checked(repo,&["commit-tree",&tree,"-m","root"]).unwrap();
        git::checked(repo,&["update-ref","refs/heads/main",&root]).unwrap();
        let commit=|name:&str,parent:&str|
            git::checked(repo,&["commit-tree",&tree,"-p",parent,"-m",name]).unwrap();
        let first=commit("first",&root);
        let second=commit("second",&first);
        let independent=commit("independent",&root);
        let tips=vec![first,second,independent];
        let candidate=merge_queue(&root,tips.clone(),|base,tip|
            git::merge_tips(repo,base,&[tip.to_owned()])).unwrap().unwrap();
        for tip in &tips {assert!(git::ancestor(repo,tip,&candidate).unwrap());}
        assert!(git::ancestor(repo,&root,&candidate).unwrap());
        assert_eq!(git::checked(repo,&["rev-parse","refs/heads/main"]).unwrap(),root);
        assert_eq!(merge_queue(&root,tips,|base,tip|
            git::merge_tips(repo,base,&[tip.to_owned()])).unwrap().as_deref(),Some(candidate.as_str()));
    }

    #[test]
    fn stateless_queue_validates_only_the_combined_candidate() {
        let mut merges=Vec::new();
        let result=merge_queue("main",["a","b","c"].map(str::to_owned),|base,tip| {
            merges.push((base.to_owned(),tip.to_owned()));
            Ok(Some(format!("{base}+{tip}")))
        }).unwrap();
        assert_eq!(result.as_deref(),Some("main+a+b+c"));
        assert_eq!(merges,vec![("main".into(),"a".into()),
            ("main+a".into(),"b".into()),("main+a+b".into(),"c".into())]);
    }

    #[test]
    fn stateless_queue_skips_later_conflicts_but_never_omits_its_owner() {
        for conflict in 0..3 {
            let mut calls=0;
            let result=merge_queue("main",["a","b","c"].map(str::to_owned),|_,tip| {
                let fails=calls==conflict;
                calls+=1;
                Ok((!fails).then(||tip.to_owned()))
            }).unwrap();
            assert_eq!(calls,if conflict==0 {1} else {3});
            assert_eq!(result.as_deref(),match conflict {0=>None,1=>Some("c"),_=>Some("b")});
        }
        assert!(merge_queue("main",["a".into()],|_,_|Err(StoreError::Internal)).is_err());
        assert_eq!(merge_queue("main",[],|_,_|panic!("empty queue")).unwrap(),None);
    }

    #[test]
    fn stateless_integration_admission_has_no_role_runner_or_queue_head_dependency() {
        assert!(READY_INTEGRATIONS.contains("processing_until_ms<=$1"));
        assert!(READY_INTEGRATIONS.contains("retry_after_ms<=$1"));
        assert!(READY_INTEGRATIONS.contains("NOT p.paused"));
        assert!(READY_INTEGRATIONS.contains("DISTINCT ON (i.project_id)"));
        for unrelated in ["commands", "command_agents", "runner", "earlier", "status<>'integrated'"] {
            assert!(!READY_INTEGRATIONS.contains(unrelated), "{unrelated}");
        }
    }

    #[test]
    fn stateless_proposal_decisions_never_advance_a_stale_or_unvalidated_candidate() {
        // All combinations, including a head change during validation and
        // lost/repeated validation notifications, use the production decision.
        for head in ["base","newer"] {
            for validated in [false,true] {
                let action=proposal_action("base",head,validated);
                assert_eq!(action==ProposalAction::Advance,head=="base" && validated);
                assert_eq!(action==ProposalAction::Rebase,head!="base");
                assert_eq!(action==ProposalAction::Validate,head=="base" && !validated);
                for _ in 0..4 {assert_eq!(proposal_action("base",head,validated),action);}
            }
        }
        assert_eq!(proposal_action("base","base",false),ProposalAction::Validate);
        assert_eq!(proposal_action("base","newer",true),ProposalAction::Rebase);
        assert_eq!(proposal_action("newer","newer",false),ProposalAction::Validate);
        assert_eq!(proposal_action("newer","newer",true),ProposalAction::Advance);
    }

    #[test]
    fn stateless_validation_repair_preserves_pinned_history_and_cannot_bypass_revalidation() {
        let directory=tempfile::tempdir().unwrap();
        let repo=directory.path();
        git::checked(repo,&["init","--bare","--object-format=sha1"]).unwrap();
        let tree=git::checked(repo,&["mktree"]).unwrap();
        let base=git::checked(repo,&["commit-tree",&tree,"-m","Factory"]).unwrap();
        let candidate=git::checked(repo,&["commit-tree",&tree,"-p",&base,"-m","Failed candidate"]).unwrap();
        let repaired=git::checked(repo,&["commit-tree",&tree,"-p",&candidate,"-m","Repair"]).unwrap();
        let unrelated=git::checked(repo,&["commit-tree",&tree,"-p",&base,"-m","Drops candidate"]).unwrap();
        assert!(validate_resolution(repo,&base,&candidate,&repaired).is_ok());
        assert!(validate_resolution(repo,&base,&candidate,&unrelated).is_err());
        assert!(validate_resolution(repo,&base,&candidate,&candidate).is_ok(),"Tooling repair may leave the tip unchanged");
        for result in [&candidate,&repaired] {
            assert_ne!(result,&base);
            assert_eq!(proposal_action(&base,&base,false),ProposalAction::Validate);
        }
        assert_eq!(proposal_action(&base,&base,true),ProposalAction::Advance);
        assert_eq!(proposal_action(&base,&repaired,true),ProposalAction::Rebase);
    }

    #[test]
    fn stateless_later_git_failure_cannot_poison_a_valid_batch_owner() {
        let result=merge_queue("base",["clean","broken","later"].map(str::to_owned),|_,tip| {
            if tip=="broken" {Err(StoreError::Internal)} else {Ok(Some(tip.into()))}
        }).unwrap();
        assert_eq!(result.as_deref(),Some("clean"));
        assert!(merge_queue("base",["broken".into()],|_,_|Err(StoreError::Internal)).is_err());
    }

    #[test]
    fn stateless_bounded_batch_explores_all_clean_conflict_and_error_combinations() {
        for encoded in 0..81u32 {
            let outcomes=(0..4).map(|i|(encoded/3u32.pow(i))%3).collect::<Vec<_>>();
            let mut called=0;
            let result=merge_queue("base",(0..4).map(|i|format!("tip{i}")),|base,tip| {
                let outcome=outcomes[called];called+=1;
                match outcome {
                    0=>Ok(Some(format!("{base}+{tip}"))),
                    1=>Ok(None),
                    _=>Err(StoreError::Internal),
                }
            });
            match outcomes[0] {
                1=>{assert_eq!(result.unwrap(),None);assert_eq!(called,1);}
                2=>{assert!(result.is_err());assert_eq!(called,1);}
                _=>{
                    let candidate=result.unwrap().unwrap();
                    assert!(candidate.starts_with("base+tip0"),"{encoded}: {candidate}");
                    let stop=outcomes.iter().position(|state|*state==2).unwrap_or(4);
                    assert_eq!(called,if stop<4 {stop+1} else {4});
                    for (i,state) in outcomes.iter().enumerate() {
                        assert_eq!(candidate.contains(&format!("tip{i}")),i<stop && *state==0,
                            "batch {encoded}, tip {i}: {candidate}");
                    }
                }
            }
        }
    }

    #[test]
    fn stateless_content_conflict_does_not_stop_an_independent_git_submission() {
        let directory=tempfile::tempdir().unwrap();
        let repo=directory.path();
        git::checked(repo,&["init","-b","main"]).unwrap();
        std::fs::write(repo.join("shared.txt"),"base\n").unwrap();
        git::checked(repo,&["add","."]).unwrap();
        git::checked(repo,&["commit","-m","base"]).unwrap();
        let root=git::checked(repo,&["rev-parse","HEAD"]).unwrap();
        let commit=|parent:&str,file:&str,text:&str| {
            git::checked(repo,&["checkout","--detach",parent]).unwrap();
            std::fs::write(repo.join(file),text).unwrap();
            git::checked(repo,&["add",file]).unwrap();
            git::checked(repo,&["commit","-m",file]).unwrap();
            git::checked(repo,&["rev-parse","HEAD"]).unwrap()
        };
        let head=commit(&root,"shared.txt","left\n");
        let conflict=commit(&root,"shared.txt","right\n");
        let independent=commit(&root,"independent.txt","independent\n");
        git::checked(repo,&["update-ref","refs/heads/main",&head]).unwrap();
        let merge=|base:&str,tip:&str|git::merge_tips(repo,base,&[tip.to_owned()]);
        // First pass records the actual conflict. Its agent can remain waiting;
        // the next queued submission does not depend on that agent or runner.
        assert_eq!(merge_queue(&head,[conflict.clone(),independent.clone()],merge).unwrap(),None);
        let candidate=merge_queue(&head,[independent.clone()],merge).unwrap().unwrap();
        assert!(git::ancestor(repo,&head,&candidate).unwrap());
        assert!(git::ancestor(repo,&independent,&candidate).unwrap());
        assert!(!git::ancestor(repo,&conflict,&candidate).unwrap());
        assert_eq!(git::checked(repo,&["show",&format!("{candidate}:shared.txt")]).unwrap(),"left");
        assert_eq!(git::checked(repo,&["rev-parse","refs/heads/main"]).unwrap(),head);
        assert_eq!(proposal_action(&head,&head,false),ProposalAction::Validate);
        assert_eq!(proposal_action(&head,&head,true),ProposalAction::Advance);
        // Git objects remain immutable; repeated scheduling yields the same candidate.
        assert_eq!(merge_queue(&head,[independent],merge).unwrap(),Some(candidate));
    }

    #[test]
    fn stateless_validation_failures_schedule_pinned_repairs_without_becoming_git_conflicts() {
        let source=include_str!("project_integrations.rs").split("fn personal_merger_tick").nth(1).unwrap()
            .split("const PERSONAL_RETRYABLE").next().unwrap();
        assert!(source.contains("OR ({FAILED_CANDIDATE})"));
        assert!(!source.contains("SET {REPAIR_CONFLICT_SET}"));
        assert!(source.contains("integration_repair_prompt(&status,&pinned,&oid,"));
        assert!(source.contains("SET repair_command=$1"));
        assert!(FAILED_CANDIDATE.contains("v.commit_oid=i.resolution_oid"));
        assert!(FAILED_CANDIDATE.contains("ORDER BY v.sequence DESC LIMIT 1"));
        assert!(FAILED_CANDIDATE.contains("('failed','script_error')"));
        let prompt=validation_repair_prompt("base","candidate",b"schema is stale");
        for required in ["`base`","`candidate`","schema is stale","not a Git conflict",
            "Do not weaken, skip or remove checks","validates the result again"] {
            assert!(prompt.contains(required),"{required}");
        }
        for status in ["queued","proposed","conflict","integrated"] {
            for check in [None,Some("queued"),Some("running"),Some("succeeded"),Some("interrupted"),
                Some("failed"),Some("script_error")] {
                let prompt=integration_repair_prompt(status,"base","source",check.map(|state|(state,b"failure".as_slice())));
                assert_eq!(prompt.is_some(),status=="conflict" ||
                    status=="proposed" && matches!(check,Some("failed"|"script_error")),"{status}/{check:?}");
            }
        }
    }

    #[test]
    #[ignore = "Requires explicit permission to start a test database"]
    fn postgres_merger_progress_prefers_running_work_then_the_queue_head() {
        let directory=tempfile::tempdir().unwrap();
        let store=Store::open_test(&directory.path().join("merger-progress.db")).unwrap();
        let project=store.create_project(CreateProject {request_id:RequestId::new(),name:"Merger progress".into(),
            key:None,logo:None,repository:"factory:managed".into(),base_branch:"main".into(),runner_mapping:None}).unwrap();
        let id=project.id.to_string();
        let db=store.0.get().unwrap();
        let head="a".repeat(40);
        let source="b".repeat(40);
        let candidate="c".repeat(40);
        db.execute("INSERT INTO project_sync(project_id,head,revision,bootstrap_ms) VALUES($1,$2,1,0)
            ON CONFLICT(project_id) DO UPDATE SET head=excluded.head",params![id,head]).unwrap();
        let older:u64=db.query_row("INSERT INTO project_integrations(project_id,source,oid) VALUES($1,'older',$2) RETURNING sequence",
            params![id,head],|r|r.get(0)).unwrap();
        let active:u64=db.query_row("INSERT INTO project_integrations(project_id,source,oid,status,base_oid,resolution_oid)
            VALUES($1,'active',$2,'proposed',$3,$4) RETURNING sequence",params![id,source,head,candidate],|r|r.get(0)).unwrap();
        db.execute("INSERT INTO project_integrations(project_id,source,oid) VALUES($1,'newer',$2)",params![id,source]).unwrap();
        let run=RequestId::new().to_string();
        db.execute("INSERT INTO project_validation_runs(id,integration,commit_oid,state,started_ms,registration)
            VALUES($1,$2,$3,'running',1,$4)",params![run,active,candidate,RegistrationId::new().to_string()]).unwrap();
        let read=||merger_progress(&db,project.id,false,None).unwrap().unwrap();
        let progress=read();
        assert_eq!(progress.integration,active);
        assert_eq!(progress.commit.as_deref(),Some(candidate.as_str()));
        assert_eq!(progress.validation_state.as_deref(),Some("running"));
        assert!(progress.working);

        // The old run must not count as active once the candidate changes.
        db.execute("UPDATE project_integrations SET resolution_oid=$1 WHERE sequence=$2",params![source,active]).unwrap();
        let progress=read();
        assert_eq!(progress.integration,older);
        assert_eq!(progress.status,Status::Queued);
        assert!(!progress.working);
    }
}
