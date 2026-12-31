//! Actual deterministic Git calls, separate from native agent tool messages.
use super::*;
use factory_protocol::project_sync::{
    MergerGitLog, MergerGitOperation, MergerIntegrationEvent, MergerIntegrationStep, MergerView,
};
use std::{cell::RefCell, path::Path, process::Output};

struct Operation {
    integration: Option<u64>,
    started: u64,
    finished: u64,
    directory: String,
    args: Vec<String>,
    exit: Option<i32>,
    spawn_failed: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    truncated: bool,
}
thread_local! { static CAPTURES: RefCell<Vec<Vec<Operation>>> = const {RefCell::new(Vec::new())}; }
thread_local! { static INTEGRATION: std::cell::Cell<Option<u64>> = const {std::cell::Cell::new(None)}; }

/// Keep batched merges attached to the job whose tip is being merged.
pub(super) fn for_integration<T>(integration: u64, action: impl FnOnce() -> T) -> T {
    struct Restore(Option<u64>);
    impl Drop for Restore {
        fn drop(&mut self) {
            INTEGRATION.with(|current| current.set(self.0));
        }
    }
    let _restore = Restore(INTEGRATION.with(|current| current.replace(Some(integration))));
    action()
}

const STREAM_LIMIT: usize = 64 * 1024;

fn bounded_output(stdout: &[u8], stderr: &[u8]) -> (Vec<u8>, Vec<u8>, bool) {
    (
        stdout[..stdout.len().min(STREAM_LIMIT)].to_vec(),
        stderr[..stderr.len().min(STREAM_LIMIT)].to_vec(),
        stdout.len() > STREAM_LIMIT || stderr.len() > STREAM_LIMIT,
    )
}

pub(super) fn output_preview(stdout: &str, stderr: &str) -> String {
    let lines = stdout.lines().take(3).chain(stderr.lines().take(3));
    let mut preview = lines.collect::<Vec<_>>().join("\n");
    if stdout.lines().count() > 3 || stderr.lines().count() > 3 {
        preview.push_str("\n…");
    }
    preview
}

