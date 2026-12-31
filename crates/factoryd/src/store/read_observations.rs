//! Transient read projections, never independently persisted domain state.
//! Only background workers compute; requests only look up cached observations.
use super::*;
use factory_protocol::project_sync::{CommitDistance, ObservationStatus};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Observations {
    pub(super) archive_bodies: super::archive_observations::Bodies,
    pub(super) documents: super::prepared_intents::Documents,
    pub(super) question_bodies: super::questions::Bodies,
    pub(super) integrations: BTreeMap<u64, Arc<super::integration_observations::Sample>>,
    pub(super) integration_backfill: super::integration_observations::Backfill,
    pub(super) desktop: Option<Arc<super::desktop_observations::Observation>>,
    pub(super) desktop_generation: u64,
    pub(super) desktop_published_generation: u64,
    pub(super) capacity: BTreeMap<ProjectId, factory_protocol::ProjectCapacity>,
    scripts: BTreeMap<(ProjectId, String), Sample<bool>>,
    distances: BTreeMap<(ProjectId, String, String), Sample<CommitDistance>>,
    errors: BTreeMap<(ProjectId, String, String), String>,
}

struct Sample<T> {
    value: Option<T>,
    running: bool,
}

fn due<T>(sample: Option<&Sample<T>>) -> bool {
    // Called for project events, startup or a failed job's targeted retry.
    sample.is_none_or(|sample| sample.value.is_none() && !sample.running)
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
    pub(crate) fn observed_capacity(
        &self,
    ) -> BTreeMap<ProjectId, factory_protocol::ProjectCapacity> {
        self.4
            .lock()
            .map(|cache| cache.capacity.clone())
            .unwrap_or_default()
    }

    pub(super) fn observed_script(&self, project: ProjectId, head: &str) -> Option<bool> {
        self.4
            .lock()
            .ok()?
            .scripts
            .get(&(project, head.to_owned()))?
            .value
    }

    pub(super) fn script_observation(&self, project: ProjectId, head: &str) -> ObservationStatus {
        self.4
            .lock()
            .map(|cache| status(cache.scripts.get(&(project, head.into()))))
            .unwrap_or(ObservationStatus::Failed)
    }

    pub(super) fn distance_observation(
        &self,
        project: ProjectId,
        head: &str,
        commit: &str,
    ) -> ObservationStatus {
        self.4
            .lock()
            .map(|cache| status(cache.distances.get(&(project, head.into(), commit.into()))))
            .unwrap_or(ObservationStatus::Failed)
    }

    pub(super) fn observed_distance(
        &self,
        project: ProjectId,
        head: &str,
        commit: &str,
    ) -> Option<CommitDistance> {
        self.4
            .lock()
            .ok()?
            .distances
            .get(&(project, head.to_owned(), commit.to_owned()))?
            .value
            .clone()
    }

    pub(super) fn distance_error(
        &self,
        project: ProjectId,
        head: &str,
        commit: &str,
    ) -> Option<String> {
        self.4
            .lock()
            .ok()?
            .errors
            .get(&(project, head.into(), commit.into()))
            .cloned()
    }

    /// One triggered project, independent of frontend requests and the scheduler.
    /// Read leases are dropped before spawning processes. Immutable identity keys
    /// prevent late results from being displayed for a newer head/target.
    pub fn refresh_read_observations(&self, project: ProjectId) -> Result<()> {
        let mut failed = false;
        let projects = {
            let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
            let db = db_lease
                .read_transaction()
                .map_err(|_| StoreError::Internal)?;
            let mut statement = db.prepare(
                "SELECT p.project_id,p.head FROM project_sync p
                JOIN active_projects a ON a.id=p.project_id
                WHERE p.head IS NOT NULL AND p.project_id=$1",
            )?;
            statement
                .query_map([project.to_string()], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })?
                .collect::<pg::Result<Vec<_>>>()?
        };
        if projects.is_empty() {
            let mut cache = self.4.lock().map_err(|_| StoreError::Internal)?;
            cache.scripts.retain(|(id, _), _| *id != project);
            cache.distances.retain(|(id, _, _), _| *id != project);
            cache.errors.retain(|(id, _, _), _| *id != project);
        }
        for (project, head) in projects {
            let project = project.parse().map_err(|_| StoreError::Internal)?;
            // Retain observations only for the current immutable head.
            self.4
                .lock()
                .map_err(|_| StoreError::Internal)?
                .scripts
                .retain(|(id, oid), _| *id != project || *oid == head);
            self.4
                .lock()
                .map_err(|_| StoreError::Internal)?
                .distances
                .retain(|(id, oid, _), _| *id != project || *oid == head);
            self.4
                .lock()
                .map_err(|_| StoreError::Internal)?
                .errors
                .retain(|(id, oid, _), _| *id != project || *oid == head);
            let script_due = due(self
                .4
                .lock()
                .map_err(|_| StoreError::Internal)?
                .scripts
                .get(&(project, head.clone())));
            if script_due {
                self.4
                    .lock()
                    .map_err(|_| StoreError::Internal)?
                    .scripts
                    .insert(
                        (project, head.clone()),
                        Sample {
                            value: None,
                            running: true,
                        },
                    );
                let value = super::project_checks::validation_script(
                    &self.2.join(project.to_string()),
                    &head,
                );
                failed |= value.is_none();
                self.4
                    .lock()
                    .map_err(|_| StoreError::Internal)?
                    .scripts
                    .insert(
                        (project, head.clone()),
                        Sample {
                            value,
                            running: false,
                        },
                    );
            }
            let commits = {
                let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
                let db = db_lease
                    .read_transaction()
                    .map_err(|_| StoreError::Internal)?;
                let mut statement = db.prepare("SELECT oid,bool_and(waiting) FROM (
                    SELECT commit_oid AS oid,phase='local_changes' AND auto_submit_at_ms IS NOT NULL AS waiting
                    FROM project_local_targets WHERE project_id=$1 AND commit_oid IS NOT NULL
                    UNION ALL SELECT oid,false FROM project_sync_ready WHERE project_id=$1
                ) targets GROUP BY oid")?;
                statement
                    .query_map([project.to_string()], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?))
                    })?
                    .collect::<pg::Result<BTreeMap<_, _>>>()?
            };
            {
                let mut cache = self.4.lock().map_err(|_| StoreError::Internal)?;
                cache
                    .distances
                    .retain(|(id, _, commit), _| *id != project || commits.contains_key(commit));
                cache
                    .errors
                    .retain(|(id, _, commit), _| *id != project || commits.contains_key(commit));
            }
            for (commit, waiting) in commits {
                if commit == head {
                    continue;
                }
                let key = (project, head.clone(), commit.clone());
                if !due(self
                    .4
                    .lock()
                    .map_err(|_| StoreError::Internal)?
                    .distances
                    .get(&key))
                {
                    continue;
                }
                self.4
                    .lock()
                    .map_err(|_| StoreError::Internal)?
                    .distances
                    .insert(
                        key.clone(),
                        Sample {
                            value: None,
                            running: true,
                        },
                    );
                let repo = self.2.join(project.to_string());
                let result = super::project_sync::commit_distance_result(&repo, &commit, &head);
                // A desktop may advertise its private tip before pushing it.
                // Only a confirmed missing object can wait for the next target
                // or sync event; other failures keep the normal retry path.
                if result.is_err() && waiting && awaiting_transfer(&repo, &commit, &head) {
                    let mut cache = self.4.lock().map_err(|_| StoreError::Internal)?;
                    cache.errors.remove(&key);
                    cache.distances.remove(&key);
                    continue;
                }
                let mut cache = self.4.lock().map_err(|_| StoreError::Internal)?;
                let value = match result {
                    Ok(value) => {
                        cache.errors.remove(&key);
                        Some(value)
                    }
                    Err(error) => {
                        failed = true;
                        cache.errors.insert(key.clone(), error);
                        None
                    }
                };
                cache.distances.insert(
                    key,
                    Sample {
                        value,
                        running: false,
                    },
                );
            }
        }
        if failed {
            Err(StoreError::Invalid(
                "Git-Beobachtung fehlgeschlagen; automatischer Neuversuch folgt",
            ))
        } else {
            Ok(())
        }
    }
}

