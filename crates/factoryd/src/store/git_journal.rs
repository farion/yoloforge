//! Actual deterministic Git calls, separate from native agent tool messages.
use super::*;
use std::{cell::RefCell,path::Path,process::Output};

struct Operation {
    started: u64,
    finished: u64,
    directory: String,
    args: Vec<String>,
    exit: Option<i32>,
    spawn_failed: bool,
}
thread_local! { static CAPTURES: RefCell<Vec<Vec<Operation>>> = const {RefCell::new(Vec::new())}; }

fn response_bytes(directory: &str, arguments: &[String]) -> Result<usize> {
    let bytes=serde_json::to_vec(&(directory,arguments))?.len()+512;
    if bytes>160_000 {return Err(StoreError::Invalid("Git-Befehl überschreitet die Toolbox-Seitengrenze; nichts wurde abgeschnitten"));}
    Ok(bytes)
}

pub(super) fn record(directory: &Path, args: &[&str], started: u64, output: &std::io::Result<Output>) {
    CAPTURES.with(|captures| {
        let mut captures=captures.borrow_mut();
        if let Some(capture)=captures.last_mut() {
            capture.push(Operation {started,finished:crate::unix_ms().max(started),
                directory:directory.to_string_lossy().into_owned(),args:args.iter().map(|s|(*s).to_owned()).collect(),
                exit:output.as_ref().ok().and_then(|o|o.status.code()),spawn_failed:output.is_err()});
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
        for operation in operations {
            // Exact JSON escaping is measured only in the application. Persist
            // the typed byte bound, never a serialized command document.
            let response_bytes=response_bytes(&operation.directory,&operation.args)?;
            let id:u64=db.query_row("INSERT INTO project_merger_git_operations
                (project_id,integration_sequence,started_ms,finished_ms,directory,exit_code,spawn_failed,response_bytes)
                VALUES($1,$2,$3,$4,$5,$6,$7,$8) RETURNING sequence",
                params![project.to_string(),integration,operation.started,operation.finished,
                    operation.directory,operation.exit,operation.spawn_failed,response_bytes],|r|r.get(0))?;
            db.execute("INSERT INTO project_merger_git_arguments(operation_sequence,position,value)
                SELECT $1,(ordinality-1)::integer,value FROM unnest($2::text[]) WITH ORDINALITY AS a(value,ordinality)",
                params![id,operation.args])?;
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
    pub fn factory_merger_git(&self, project: ProjectId, directory: &Path, args: &[&str]) -> Result<(bool,String)> {
        let capture=Capture::start();
        let result=super::project_sync::git(directory,args);
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        capture.save(&db,project,None)?;
        db.commit()?;
        result
    }
}

pub(super) fn page(db: &Connection, project: ProjectId, before: Option<u64>)
    -> Result<(Vec<factory_protocol::project_sync::MergerGitOperation>,Option<u64>)> {
    use factory_protocol::project_sync::MergerGitOperation;
    let mut entries=db.prepare("WITH candidates AS (
        SELECT sequence,integration_sequence,started_ms,finished_ms,directory,exit_code,spawn_failed,response_bytes
        FROM project_merger_git_operations WHERE project_id=$1 AND sequence<$2
        ORDER BY sequence DESC LIMIT 9), bounded AS (
        SELECT sequence,integration_sequence,started_ms,finished_ms,directory,exit_code,spawn_failed,
            sum(response_bytes) OVER (ORDER BY sequence DESC) AS bytes FROM candidates)
        SELECT sequence,integration_sequence,started_ms,finished_ms,directory,exit_code,spawn_failed
        FROM bounded WHERE bytes<=160000 ORDER BY sequence DESC LIMIT 8")?
        .query_map(params![project.to_string(),before.unwrap_or(i64::MAX as u64)],|r|Ok(MergerGitOperation {
            sequence:r.get(0)?,integration:r.get(1)?,started_ms:r.get(2)?,finished_ms:r.get(3)?,
            directory:r.get(4)?,exit_code:r.get(5)?,spawn_failed:r.get(6)?,arguments:Vec::new(),
        }))?.collect::<pg::Result<Vec<_>>>()?;
    let next=if let Some(last)=entries.last() {
        let more:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM project_merger_git_operations
            WHERE project_id=$1 AND sequence<$2)",params![project.to_string(),last.sequence],|r|r.get(0))?;
        more.then_some(last.sequence)
    } else {None};
    let ids=entries.iter().map(|e|e.sequence.to_string()).collect::<Vec<_>>();
    if !ids.is_empty() {
        let rows=db.prepare("SELECT operation_sequence,value FROM project_merger_git_arguments
            WHERE operation_sequence IN (SELECT value::bigint FROM unnest($1::text[]) AS ids(value))
            ORDER BY operation_sequence,position")?
            .query_map([ids],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        let mut arguments=std::collections::BTreeMap::<u64,Vec<String>>::new();
        for (id,value) in rows {arguments.entry(id).or_default().push(value);}
        for entry in &mut entries {entry.arguments=arguments.remove(&entry.sequence).unwrap_or_default();}
    }
    Ok((entries,next))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_only_actual_git_processes_inside_the_scope() {
        let directory=tempfile::tempdir().unwrap();
        let capture=Capture::start();
        let result=super::super::project_sync::git(directory.path(),&["--version"]).unwrap();
        assert!(result.0 && result.1.starts_with("git version "));
        CAPTURES.with(|captures| {
            let captures=captures.borrow();
            let [operation]=captures.last().unwrap().as_slice() else {panic!("one Git invocation expected")};
            assert_eq!(operation.exit,Some(0));
            assert!(!operation.spawn_failed);
            assert_eq!(operation.args.last().unwrap(),"--version");
            assert_eq!(operation.directory,directory.path().to_str().unwrap());
            assert!(operation.finished>=operation.started);
        });
        drop(capture);
        CAPTURES.with(|captures|assert!(captures.borrow().is_empty()));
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
            operations.push(MergerGitOperation {sequence,integration:Some(5),started_ms:u64::MAX,
                finished_ms:u64::MAX,directory:directory.clone(),arguments:args.clone(),
                exit_code:Some(129),spawn_failed:false});
        }
        let view=MergerView {git_operations:operations,..Default::default()};
        assert!(serde_json::to_vec(&view).unwrap().len()<200_000);
        assert_eq!(view.git_operations[0].arguments,args);
        assert!(response_bytes("/", &["\n".repeat(160_000)]).is_err());
    }
}