pub(super) fn integration_failure(
    db: &Connection,
    project: ProjectId,
    integration: u64,
    started_since: u64,
) -> Result<Option<String>> {
    let failed: Option<(Option<i32>, bool, Option<Vec<u8>>)> = db
        .query_row(
            "SELECT g.exit_code,g.spawn_failed,o.stderr FROM project_merger_git_operations g
         LEFT JOIN project_merger_git_output o ON o.operation_sequence=g.sequence
          WHERE g.project_id=$1 AND g.integration_sequence=$2
            AND g.started_ms>=$3
           AND g.integration_step IS NULL AND (g.spawn_failed OR g.exit_code IS DISTINCT FROM 0)
         ORDER BY g.sequence DESC LIMIT 1",
            params![project.to_string(), integration, started_since],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(failed.map(|(exit, spawn, stderr)| {
        let detail = stderr
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default();
        let detail = detail.split_whitespace().collect::<Vec<_>>().join(" ");
        if spawn {
            format!("Git konnte nicht gestartet werden: {detail}")
        } else {
            format!(
                "Git ist mit Exit {} fehlgeschlagen: {detail}",
                exit.map_or_else(|| "Signal".into(), |c| c.to_string())
            )
        }
    }))
}

fn response_bytes(directory: &str, arguments: &[String]) -> Result<usize> {
    let bytes = serde_json::to_vec(&(directory, arguments))?.len() + 512;
    if bytes > 160_000 {
        return Err(StoreError::Invalid(
            "Git-Befehl überschreitet die Toolbox-Seitengrenze; nichts wurde abgeschnitten",
        ));
    }
    Ok(bytes)
}

pub(super) fn record(
    directory: &Path,
    args: &[&str],
    started: u64,
    output: &std::io::Result<Output>,
) {
    CAPTURES.with(|captures| {
        let mut captures = captures.borrow_mut();
        if let Some(capture) = captures.last_mut() {
            let (stdout, stderr, truncated) = match output {
                Ok(o) => bounded_output(&o.stdout, &o.stderr),
                Err(error) => bounded_output(&[], error.to_string().as_bytes()),
            };
            capture.push(Operation {
                integration: INTEGRATION.with(|current| current.get()),
                started,
                finished: crate::unix_ms().max(started),
                directory: directory.to_string_lossy().into_owned(),
                args: args.iter().map(|s| (*s).to_owned()).collect(),
                exit: output.as_ref().ok().and_then(|o| o.status.code()),
                spawn_failed: output.is_err(),
                stdout,
                stderr,
                truncated,
            });
        }
    });
}

pub(super) struct Capture {
    finished: bool,
}
impl Capture {
    pub fn start() -> Self {
        CAPTURES.with(|captures| captures.borrow_mut().push(Vec::new()));
        Self { finished: false }
    }
    pub fn save(
        mut self,
        db: &Transaction<'_>,
        project: ProjectId,
        integration: Option<u64>,
    ) -> Result<()> {
        let operations = CAPTURES.with(|captures| captures.borrow_mut().pop().unwrap_or_default());
        self.finished = true;
        let mut batch = None;
        for operation in operations {
            let integration = operation.integration.or(integration);
            // Exact JSON escaping is measured only in the application. Persist
            // the typed byte bound, never a serialized command document.
            let response_bytes = response_bytes(&operation.directory, &operation.args)?;
            let id:u64=db.query_row("WITH operation AS (INSERT INTO project_merger_git_operations
                (project_id,integration_sequence,started_ms,finished_ms,directory,exit_code,spawn_failed,response_bytes)
                VALUES($1,$2,$3,$4,$5,$6,$7,$8) RETURNING sequence),
                arguments AS (INSERT INTO project_merger_git_arguments(operation_sequence,position,value)
                    SELECT sequence,(ordinality-1)::integer,value FROM operation
                    CROSS JOIN unnest($9::text[]) WITH ORDINALITY AS a(value,ordinality))
                INSERT INTO project_merger_git_output(operation_sequence,stdout,stderr,truncated)
                    SELECT sequence,$10,$11,$12 FROM operation RETURNING operation_sequence",
                params![project.to_string(),integration,operation.started,operation.finished,
                    operation.directory,operation.exit,operation.spawn_failed,response_bytes,
                    operation.args,operation.stdout,operation.stderr,operation.truncated],|r|r.get(0))?;
            if integration.is_none() {
                let root = *batch.get_or_insert(id);
                db.execute(
                    "UPDATE project_merger_git_operations SET batch_sequence=$1 WHERE sequence=$2",
                    params![root, id],
                )?;
            }
        }
        Ok(())
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        if !self.finished {
            CAPTURES.with(|captures| {
                captures.borrow_mut().pop();
            });
        }
    }
}

impl Store {
    pub fn merger_git_log(&self, project: ProjectId, sequence: u64) -> Result<MergerGitLog> {
        if sequence > i64::MAX as u64 {
            return Err(StoreError::NotFound);
        }
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let mut log=db.query_row("SELECT g.integration_sequence,g.started_ms,g.finished_ms,g.directory,g.exit_code,g.spawn_failed,
                o.stdout,o.stderr,COALESCE(o.truncated,false),g.batch_sequence,
                EXISTS(SELECT 1 FROM project_merger_git_operations b WHERE b.project_id=g.project_id
                    AND b.batch_sequence=g.batch_sequence AND (b.spawn_failed OR b.exit_code IS DISTINCT FROM 0))
            FROM project_merger_git_operations g JOIN active_projects p ON p.id=g.project_id
            LEFT JOIN project_merger_git_output o ON o.operation_sequence=g.sequence
            WHERE g.project_id=$1 AND g.sequence=$2 AND g.integration_step IS NULL",
            params![project.to_string(),sequence],|r| {
                let stdout=r.get::<_,Option<Vec<u8>>>(6)?.map(|s|String::from_utf8_lossy(&s).into_owned());
                let stderr=r.get::<_,Option<Vec<u8>>>(7)?.map(|s|String::from_utf8_lossy(&s).into_owned());
                Ok(MergerGitLog {operation:MergerGitOperation {sequence,batch:r.get(9)?,batch_failed:r.get(10)?,integration:r.get(0)?,started_ms:r.get(1)?,
                    finished_ms:r.get(2)?,directory:r.get(3)?,exit_code:r.get(4)?,spawn_failed:r.get(5)?,arguments:Vec::new()},
                    stdout,stderr,truncated:r.get(8)?})
            }).optional()?.ok_or(StoreError::NotFound)?;
        log.operation.arguments = db
            .prepare(
                "SELECT value FROM project_merger_git_arguments
            WHERE operation_sequence=$1 ORDER BY position",
            )?
            .query_map([sequence], |r| r.get(0))?
            .collect::<pg::Result<Vec<_>>>()?;
        Ok(log)
    }