/// Small read-only Git operations: bounded runtime and output, no inherited Git
/// configuration, hooks, journal writes or database lease. Tempfiles avoid pipe
/// deadlocks if Git emits more than a pipe buffer before exiting.
pub(super) fn git_output(repo: &std::path::Path, args: &[&str]) -> Option<String> {
    git_output_result(repo, args).ok()
}

pub(super) fn git_output_result(
    repo: &std::path::Path,
    args: &[&str],
) -> std::result::Result<String, String> {
    bounded_git(repo, args, false)?.ok_or_else(|| "Git-Abfrage ohne Ergebnis".to_owned())
}

fn awaiting_transfer(repo: &std::path::Path, commit: &str, head: &str) -> bool {
    if !valid_git_oid(commit)
        || !valid_git_oid(head)
        || commit.len() != head.len()
        || !repo.join("HEAD").is_file()
        || repo.join("shallow").exists()
    {
        return false;
    }
    let verify = |oid: &str| {
        bounded_git(
            repo,
            &[
                "--no-replace-objects",
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{oid}^{{commit}}"),
            ],
            true,
        )
    };
    matches!(verify(commit), Ok(None)) && matches!(verify(head), Ok(Some(_)))
}

fn bounded_git(
    repo: &std::path::Path,
    args: &[&str],
    verify: bool,
) -> std::result::Result<Option<String>, String> {
    use std::{
        io::{Read, Seek, SeekFrom},
        process::Stdio,
    };
    let io_error = |error: std::io::Error| format!("Git: {error}");
    let started = Instant::now();
    let mut output = tempfile::tempfile().map_err(io_error)?;
    let mut errors = tempfile::tempfile().map_err(io_error)?;
    let mut command = super::project_sync::git_command(repo);
    let mut child = command
        .args(["-c", "core.hooksPath=/dev/null", "-c", "gc.auto=0"])
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::from(errors.try_clone().map_err(io_error)?))
        .stdout(Stdio::from(output.try_clone().map_err(io_error)?))
        .spawn()
        .map_err(io_error)?;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if started.elapsed() < Duration::from_secs(3) => {
                std::thread::sleep(Duration::from_millis(10))
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err("Git-Abfrage nach 3 Sekunden abgebrochen".to_owned());
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(io_error(error));
            }
        }
    };
    if crate::read_diagnostics::enabled() {
        eprintln!(
            "factory_read_work operation=git duration_us={} succeeded={}",
            started.elapsed().as_micros(),
            status.as_ref().is_ok_and(|s| s.success())
        );
    }
    let status = status?;
    if verify && status.code() == Some(1) {
        return Ok(None);
    }
    if !status.success() {
        errors.seek(SeekFrom::Start(0)).map_err(io_error)?;
        let mut text = String::new();
        errors
            .take(4096)
            .read_to_string(&mut text)
            .map_err(io_error)?;
        return Err(if text.trim().is_empty() {
            format!("Git-Abfrage: {status}")
        } else {
            text.trim().into()
        });
    }
    if output.metadata().map_err(io_error)?.len() > 64 * 1024 {
        return Err("Git-Ausgabe überschreitet 64 KiB".into());
    }
    output.seek(SeekFrom::Start(0)).map_err(io_error)?;
    let mut text = String::new();
    output.read_to_string(&mut text).map_err(io_error)?;
    Ok(Some(text))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/read_observations/support/stateless_read_observations_retry_on_events_but_reuse_immutable_results.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/read_observations/support/stateless_late_observation_cannot_cross_project_head_or_target_identity.rs"));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/read_observations/support/stateless_git_distance_errors_name_the_blocker.rs"
));
