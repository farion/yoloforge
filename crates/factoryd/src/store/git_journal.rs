//! Actual deterministic Git calls, separate from native agent tool messages.
use super::*;
use factory_protocol::project_sync::{MergerGitLog, MergerGitOperation, MergerIntegrationEvent, MergerIntegrationStep, MergerView};
use std::{cell::RefCell,path::Path,process::Output};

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
pub(super) fn for_integration<T>(integration:u64, action:impl FnOnce()->T)->T {
    struct Restore(Option<u64>);
    impl Drop for Restore {
        fn drop(&mut self) {INTEGRATION.with(|current|current.set(self.0));}
    }
    let _restore=Restore(INTEGRATION.with(|current|current.replace(Some(integration))));
    action()
}

const STREAM_LIMIT: usize = 64 * 1024;

fn bounded_output(stdout: &[u8], stderr: &[u8]) -> (Vec<u8>,Vec<u8>,bool) {
    (stdout[..stdout.len().min(STREAM_LIMIT)].to_vec(),stderr[..stderr.len().min(STREAM_LIMIT)].to_vec(),
        stdout.len()>STREAM_LIMIT || stderr.len()>STREAM_LIMIT)
}

pub(super) fn output_preview(stdout: &str, stderr: &str) -> String {
    let lines=stdout.lines().take(3).chain(stderr.lines().take(3));
    let mut preview=lines.collect::<Vec<_>>().join("\n");
    if stdout.lines().count()>3 || stderr.lines().count()>3 {
        preview.push_str("\n…");
    }
    preview
}