    pub fn capture_factory_merger_git<T>(
        &self,
        project: ProjectId,
        command: &RunnerCommand,
        action: impl FnOnce() -> T,
    ) -> Result<T> {
        let capture = Capture::start();
        let result = action();
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        // Preparation belongs to the same durable integration as the repair
        // prompt, not to a new top-level task for each Git subprocess.
        capture.save(
            &db,
            project,
            personal_merger(command).map(|(integration, _, _)| integration),
        )?;
        db.commit()?;
        Ok(result)
    }

    pub fn factory_merger_git(directory: &Path, args: &[&str]) -> Result<(bool, String)> {
        super::project_sync::git(directory, args)
    }
}

pub(super) fn milestone(
    db: &Transaction<'_>,
    project: ProjectId,
    integration: u64,
    step: MergerIntegrationStep,
    commit: &str,
    target: Option<(&str, &str)>,
    blocker: Option<&str>,
) -> Result<()> {
    use MergerIntegrationStep::*;
    let step = match step {
        Handoff => "handoff",
        FactoryMerged => "factory_merged",
        Conflict => "conflict",
        TargetConfirmed => "target_confirmed",
        TargetBlocked => "target_blocked",
    };
    let (branch, directory) = target.unwrap_or_default();
    let bytes = serde_json::to_vec(&(commit, branch, directory, blocker))?.len() + 512;
    db.execute("INSERT INTO project_merger_git_operations(project_id,integration_sequence,
        started_ms,finished_ms,directory,spawn_failed,response_bytes,integration_step,commit_oid,target_branch,blocker)
        VALUES($1,$2,$3,$3,$4,false,$5,$6,$7,$8,$9)",
        params![project.to_string(),integration,crate::unix_ms(),directory,bytes,step,commit,target.map(|_|branch),blocker])?;
    Ok(())
}

pub(super) fn page(
    db: &Connection,
    project: ProjectId,
    before: Option<u64>,
    timeline: bool,
    view: &mut MergerView,
) -> Result<()> {
    view.git_next_before = None;
    for candidate in pages(db, project, before, timeline, view.git_integration, None)? {
        append_candidate(view, candidate);
    }
    Ok(())
}

type Candidate = (
    Option<u64>,
    std::result::Result<MergerGitOperation, MergerIntegrationEvent>,
);

fn append_candidate(view: &mut MergerView, (next, candidate): Candidate) {
    view.git_next_before = next;
    match candidate {
        Ok(git) => view.git_operations.push(git),
        Err(event) => view.integration_events.push(event),
    }
}

pub(super) fn integration_pages(
    db: &Connection,
    project: ProjectId,
    ids: &[String],
    views: &mut std::collections::BTreeMap<u64, MergerView>,
) -> Result<()> {
    for candidate in pages(db, project, None, true, None, Some(ids))? {
        let id = match &candidate.1 {
            Ok(git) => git.integration.ok_or(StoreError::Internal)?,
            Err(event) => event.integration,
        };
        append_candidate(views.get_mut(&id).ok_or(StoreError::Internal)?, candidate);
    }
    Ok(())
}

