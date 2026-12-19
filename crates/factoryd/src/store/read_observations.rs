//! Transient observations of immutable Git identities. No domain state is copied
//! or persisted. Only the background worker computes; requests only look up.
use super::*;
use factory_protocol::project_sync::{CommitDistance, ObservationStatus};
use std::{collections::BTreeMap, time::{Duration, Instant}};

#[derive(Default)]
pub(super) struct Observations {
    projects_after: Option<String>,
    pub(super) sync_after: Option<String>,
    scripts: BTreeMap<(ProjectId, String), Sample<bool>>,
    distances: BTreeMap<(ProjectId, String, String), Sample<CommitDistance>>,
}

struct Sample<T> {
    value: Option<T>,
    sampled: Instant,
    running: bool,
}

fn due<T>(sample: Option<&Sample<T>>) -> bool {
    // Also recover an interrupted worker's expired in-memory running marker.
    sample.is_none_or(|sample| sample.value.is_none() && sample.sampled.elapsed() >= Duration::from_secs(30))
}

fn status<T>(sample: Option<&Sample<T>>) -> ObservationStatus {
    match sample {
        None => ObservationStatus::Pending,
        Some(sample) if sample.running => ObservationStatus::Running,
        Some(sample) if sample.value.is_some() => ObservationStatus::Ready,
        Some(_) => ObservationStatus::Failed,
    }
}

impl Store {
    pub(super) fn observed_script(&self, project: ProjectId, head: &str) -> Option<bool> {
        self.4.lock().ok()?.scripts.get(&(project, head.to_owned()))?.value
    }

    pub(super) fn script_observation(&self, project: ProjectId, head: &str) -> ObservationStatus {
        self.4.lock().map(|cache| status(cache.scripts.get(&(project,head.into()))))
            .unwrap_or(ObservationStatus::Failed)
    }

    pub(super) fn distance_observation(&self, project: ProjectId, head: &str, commit: &str) -> ObservationStatus {
        self.4.lock().map(|cache| status(cache.distances.get(&(project,head.into(),commit.into()))))
            .unwrap_or(ObservationStatus::Failed)
    }

    pub(super) fn observed_distance(&self, project: ProjectId, head: &str, commit: &str) -> Option<CommitDistance> {
        self.4.lock().ok()?.distances.get(&(project, head.to_owned(), commit.to_owned()))?.value.clone()
    }