pub(super) fn integration_failure(db:&Connection, project:ProjectId, integration:u64,started_since:u64)->Result<Option<String>> {
    let failed:Option<(Option<i32>,bool,Option<Vec<u8>>)>=db.query_row(
        "SELECT g.exit_code,g.spawn_failed,o.stderr FROM project_merger_git_operations g
         LEFT JOIN project_merger_git_output o ON o.operation_sequence=g.sequence
          WHERE g.project_id=$1 AND g.integration_sequence=$2
            AND g.started_ms>=$3
           AND g.integration_step IS NULL AND (g.spawn_failed OR g.exit_code IS DISTINCT FROM 0)
         ORDER BY g.sequence DESC LIMIT 1",
        params![project.to_string(),integration,started_since],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
    Ok(failed.map(|(exit,spawn,stderr)| {
        let detail=stderr.map(|bytes|String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default();
        let detail=detail.split_whitespace().collect::<Vec<_>>().join(" ");
        if spawn {format!("Git konnte nicht gestartet werden: {detail}")}
        else {format!("Git ist mit Exit {} fehlgeschlagen: {detail}",exit.map_or_else(||"Signal".into(),|c|c.to_string()))}
    }))
}

fn response_bytes(directory: &str, arguments: &[String]) -> Result<usize> {
    let bytes=serde_json::to_vec(&(directory,arguments))?.len()+512;
    if bytes>160_000 {return Err(StoreError::Invalid("Git-Befehl überschreitet die Toolbox-Seitengrenze; nichts wurde abgeschnitten"));}
    Ok(bytes)
}

pub(super) fn record(directory: &Path, args: &[&str], started: u64, output: &std::io::Result<Output>) {
    CAPTURES.with(|captures| {
        let mut captures=captures.borrow_mut();
        if let Some(capture)=captures.last_mut() {
            let (stdout,stderr,truncated)=match output {
                Ok(o)=>bounded_output(&o.stdout,&o.stderr),
                Err(error)=>bounded_output(&[],error.to_string().as_bytes()),
            };
            capture.push(Operation {integration:INTEGRATION.with(|current|current.get()),started,finished:crate::unix_ms().max(started),
                directory:directory.to_string_lossy().into_owned(),args:args.iter().map(|s|(*s).to_owned()).collect(),
                exit:output.as_ref().ok().and_then(|o|o.status.code()),spawn_failed:output.is_err(),stdout,stderr,truncated});
        }
    });
}

pub(super) struct Capture { finished: bool }
impl Capture {
    pub fn start() -> Self {
        CAPTURES.with(|captures|captures.borrow_mut().push(Vec::new()));
        Self {finished:false}
    }
    pub fn save(mut self, db: &Transaction<'_>, project: ProjectId, integration: Option<u64>) -> Result<()> {
        let operations=CAPTURES.with(|captures|captures.borrow_mut().pop().unwrap_or_default());
        self.finished=true;
        let mut batch=None;
        for operation in operations {
            let integration=operation.integration.or(integration);
            // Exact JSON escaping is measured only in the application. Persist
            // the typed byte bound, never a serialized command document.
            let response_bytes=response_bytes(&operation.directory,&operation.args)?;
            let id:u64=db.query_row("INSERT INTO project_merger_git_operations
                (project_id,integration_sequence,started_ms,finished_ms,directory,exit_code,spawn_failed,response_bytes)
                VALUES($1,$2,$3,$4,$5,$6,$7,$8) RETURNING sequence",
                params![project.to_string(),integration,operation.started,operation.finished,
                    operation.directory,operation.exit,operation.spawn_failed,response_bytes],|r|r.get(0))?;
            if integration.is_none() {
                let root=*batch.get_or_insert(id);
                db.execute("UPDATE project_merger_git_operations SET batch_sequence=$1 WHERE sequence=$2",params![root,id])?;
            }
            db.execute("INSERT INTO project_merger_git_arguments(operation_sequence,position,value)
                SELECT $1,(ordinality-1)::integer,value FROM unnest($2::text[]) WITH ORDINALITY AS a(value,ordinality)",
                params![id,operation.args])?;
            db.execute("INSERT INTO project_merger_git_output(operation_sequence,stdout,stderr,truncated)
                VALUES ($1,$2,$3,$4)",params![id,operation.stdout,operation.stderr,operation.truncated])?;
        }
        Ok(())
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        if !self.finished {CAPTURES.with(|captures|{captures.borrow_mut().pop();});}
    }
}

impl Store {
    pub fn merger_git_log(&self, project: ProjectId, sequence: u64) -> Result<MergerGitLog> {
        if sequence>i64::MAX as u64 {return Err(StoreError::NotFound);}
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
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
        log.operation.arguments=db.prepare("SELECT value FROM project_merger_git_arguments
            WHERE operation_sequence=$1 ORDER BY position")?.query_map([sequence],|r|r.get(0))?
            .collect::<pg::Result<Vec<_>>>()?;
        Ok(log)
    }

    pub fn capture_factory_merger_git<T>(&self, project: ProjectId, command: &RunnerCommand, action: impl FnOnce()->T) -> Result<T> {
        let capture=Capture::start();
        let result=action();
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        // Preparation belongs to the same durable integration as the repair
        // prompt, not to a new top-level task for each Git subprocess.
        capture.save(&db,project,personal_merger(command).map(|(integration,_,_)|integration))?;
        db.commit()?;
        Ok(result)
    }

    pub fn factory_merger_git(&self, project: ProjectId, command: &RunnerCommand, directory: &Path, args: &[&str]) -> Result<(bool,String)> {
        if CAPTURES.with(|captures|!captures.borrow().is_empty()) {
            return super::project_sync::git(directory,args);
        }
        let capture=Capture::start();
        let result=super::project_sync::git(directory,args);
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        capture.save(&db,project,personal_merger(command).map(|(integration,_,_)|integration))?;
        db.commit()?;
        result
    }
}

pub(super) fn milestone(db: &Transaction<'_>, project: ProjectId, integration: u64,
    step: MergerIntegrationStep, commit: &str, target: Option<(&str,&str)>, blocker: Option<&str>) -> Result<()> {
    use MergerIntegrationStep::*;
    let step=match step {Handoff=>"handoff",FactoryMerged=>"factory_merged",Conflict=>"conflict",
        TargetConfirmed=>"target_confirmed",TargetBlocked=>"target_blocked"};
    let (branch,directory)=target.unwrap_or_default();
    let bytes=serde_json::to_vec(&(commit,branch,directory,blocker))?.len()+512;
    db.execute("INSERT INTO project_merger_git_operations(project_id,integration_sequence,
        started_ms,finished_ms,directory,spawn_failed,response_bytes,integration_step,commit_oid,target_branch,blocker)
        VALUES($1,$2,$3,$3,$4,false,$5,$6,$7,$8,$9)",
        params![project.to_string(),integration,crate::unix_ms(),directory,bytes,step,commit,target.map(|_|branch),blocker])?;
    Ok(())
}

pub(super) fn page(db: &Connection, project: ProjectId, before: Option<u64>, timeline: bool, view: &mut MergerView) -> Result<()> {
    let filter=format!("{}{}{}",if timeline {""} else {" AND integration_step IS NULL"},
        if timeline && view.git_integration.is_none() {
            " AND sequence>COALESCE((SELECT through_git FROM project_integrator_timeline_cleanup WHERE project_id=$1),0)"
        } else {""},
        view.git_integration.map(|id|format!(" AND integration_sequence={id}")).unwrap_or_default());
    // Budget before loading arguments. The extra candidate is only a lookahead.
    let candidates=db.prepare(&format!("WITH candidates AS (
        SELECT sequence,integration_sequence,started_ms,finished_ms,directory,exit_code,spawn_failed,response_bytes,
               integration_step,commit_oid,target_branch,blocker,batch_sequence
        FROM project_merger_git_operations WHERE project_id=$1 AND sequence<$2{filter}
        ORDER BY sequence DESC LIMIT 9), bounded AS (
        SELECT sequence,integration_sequence,started_ms,finished_ms,directory,exit_code,spawn_failed,
            integration_step,commit_oid,target_branch,blocker,batch_sequence,
            sum(response_bytes) OVER (ORDER BY sequence DESC) AS bytes FROM candidates)
        SELECT sequence,integration_sequence,started_ms,finished_ms,directory,exit_code,spawn_failed,
               integration_step,commit_oid,target_branch,blocker,batch_sequence,
               EXISTS(SELECT 1 FROM project_merger_git_operations b WHERE b.project_id=$1
                   AND b.batch_sequence=bounded.batch_sequence AND (b.spawn_failed OR b.exit_code IS DISTINCT FROM 0))
        FROM bounded WHERE bytes<=160000 ORDER BY sequence DESC LIMIT 8"))?
        .query_map(params![project.to_string(),before.unwrap_or(i64::MAX as u64)],|r| {
            let git=MergerGitOperation {sequence:r.get(0)?,batch:r.get(11)?,batch_failed:r.get(12)?,integration:r.get(1)?,started_ms:r.get(2)?,finished_ms:r.get(3)?,
                directory:r.get(4)?,exit_code:r.get(5)?,spawn_failed:r.get(6)?,arguments:Vec::new()};
            use MergerIntegrationStep::*;
            let step=match r.get::<_,Option<String>>(7)?.as_deref() {
                None=>return Ok((git.sequence,Ok(git))), Some("handoff")=>Handoff, Some("factory_merged")=>FactoryMerged,
                Some("conflict")=>Conflict, Some("target_confirmed")=>TargetConfirmed, Some("target_blocked")=>TargetBlocked,
                _=>return Err(pg::Error::Conversion),
            };
            Ok((git.sequence,Err(MergerIntegrationEvent {sequence:git.sequence,
                integration:git.integration.ok_or(pg::Error::Conversion)?,at_ms:git.started_ms,step,
                commit:r.get(8)?,branch:r.get(9)?,directory:(!git.directory.is_empty()).then_some(git.directory),blocker:r.get(10)?,
            })))
        })?.collect::<pg::Result<Vec<_>>>()?;
    view.git_next_before=if let Some((last,_))=candidates.last() {
        let more:bool=db.query_row(&format!("SELECT EXISTS(SELECT 1 FROM project_merger_git_operations
            WHERE project_id=$1 AND sequence<$2{filter})"),params![project.to_string(),*last],|r|r.get(0))?;
        more.then_some(*last)
    } else {None};
    for (_,candidate) in candidates {
        match candidate {Ok(git)=>view.git_operations.push(git),Err(event)=>view.integration_events.push(event)}
    }
    let entries=&mut view.git_operations;
    let ids=entries.iter().map(|e|e.sequence.to_string()).collect::<Vec<_>>();
    if !ids.is_empty() {
        let rows=db.prepare("SELECT operation_sequence,value FROM project_merger_git_arguments
            WHERE operation_sequence IN (SELECT value::bigint FROM unnest($1::text[]) AS ids(value))
            ORDER BY operation_sequence,position")?
            .query_map([ids],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        let mut arguments=std::collections::BTreeMap::<u64,Vec<String>>::new();
        for (id,value) in rows {arguments.entry(id).or_default().push(value);}
        for entry in entries {entry.arguments=arguments.remove(&entry.sequence).unwrap_or_default();}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_batched_merges_keep_each_intents_git_owner_and_restore_scope() {
        let capture=Capture::start();
        let directory=Path::new("/factory");
        let failed=Err(std::io::Error::other("test"));
        record(directory,&["rev-parse","HEAD"],1,&failed);
        for id in [7,8] {
            for_integration(id,||record(directory,&["merge-tree"],2,&failed));
        }
        for_integration(9,|| {
            for_integration(10,||record(directory,&["merge-tree"],3,&failed));
            record(directory,&["log"],4,&failed);
        });
        record(directory,&["log"],5,&failed);
        CAPTURES.with(|captures|assert_eq!(captures.borrow().last().unwrap().iter()
            .map(|operation|operation.integration).collect::<Vec<_>>(),
            [None,Some(7),Some(8),Some(10),Some(9),None]));
        drop(capture);
    }

    #[test]
    fn stateless_capture_identity_is_a_project_scoped_foreign_key_not_a_copied_status() {
        let sql=include_str!("../../postgres/134_integrator_git_batches.sql");
        assert!(sql.contains("FOREIGN KEY(project_id,batch_sequence)"));
        assert!(sql.contains("REFERENCES project_merger_git_operations(project_id,sequence)"));
        assert!(sql.contains("integration_sequence IS NULL AND batch_sequence<=sequence"));
        assert!(!sql.contains("ADD COLUMN status"));
    }

    #[test]
    fn stateless_captures_only_actual_git_processes_inside_the_scope() {
        let directory=tempfile::tempdir().unwrap();
        let capture=Capture::start();
        let result=super::super::project_sync::git(directory.path(),&["--version"]).unwrap();
        assert!(result.0 && result.1.starts_with("git version "));
        assert!(!super::super::project_sync::git(directory.path(),&["rev-parse","HEAD"]).unwrap().0);
        CAPTURES.with(|captures| {
            let captures=captures.borrow();
            let [operation,failed]=captures.last().unwrap().as_slice() else {panic!("two Git invocations expected")};
            assert_eq!(operation.exit,Some(0));
            assert!(!operation.spawn_failed);
            assert_eq!(operation.args.last().unwrap(),"--version");
            assert_eq!(operation.directory,directory.path().to_str().unwrap());
            assert!(operation.finished>=operation.started);
            assert!(operation.stdout.starts_with(b"git version "));
            assert!(operation.stderr.is_empty());
            assert!(failed.stderr.starts_with(b"fatal:"));
        });
        drop(capture);
        CAPTURES.with(|captures|assert!(captures.borrow().is_empty()));
    }

    #[test]
    fn stateless_git_output_is_bounded_with_a_short_preview() {
        let (stdout,stderr,truncated)=bounded_output(&vec![b'a';STREAM_LIMIT+1],b"Git error\n");
        assert_eq!(stdout.len(),STREAM_LIMIT);
        assert_eq!(stderr,b"Git error\n");
        assert!(truncated);
        assert_eq!(output_preview("one\ntwo\nthree\nfour\n","error\n"),"one\ntwo\nthree\nerror\n…");
    }

    #[test]
    fn toolbox_byte_budget_preserves_complete_arguments_below_the_normal_response_limit() {
        use factory_protocol::project_sync::{MergerGitOperation,MergerView};
        let directory=format!("/{}", "\\\n\"".repeat(900));
        let args=vec!["fetch".into(),"\\\n\"".repeat(1800)];
        let cost=response_bytes(&directory,&args).unwrap();
        let mut budget=0;
        let mut operations=Vec::new();
        for sequence in 1..=8 {
            if budget+cost>160_000 {break;}
            budget+=cost;
            operations.push(MergerGitOperation {sequence,batch:None,batch_failed:false,integration:Some(5),started_ms:u64::MAX,
                finished_ms:u64::MAX,directory:directory.clone(),arguments:args.clone(),
                exit_code:Some(129),spawn_failed:false});
        }
        let view=MergerView {git_operations:operations,..Default::default()};
        assert!(serde_json::to_vec(&view).unwrap().len()<200_000);
        assert_eq!(view.git_operations[0].arguments,args);
        assert!(response_bytes("/", &["\n".repeat(160_000)]).is_err());
    }

    #[test]
    fn merger_timeline_shares_the_git_byte_budget_with_milestones_and_current_status() {
        use factory_protocol::project_sync::{IntegrationStatus, MergerIntegrationProgress};
        let directory="\\\n\"".repeat(1365);
        let blocker="\\\n\"".repeat(682);
        let commit="a".repeat(64);
        let event=MergerIntegrationEvent {sequence:u64::MAX,integration:u64::MAX,at_ms:u64::MAX,
            step:MergerIntegrationStep::TargetBlocked,commit:commit.clone(),branch:Some("main".into()),
            directory:Some(directory.clone()),blocker:Some(blocker.clone())};
        let cost=serde_json::to_vec(&(&commit,"main",&directory,Some(&blocker))).unwrap().len()+512;
        assert!(serde_json::to_vec(&event).unwrap().len()<cost);
        let arguments=vec!["merge-tree".into(),"\n".repeat((159_000-cost)/2)];
        assert!(response_bytes("/repo",&arguments).unwrap()+cost<=160_000);
        let view=MergerView {integration_events:vec![event],git_operations:vec![MergerGitOperation {batch:None,batch_failed:false,
            sequence:1,integration:Some(1),started_ms:1,finished_ms:2,directory:"/repo".into(),
            arguments,exit_code:Some(1),spawn_failed:false,
        }],integration_progress:Some(MergerIntegrationProgress {integration:1,status:IntegrationStatus::Integrated,
            branch:Some("main".into()),target_confirmed:false,working:false,commit:Some(commit),validation_state:None,
            blocker:Some("target_main".into()),delivery_reason:Some(format!("{directory}: {blocker}"))}),..Default::default()};
        assert!(serde_json::to_vec(&view).unwrap().len()<200_000);
        assert_eq!(view.integration_progress.unwrap().status,IntegrationStatus::Integrated);
    }
}
