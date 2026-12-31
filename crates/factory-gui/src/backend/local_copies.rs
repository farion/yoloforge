use super::*;

pub(super) struct LocalSync {
    _task: AbortTask,
    settings: tokio::sync::watch::Sender<Vec<crate::persistence::LocalCopy>>,
}

#[derive(Default)]
pub(super) struct SyncWake {
    pub(super) immediate: std::sync::Mutex<std::collections::BTreeSet<ProjectId>>,
    incoming: std::sync::Mutex<std::collections::BTreeSet<ProjectId>>,
    lanes: std::sync::Mutex<
        std::collections::BTreeMap<(ProjectId, String), std::sync::Arc<tokio::sync::Notify>>,
    >,
}

impl SyncWake {
    // Both Git writes and the Factory's receipt of this worker's own status
    // can signal the lane. Coalesce them until the existing retry deadline.
    // A user-requested takeover must still be dispatched immediately.
    pub(super) async fn wait_for_copy(
        &self,
        project: ProjectId,
        changed: &tokio::sync::Notify,
        retry_at: Option<std::time::Instant>,
    ) -> bool {
        let Some(due) = retry_at else {
            changed.notified().await;
            return true;
        };
        let mut dirty = false;
        loop {
            if self.immediate.lock().unwrap().contains(&project)
                || self.incoming.lock().unwrap().contains(&project)
            {
                return true;
            }
            if std::time::Instant::now() >= due {
                return dirty;
            }
            tokio::select! {
                _=tokio::time::sleep_until(due.into())=>return dirty,
                _=changed.notified()=>dirty=true,
            }
        }
    }

    pub(super) fn notify_one(&self) {
        for wake in self.lanes.lock().unwrap().values() {
            wake.notify_one();
        }
    }

    pub(super) fn factory_changed(&self, project: ProjectId) {
        if self
            .lanes
            .lock()
            .unwrap()
            .keys()
            .any(|(id, _)| *id == project)
        {
            self.incoming.lock().unwrap().insert(project);
            self.project(project);
        }
    }

    pub(super) fn project(&self, project: ProjectId) {
        for ((id, _), wake) in self.lanes.lock().unwrap().iter() {
            if *id == project {
                wake.notify_one();
            }
        }
    }

    pub(super) fn register(
        &self,
        project: ProjectId,
        path: String,
    ) -> std::sync::Arc<tokio::sync::Notify> {
        let wake = std::sync::Arc::new(tokio::sync::Notify::new());
        self.lanes
            .lock()
            .unwrap()
            .insert((project, path), wake.clone());
        wake
    }
}