fn pages(
    db: &Connection,
    project: ProjectId,
    before: Option<u64>,
    timeline: bool,
    single: Option<u64>,
    batch: Option<&[String]>,
) -> Result<Vec<Candidate>> {
    let mut values = params![project.to_string(), before.unwrap_or(i64::MAX as u64)];
    let integration = if let Some(ids) = batch {
        values.extend(params![ids.to_vec()]);
        " AND integration_sequence=batch.id::bigint"
    } else if let Some(id) = single {
        values.extend(params![id]);
        " AND integration_sequence=$3"
    } else {
        ""
    };
    let filter = format!(
        "{}{}{}",
        if timeline {
            ""
        } else {
            " AND integration_step IS NULL"
        },
        if timeline && single.is_none() && batch.is_none() {
            " AND sequence>COALESCE((SELECT through_git FROM project_integrator_timeline_cleanup WHERE project_id=$1),0)"
        } else {
            ""
        },
        integration
    );
    // Budget before loading arguments. The extra candidate is only a lookahead.
    let sql=format!("WITH candidates AS (
        SELECT sequence,integration_sequence,started_ms,finished_ms,directory,exit_code,spawn_failed,response_bytes,
               integration_step,commit_oid,target_branch,blocker,batch_sequence
        FROM project_merger_git_operations WHERE project_id=$1 AND sequence<$2{filter}
        ORDER BY sequence DESC LIMIT 9), bounded AS (
        SELECT sequence,integration_sequence,started_ms,finished_ms,directory,exit_code,spawn_failed,
            integration_step,commit_oid,target_branch,blocker,batch_sequence,
            lead(sequence) OVER (ORDER BY sequence DESC) IS NOT NULL AS more,
            sum(response_bytes) OVER (ORDER BY sequence DESC) AS bytes FROM candidates)
        SELECT sequence,integration_sequence,started_ms,finished_ms,directory,exit_code,spawn_failed,
               integration_step,commit_oid,target_branch,blocker,batch_sequence,
               EXISTS(SELECT 1 FROM project_merger_git_operations b WHERE b.project_id=$1
                   AND b.batch_sequence=bounded.batch_sequence AND (b.spawn_failed OR b.exit_code IS DISTINCT FROM 0)),
               more,ARRAY(SELECT a.value FROM project_merger_git_arguments a
                   WHERE a.operation_sequence=bounded.sequence ORDER BY a.position)
        FROM bounded WHERE bytes<=160000 ORDER BY sequence DESC LIMIT 8");
    // Apply the byte budget, lookahead and pagination independently to each
    // integration. A large first page must never consume another task's budget.
    let sql = if batch.is_some() {
        format!(
            "SELECT page.* FROM unnest($3::text[]) batch(id)
            CROSS JOIN LATERAL ({sql}) page ORDER BY batch.id,page.sequence DESC"
        )
    } else {
        sql
    };
    let candidates = db
        .prepare(&sql)?
        .query_map(values, |r| {
            let git = MergerGitOperation {
                sequence: r.get(0)?,
                batch: r.get(11)?,
                batch_failed: r.get(12)?,
                integration: r.get(1)?,
                started_ms: r.get(2)?,
                finished_ms: r.get(3)?,
                directory: r.get(4)?,
                exit_code: r.get(5)?,
                spawn_failed: r.get(6)?,
                arguments: r.get(14)?,
            };
            let next = r.get::<_, bool>(13)?.then_some(git.sequence);
            use MergerIntegrationStep::*;
            let step = match r.get::<_, Option<String>>(7)?.as_deref() {
                None => return Ok((next, Ok(git))),
                Some("handoff") => Handoff,
                Some("factory_merged") => FactoryMerged,
                Some("conflict") => Conflict,
                Some("target_confirmed") => TargetConfirmed,
                Some("target_blocked") => TargetBlocked,
                _ => return Err(pg::Error::Conversion),
            };
            Ok((
                next,
                Err(MergerIntegrationEvent {
                    sequence: git.sequence,
                    integration: git.integration.ok_or(pg::Error::Conversion)?,
                    at_ms: git.started_ms,
                    step,
                    commit: r.get(8)?,
                    branch: r.get(9)?,
                    directory: (!git.directory.is_empty()).then_some(git.directory),
                    blocker: r.get(10)?,
                }),
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    Ok(candidates)
}

#[cfg(test)]
#[path = "../../tests/unit/store/git_journal/tests.rs"]
mod tests;