    /// Bounded project batch, independent of frontend requests and the scheduler.
    /// Read leases are dropped before spawning processes. Immutable identity keys
    /// prevent late results from being displayed for a newer head/target.
    pub fn refresh_read_observations(&self) -> Result<()> {
        let after = self.4.lock().map_err(|_| StoreError::Internal)?.projects_after.clone();
        let projects = {
            let db = self.0.read().map_err(|_| StoreError::Internal)?;
            let mut statement = db.prepare("SELECT p.project_id,p.head FROM project_sync p
                JOIN active_projects a ON a.id=p.project_id
                WHERE p.head IS NOT NULL AND ($1::text IS NULL OR p.project_id>$1)
                ORDER BY p.project_id LIMIT 1")?;
            statement.query_map([after], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?
                .collect::<pg::Result<Vec<_>>>()?
        };
        self.4.lock().map_err(|_| StoreError::Internal)?.projects_after =
            projects.last().map(|(id,_)|id.clone());
        if projects.is_empty() {
            let active={
                let db=self.0.read().map_err(|_|StoreError::Internal)?;
                let mut statement=db.prepare("SELECT id FROM active_projects")?;
                statement.query_map([],|r|r.get::<_,String>(0))?.collect::<pg::Result<Vec<_>>>()?
            };
            let mut cache=self.4.lock().map_err(|_|StoreError::Internal)?;
            cache.scripts.retain(|(id,_),_|active.contains(&id.to_string()));
            cache.distances.retain(|(id,_,_),_|active.contains(&id.to_string()));
        }
        for (project, head) in projects {
            let project = project.parse().map_err(|_| StoreError::Internal)?;
            // Retain observations only for the current immutable head.
            self.4.lock().map_err(|_| StoreError::Internal)?.scripts
                .retain(|(id,oid),_|*id!=project || *oid==head);
            self.4.lock().map_err(|_| StoreError::Internal)?.distances
                .retain(|(id,oid,_),_|*id!=project || *oid==head);
            let mut work = 0;
            let script_due = due(self.4.lock().map_err(|_| StoreError::Internal)?
                .scripts.get(&(project,head.clone())));
            if script_due {
                self.4.lock().map_err(|_| StoreError::Internal)?.scripts
                    .insert((project,head.clone()),Sample {value:None,sampled:Instant::now(),running:true});
                let value = super::project_checks::validation_script(&self.2.join(project.to_string()), &head);
                self.4.lock().map_err(|_| StoreError::Internal)?.scripts
                    .insert((project,head.clone()),Sample {value,sampled:Instant::now(),running:false});
                work += 1;
            }
            let mut commits = {
                let db = self.0.read().map_err(|_| StoreError::Internal)?;
                let mut statement = db.prepare("SELECT commit_oid FROM project_local_targets
                    WHERE project_id=$1 AND commit_oid IS NOT NULL
                    UNION SELECT oid FROM project_sync_ready WHERE project_id=$1")?;
                statement.query_map([project.to_string()], |r| r.get::<_,String>(0))?
                    .collect::<pg::Result<Vec<_>>>()?
            };
            {
                let mut cache=self.4.lock().map_err(|_| StoreError::Internal)?;
                cache.distances.retain(|(id,_,commit),_|*id!=project || commits.contains(commit));
                // Never let repeatedly failing early targets starve later ones.
                commits.sort_by_key(|commit|cache.distances.get(&(project,head.clone(),commit.clone())).map(|s|s.sampled));
            }
            for commit in commits {
                if commit == head { continue; }
                let key = (project,head.clone(),commit.clone());
                if !due(self.4.lock().map_err(|_| StoreError::Internal)?.distances.get(&key)) {continue;}
                self.4.lock().map_err(|_| StoreError::Internal)?.distances
                    .insert(key.clone(),Sample {value:None,sampled:Instant::now(),running:true});
                let value = super::project_sync::commit_distance(&self.2.join(project.to_string()), &commit, &head);
                self.4.lock().map_err(|_| StoreError::Internal)?.distances
                    .insert(key,Sample {value,sampled:Instant::now(),running:false});
                work += 1;
                if work == 8 {break;}
            }
        }
        Ok(())
    }
}

/// Small read-only Git operations: bounded runtime and output, no inherited Git
/// configuration, hooks, journal writes or database lease. Tempfiles avoid pipe
/// deadlocks if Git emits more than a pipe buffer before exiting.
pub(super) fn git_output(repo: &std::path::Path, args: &[&str]) -> Option<String> {
    use std::{io::{Read, Seek, SeekFrom}, process::Stdio};
    let started = Instant::now();
    let mut output = tempfile::tempfile().ok()?;
    let mut command = super::project_sync::git_command(repo);
    let mut child = command.args(["-c","core.hooksPath=/dev/null","-c","gc.auto=0"])
        .args(args).stdin(Stdio::null()).stderr(Stdio::null())
        .stdout(Stdio::from(output.try_clone().ok()?)).spawn().ok()?;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() < Duration::from_secs(3) => std::thread::sleep(Duration::from_millis(10)),
            _ => {let _ = child.kill(); let _ = child.wait(); break None;}
        }
    };
    if crate::read_diagnostics::enabled() {
        eprintln!("factory_read_work operation=git duration_us={} succeeded={}",
            started.elapsed().as_micros(),status.as_ref().is_some_and(|s|s.success()));
    }
    if !status?.success() || output.metadata().ok()?.len() > 64*1024 {return None;}
    output.seek(SeekFrom::Start(0)).ok()?;
    let mut text = String::new();
    output.read_to_string(&mut text).ok()?;
    Some(text)
}

#[test]
fn stateless_read_observations_retry_failures_but_reuse_immutable_results() {
    assert!(due::<bool>(None));
    assert!(!due(Some(&Sample {value:Some(false),sampled:Instant::now()-Duration::from_secs(3600),running:false})));
    assert!(!due::<bool>(Some(&Sample {value:None,sampled:Instant::now(),running:false})));
    assert!(due::<bool>(Some(&Sample {value:None,sampled:Instant::now()-Duration::from_secs(31),running:false})));
    assert_eq!(status::<bool>(None),ObservationStatus::Pending);
    assert_eq!(status::<bool>(Some(&Sample {value:None,sampled:Instant::now(),running:true})),ObservationStatus::Running);
    assert!(due::<bool>(Some(&Sample {value:None,sampled:Instant::now()-Duration::from_secs(31),running:true})));
}

#[test]
fn stateless_late_observation_cannot_cross_project_head_or_target_identity() {
    let project=ProjectId::new();
    let mut cache=Observations::default();
    cache.distances.insert((project,"head-old".into(),"copy".into()),
        Sample {value:Some(CommitDistance {ahead:1,behind:2}),sampled:Instant::now(),running:false});
    for key in [(project,"head-new","copy"),(project,"head-old","copy-new"),(ProjectId::new(),"head-old","copy")] {
        assert_eq!(status(cache.distances.get(&(key.0,key.1.into(),key.2.into()))),ObservationStatus::Pending);
    }
    let same=cache.distances.get(&(project,"head-old".into(),"copy".into()));
    assert_eq!(status(same),ObservationStatus::Ready);
    assert!(!due(same));
}