impl Backend {
    pub(crate) fn configure_local_copies(
        &mut self,
        server: &str,
        settings: &[crate::persistence::LocalCopy],
    ) {
        let copies = settings
            .iter()
            .filter(|c| c.server.trim_end_matches('/') == server.trim_end_matches('/'))
            .cloned()
            .collect::<Vec<_>>();
        let mut shared = self.shared.borrow_mut();
        if shared.local_copies == copies && shared.local_sync.is_some() {
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        #[cfg(test)]
        if self.manual_snapshots {
            return;
        }
        let online = shared.reads.online.subscribe();
        for removed in shared
            .local_copies
            .iter()
            .filter(|old| !copies.iter().any(|c| c.project == old.project))
        {
            let client = client.clone();
            let project = removed.project;
            let mut ready = online.clone();
            self.runtime.spawn(async move {
                if ready.wait_for(|v| *v).await.is_ok() {
                    let _ = perform_request(
                        &client,
                        "DELETE",
                        &format!("/v1/projects/{project}/local-targets"),
                        &Value::Null,
                    )
                    .await;
                }
            });
        }
        shared
            .reads
            .cached
            .lock()
            .unwrap()
            .local_targets
            .retain(|project, report| {
                copies
                    .iter()
                    .any(|copy| copy.project == *project && copy.path == report.path)
            });
        shared.local_copies = copies.clone();
        if let Some(worker) = shared.local_sync.as_ref() {
            worker.settings.send_replace(copies);
            return;
        }
        let mut sender = self.sender();
        sender.local_readers = Some(shared.reads.clone());
        let desktop = self.desktop_id;
        let changed = shared.reads.sync.clone();
        let (settings, mut configuration) = tokio::sync::watch::channel(copies);
        let task=AbortTask(self.runtime.spawn(async move {
            let name=std::env::var("COMPUTERNAME").or_else(|_|std::env::var("HOSTNAME"))
                .unwrap_or_else(|_|"Desktop".into()).chars().take(80).collect::<String>();
            let permits=std::sync::Arc::new(tokio::sync::Semaphore::new(4));
            let mut workers=tokio::task::JoinSet::new();
            let cli_client = client.clone();
            let cli_configuration = configuration.clone();
            let cli_name = name.clone();
            let _cli = AbortTask(tokio::spawn(async move {
                cli_client.forward_sync_cli(None, &cli_name, |project| {
                    cli_configuration.borrow().iter().any(|copy| copy.project == project)
                }).await
            }));
            let mut active=std::collections::BTreeMap::<(ProjectId,String),
                (crate::persistence::LocalCopy,tokio::task::AbortHandle)>::new();
            loop {
                let copies=configuration.borrow_and_update().clone();
                active.retain(|key,(copy,task)| {
                    if !task.is_finished() && copies.contains(copy) {return true;}
                    task.abort();
                    changed.lanes.lock().unwrap().remove(key);
                    false
                });
                for copy in copies {
                    let key=(copy.project,copy.path.clone());
                    if active.contains_key(&key) {continue;}
                    let wake=changed.register(copy.project,copy.path.clone());
                    let task=workers.spawn(copy_worker(client.clone(),copy.clone(),sender.clone(),desktop,name.clone(),
                        changed.clone(),wake,permits.clone(),online.clone()));
                    active.insert(key,(copy,task));
                }
                tokio::select! {
                    update=configuration.changed()=>{if update.is_err(){break;}},
                    Some(result)=workers.join_next(), if !workers.is_empty()=>{
                        if let Err(error)=result {
                            if !error.is_cancelled() {eprintln!("Local checkout worker: {error}; restarting");}
                        }
                    },
                }
            }
        }));
        shared.local_sync = Some(LocalSync {
            _task: task,
            settings,
        });
    }

    pub(crate) fn take_over_local(
        &self,
        project: ProjectId,
        path: String,
        desktop: RequestId,
    ) -> tokio::task::JoinHandle<()> {
        let sender = self.sender();
        let wake = self.shared.borrow().reads.sync.clone();
        // Persist independently of the worker: it may be waiting for presence,
        // busy with a transfer, or torn down immediately after the click.
        self.runtime.spawn_blocking(move || {
            let _project = factory_platform::sync_cli::ProjectScope::new(project);
            let scope = format!("{project}/{desktop}");
            if let Err(error) = crate::personal_checkout::QuietPeriod::request_now(&path, &scope) {
                sender.send(Event::LocalSyncFailure(project, error.to_string()));
                return;
            }
            wake.immediate.lock().unwrap().insert(project);
            wake.project(project);
        })
    }
}

// Receipt delivery may cross the deadline. The report tells us whether an
// automatic submission is still scheduled, even if its timer is already due.
pub(super) fn submission_wake(
    report: &project_sync::TargetReport,
    quiet: &crate::personal_checkout::QuietPeriod,
) -> Option<std::time::Instant> {
    report.auto_submit_at_ms.and_then(|_| quiet.wake_at())
}

pub(super) async fn copy_worker(
    client: FactoryClient,
    copy: crate::persistence::LocalCopy,
    sender: Sender,
    desktop: Option<RequestId>,
    name: String,
    sync: std::sync::Arc<SyncWake>,
    changed: std::sync::Arc<tokio::sync::Notify>,
    permits: std::sync::Arc<tokio::sync::Semaphore>,
    mut online: tokio::sync::watch::Receiver<bool>,
) {
    let mut watcher = None;
    let mut quiet = crate::personal_checkout::QuietPeriod::default();
    let mut retry = factory_platform::sync_retry::Retry::default();
    let mut pending_report: Option<project_sync::LocalTargetReport> = None;
    let mut sync_required = true;
    let mut force = false;
    let mut unavailable = false;
    loop {
        if online.wait_for(|ready| *ready).await.is_err() {
            return;
        }
        // The upcoming checkout observation covers changes queued while
        // offline. Leave notifications during the observation for the next pass.
        tokio::select! {
            biased;
            _=changed.notified()=>sync_required=true,
            _=std::future::ready(())=>{},
        }
        if sync.incoming.lock().unwrap().remove(&copy.project) {
            retry.reset();
            sync_required = true;
        }
        force |= sync.immediate.lock().unwrap().remove(&copy.project);
        let mut report = project_sync::TargetReport {
            auto_submit_at_ms: None,
            name: name.clone(),
            path: copy.path.clone(),
            commit: None,
            phase: if unavailable {
                project_sync::TargetPhase::Unavailable
            } else {
                project_sync::TargetPhase::Waiting
            },
        };
        let attempt = async {
            if watcher.is_none() {
                let wake = changed.clone();
                watcher = Some(factory_platform::file_changes::FileChanges::new(
                    move || wake.notify_one(),
                )?);
            }
            let active = watcher.as_mut().expect("watcher created");
            if let Err(error) = active
                .update(vec![PathBuf::from(&copy.path)])
                .and_then(|()| active.check())
            {
                watcher = None;
                return Err(error);
            }
            let wait =
                factory_platform::sync_retry::Step::new(copy.project, "wait for transfer slot");
            let _slot = permits.acquire().await?;
            drop(wait);
            // Retry telemetry without replaying successful Git work.
            if let Some(saved) = pending_report.as_ref() {
                let fresh = std::mem::replace(&mut report, saved.report.clone());
                client
                    .management_request(
                        "PUT",
                        &format!("/v1/projects/{}/local-targets", copy.project),
                        &serde_json::json!(saved),
                    )
                    .await?;
                pending_report = None;
                if !sync_required
                    && !force
                    && !quiet
                        .wake_at()
                        .is_some_and(|at| at <= std::time::Instant::now())
                {
                    return Ok(true);
                }
                report = fresh;
            }
            sync_required = true;
            let started = std::time::Instant::now();
            let complete = sync_local_copy(
                &client,
                &copy,
                &mut report,
                &sender,
                desktop,
                &mut quiet,
                force,
            )
            .await?;
            eprintln!(
                "Sync {}/{}: {} ms",
                copy.project,
                copy.path,
                started.elapsed().as_millis()
            );
            if complete {
                // The checkout has finished even if its receipt needs retries.
                unavailable = false;
                force = false;
                sync_required = false;
                pending_report = Some(project_sync::LocalTargetReport {
                    report: report.clone(),
                    error: None,
                });
                let _step =
                    factory_platform::sync_retry::Step::new(copy.project, "confirm local checkout");
                client
                    .management_request(
                        "PUT",
                        &format!("/v1/projects/{}/local-targets", copy.project),
                        &serde_json::json!(pending_report.as_ref().expect("report saved")),
                    )
                    .await?;
                pending_report = None;
            }
            Ok(complete)
        };
        let result: anyhow::Result<bool> = tokio::select! {
            biased;
            status = online.changed() => {
                if status.is_err() { return; }
                sync_required = true;
                continue;
            }
            result = attempt => result,
        };
        let failed = result.is_err();
        let mut publish = true;
        let deadline = match result {
            Ok(true) => {
                force = false;
                retry.reset();
                submission_wake(&report, &quiet)
            }
            Ok(false) => {
                // A busy checkout produced no new observation.
                publish = false;
                Some(std::time::Instant::now() + retry.next_delay())
            }
            Err(error) => {
                let transient = error
                    .downcast_ref::<ClientError>()
                    .is_some_and(|e| e.transient());
                if !transient {
                    eprintln!("Local checkout {}/{}: {error:#}", copy.project, copy.path);
                    sender.send(Event::LocalSyncFailure(copy.project, error.to_string()));
                }
                if unavailable && transient {
                    // A transport interruption cannot resolve the checkout error.
                    publish = false;
                } else if pending_report.is_none() {
                    unavailable = !transient;
                    report.phase = if transient {
                        project_sync::TargetPhase::Waiting
                    } else {
                        project_sync::TargetPhase::Unavailable
                    };
                    report.auto_submit_at_ms = None;
                    let error = (report.phase == project_sync::TargetPhase::Unavailable)
                        .then(|| format!("{error:#}"));
                    let failed_report = project_sync::LocalTargetReport {
                        report: report.clone(),
                        error,
                    };
                    if client
                        .management_request(
                            "PUT",
                            &format!("/v1/projects/{}/local-targets", copy.project),
                            &serde_json::json!(&failed_report),
                        )
                        .await
                        .is_err()
                    {
                        pending_report = Some(failed_report);
                    }
                }
                Some(std::time::Instant::now() + retry.next_delay())
            }
        };
        if publish {
            sender.send(Event::LocalTarget(copy.project, report));
        }
        tokio::select! {
            status=online.changed()=>{if status.is_err(){return;} sync_required=true;},
            dirty=sync.wait_for_copy(copy.project,&changed,if failed {deadline} else {None})=>{sync_required|=dirty;},
            _=async {
                if let Some(due)=deadline {tokio::time::sleep_until(due.into()).await;}
                else {std::future::pending::<()>().await;}
            }, if !failed=>{},
        }
    }
}
