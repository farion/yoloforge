//! One event-driven lane per project; external sources have a separate budget.
use super::*;
use factory_platform::{checkout::QuietPeriod, file_changes::FileChanges, sync_retry::Retry};
use std::{collections::BTreeMap, sync::Arc, time::Instant};
use tokio::sync::{watch, Notify, Semaphore};

#[cfg(test)]
#[path = "../tests/unit/project_sync_workers.rs"]
mod tests;

#[derive(Clone)]
struct Input {
    project: wire::Project,
    checkout: Option<wire::RunnerCheckout>,
    reconnect: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Lane {
    Cache,
    Checkout,
    Personal(String),
}

impl Input {
    fn repair_command(&self) -> Option<CommandId> {
        self.checkout.as_ref().and_then(|row| row.repair_command)
    }

    // Report timestamps, revisions and progress are feedback, not new work.
    fn changed_for(&self, next: &Self, lane: &Lane) -> bool {
        let (old, new) = (&self.project, &next.project);
        if self.reconnect != next.reconnect
            || self.repair_command() != next.repair_command()
            || old.branch != new.branch
            || old.state.head != new.state.head
        {
            return true;
        }
        let sources_changed = || {
            old.local != new.local
                || old.personal != new.personal
                || old.state.conflict != new.state.conflict
        };
        match lane {
            Lane::Personal(_) => old.authoritative != new.authoritative,
            Lane::Checkout => {
                sources_changed()
                    || self.checkout.as_ref().and_then(|row| row.request)
                        != next.checkout.as_ref().and_then(|row| row.request)
            }
            Lane::Cache => {
                sources_changed()
                    || old.id != new.id
                    || old.legacy != new.legacy
                    || old.initialize != new.initialize
                    || old.authoritative != new.authoritative
                    || old.state.observed != new.state.observed
                    || old.state.repairs != new.state.repairs
                    || old.state.replace != new.state.replace
            }
        }
    }
}

#[cfg(test)]
pub(crate) async fn maintain(
    client: &FactoryClient,
    args: &Args,
    reg: RegistrationId,
    journal: &Path,
    connection: watch::Receiver<Option<factory_protocol::Registration>>,
) {
    maintain_with_turns(client, args, reg, journal, connection, Default::default()).await;
}

pub(crate) async fn maintain_with_turns(
    client: &FactoryClient,
    args: &Args,
    reg: RegistrationId,
    journal: &Path,
    mut connection: watch::Receiver<Option<factory_protocol::Registration>>,
    turns_changed: crate::journal::chat_sync::CheckoutEvents,
) {
    let mut lanes = BTreeMap::<(ProjectId, Lane), watch::Sender<Input>>::new();
    let mut external_lanes = BTreeMap::<ProjectId, watch::Sender<wire::Project>>::new();
    let mut tasks = tokio::task::JoinSet::new();
    let permits = Arc::new(Semaphore::new(4));
    let external_permits = Arc::new(Semaphore::new(4));
    let mut retry = Retry::default();
    let mut reconnect = 0;
    let mut cursor = None;
    loop {
        let result = async {
            // Read the event cursor before the snapshot, including after a lost connection.
            let current = match cursor {
                Some(current) => current,
                None => client
                    .sync_event(None, Some((args.id, reg)))
                    .await
                    .map_err(sync_event_error)?,
            };
            let projects = client.sync_projects(args.id, reg).await?;
            let requests = client.runner_checkouts(args.id, reg).await?;
            let configured = args
                .workspace_root
                .as_deref()
                .context("Workspace root missing")?;
            fs::create_dir_all(configured)?;
            let root = fs::canonicalize(configured)?;
            lanes.retain(|(id, lane), _| {
                projects.iter().any(|p| {
                    p.id == *id
                        && match lane {
                            Lane::Personal(path) => p.personal.contains(path),
                            _ => true,
                        }
                })
            });
            external_lanes
                .retain(|id, _| projects.iter().any(|p| p.id == *id && p.external.is_some()));
            for project in projects {
                if project.external.is_some() {
                    if let Some(lane) = external_lanes.get(&project.id) {
                        lane.send_if_modified(|old| {
                            let changed =
                                old.external != project.external || old.branch != project.branch;
                            if changed {
                                *old = project.clone();
                            }
                            changed
                        });
                    } else {
                        let (tx, rx) = watch::channel(project.clone());
                        external_lanes.insert(project.id, tx);
                        tasks.spawn(external_worker(
                            client.clone(),
                            args.id,
                            reg,
                            root.clone(),
                            rx,
                            external_permits.clone(),
                        ));
                    }
                }
                let input = Input {
                    checkout: requests.iter().find(|c| c.project == project.id).cloned(),
                    project,
                    reconnect,
                };
                let targets = std::iter::once(Lane::Cache)
                    .chain(std::iter::once(Lane::Checkout))
                    .chain(input.project.personal.iter().cloned().map(Lane::Personal));
                for target in targets {
                    let key = (input.project.id, target.clone());
                    if let Some(lane) = lanes.get(&key) {
                        lane.send_if_modified(|old| {
                            if !old.changed_for(&input, &target) {
                                return false;
                            }
                            *old = input.clone();
                            true
                        });
                    } else {
                        let (tx, rx) = watch::channel(input.clone());
                        lanes.insert(key, tx);
                        let changed = if target == Lane::Checkout {
                            turns_changed.for_project(input.project.id)
                        } else {
                            Arc::new(Notify::new())
                        };
                        tasks.spawn(project_worker(
                            client.clone(),
                            args.clone(),
                            reg,
                            root.clone(),
                            journal.to_owned(),
                            rx,
                            permits.clone(),
                            target,
                            changed,
                        ));
                    }
                }
            }
            check_personal_path(client, args, reg).await;
            Ok::<_, anyhow::Error>(current)
        }
        .await;
        match result {
            Ok(current) => {
                cursor = Some(current);
            }
            Err(error) => {
                // Discovery/transport failures belong to the connection, not every project.
                eprintln!("Projekt-Sync-Verbindung: {error:#}; automatischer Neuversuch folgt");
                tokio::select! {
                    _=tokio::time::sleep(retry.next_delay())=>{},
                    changed=connection.changed()=>{
                        if changed.is_err() { break; }
                        if connection.borrow().is_some() { reconnect+=1; cursor=None; }
                    },
                }
                continue;
            }
        }
        tokio::select! {
            event=client.wait_sync_event(cursor.expect("snapshot cursor"),Some((args.id,reg)))=>{
                match event {
                    Ok(current)=>{cursor=Some(current);retry.reset();},
                    Err(error)=>{
                        eprintln!("Projekt-Sync-Ereignisse: {error}; Verbindung wird wiederhergestellt");
                        cursor=None;
                        tokio::select! {
                            _=tokio::time::sleep(retry.next_delay())=>{},
                            changed=connection.changed()=>{ if changed.is_err() { break; } },
                        }
                        reconnect+=1;
                    },
                }
            },
            changed=connection.changed()=>{
                if changed.is_err() { break; }
                if connection.borrow().is_some() { reconnect+=1; cursor=None; }
            },
            Some(result)=tasks.join_next(), if !tasks.is_empty()=>{
                if let Err(error)=result { eprintln!("Projekt-Sync-Task: {error}"); }
                lanes.retain(|_,lane|!lane.is_closed());
                external_lanes.retain(|_,lane|!lane.is_closed());
            },
        }
    }
}

async fn project_worker(
    client: FactoryClient,
    args: Args,
    reg: RegistrationId,
    root: PathBuf,
    journal: PathBuf,
    mut input: watch::Receiver<Input>,
    permits: Arc<Semaphore>,
    lane: Lane,
    changed: Arc<Notify>,
) {
    let mut watcher = None;
    let mut quiet = QuietPeriod::default();
    let mut retry = Retry::default();
    loop {
        let snapshot = input.borrow_and_update().clone();
        let id = snapshot.project.id;
        let result = factory_platform::sync_cli::scope(id, async {
            if watcher.is_none() {
                let wake = changed.clone();
                watcher = Some(FileChanges::new(move || wake.notify_one())?);
            }
            let paths = match &lane {
                Lane::Checkout => vec![crate::paths::main(&root, id)?],
                Lane::Personal(path) => vec![PathBuf::from(path)],
                Lane::Cache => {
                    let mut paths = snapshot
                        .project
                        .local
                        .iter()
                        .map(PathBuf::from)
                        .collect::<Vec<_>>();
                    if snapshot.project.legacy.is_some() {
                        if let Some(path) = tokio::task::block_in_place(|| {
                            legacy(
                                &root,
                                &snapshot.project,
                                args.id,
                                &journal,
                                client.base_url(),
                            )
                        })? {
                            paths.push(path);
                        }
                    }
                    paths
                }
            };
            let active = watcher.as_mut().expect("watcher created");
            if let Err(error) = active.update(paths).and_then(|()| active.check()) {
                watcher = None;
                return Err(error);
            }
            let _slot = permits.acquire().await?;
            if snapshot.repair_command().is_some() {
                return Ok(true);
            }
            let started = Instant::now();
            let result = match &lane {
                Lane::Cache => project(
                    &client,
                    args.id,
                    &root,
                    reg,
                    snapshot.project.clone(),
                    &journal,
                )
                .await
                .map(|()| true),
                Lane::Checkout => {
                    checkout(&client, &args, reg, &root, &snapshot, &mut quiet, &journal).await
                }
                Lane::Personal(path) => {
                    if let Some(head) = snapshot
                        .project
                        .state
                        .head
                        .as_ref()
                        .filter(|_| snapshot.project.authoritative)
                    {
                        tokio::task::block_in_place(|| {
                            update_personal_tracking(
                                path,
                                &repo(&root, id)?,
                                &snapshot.project.branch,
                                head,
                            )
                        })?;
                    }
                    Ok(true)
                }
            };
            eprintln!("Sync {id} {lane:?}: {} ms", started.elapsed().as_millis());
            result
        })
        .await;
        let deadline = match result {
            Ok(true) => {
                retry.reset();
                quiet.wake_at().filter(|due| *due > Instant::now())
            }
            Ok(false) => Some(Instant::now() + retry.next_delay()),
            Err(error) => {
                eprintln!("Projekt-Sync {id}: {error:#}; automatischer Neuversuch folgt");
                if watcher.is_none() {
                    if lane == Lane::Checkout {
                        if let Ok(path) = crate::paths::main(&root, id) {
                            let report = wire::TargetReport {
                                name: args.name.clone(),
                                path: path.to_string_lossy().into(),
                                commit: None,
                                phase: wire::TargetPhase::Unavailable,
                                auto_submit_at_ms: None,
                            };
                            if let Err(report_error) = client
                                .runner_checkout_failure(
                                    args.id,
                                    reg,
                                    id,
                                    report,
                                    format!("{error:#}"),
                                )
                                .await
                            {
                                eprintln!("Checkout-Status {id}: {report_error}; automatischer Neuversuch folgt");
                            }
                        }
                    } else if lane == Lane::Cache {
                        if let Err(report_error) = report_failure(
                            &client,
                            args.id,
                            reg,
                            id,
                            snapshot.project.state.head.clone(),
                            &error,
                        )
                        .await
                        {
                            eprintln!(
                                "Cache-Status {id}: {report_error}; automatischer Neuversuch folgt"
                            );
                        }
                    }
                }
                Some(Instant::now() + retry.next_delay())
            }
        };
        tokio::select! {
            update=input.changed()=>{if update.is_err(){return;}},
            _=changed.notified()=>{},
            _=async {
                if let Some(due)=deadline {tokio::time::sleep_until(due.into()).await;}
                else {std::future::pending::<()>().await;}
            }=>{},
        }
    }
}

async fn checkout(
    client: &FactoryClient,
    args: &Args,
    reg: RegistrationId,
    root: &Path,
    input: &Input,
    quiet: &mut QuietPeriod,
    journal: &Path,
) -> Result<bool> {
    let id = input.project.id;
    let previous = input.checkout.as_ref();
    let path = crate::paths::main(root, id)?;
    if !path.try_exists()? {
        if let Some(previous) = previous {
            let mut report = previous.report.clone();
            report.phase = wire::TargetPhase::Unavailable;
            report.auto_submit_at_ms = None;
            client.runner_checkout_failure(args.id,reg,id,report,
                "Runner-Projekt-Checkout fehlt; wartet auf Wiederherstellung des Projektordners.".into()).await?;
            return Ok(false);
        }
        return Ok(true);
    }
    let path = path.to_str().context("Runner checkout path is not UTF-8")?;
    let request = previous.and_then(|c| c.request);
    let state = wire::CheckoutState {
        head: input.project.state.head.clone(),
        branch: input.project.branch.clone(),
        conflicted: !input.project.state.conflict.is_empty(),
    };
    let can_complete = state.head.is_some() && !state.conflicted;
    let mut report = wire::TargetReport {
        name: args.name.clone(),
        path: path.into(),
        commit: None,
        phase: wire::TargetPhase::Waiting,
        auto_submit_at_ms: None,
    };
    let turns = std::sync::Mutex::new(crate::journal::chat_sync::CheckoutTurns::default());
    let mut local_sources = input
        .project
        .local
        .iter()
        .chain(&input.project.personal)
        .cloned()
        .collect::<Vec<_>>();
    local_sources.push(repo(root, id)?.to_string_lossy().into_owned());
    let result=async {
        let parent=Path::new(path).parent().context("Runner main parent missing")?;
        ensure!(Path::new(path).canonicalize()?==Path::new(path) && parent.canonicalize()?==parent,
            "Runner-Projekt-Checkout wurde durch einen Link ersetzt; ursprünglichen Projektordner wiederherstellen");
        client.synchronize_checkout_guarded(id,path,false,state,wire::QuietOwner::Runner(args.id,reg),
            &mut report,quiet,&local_sources,|lock|tokio::task::block_in_place(||{
                let observed=crate::journal::chat_sync::checkout_turns(journal,path,lock,request.is_some())?;
                let force=request.is_some() || !observed.completed.is_empty();
                let active=observed.active;
                *turns.lock().unwrap()=observed;
                Ok((!active).then_some(force))
            }), |_|{}).await
    }.await;
    match result {
        Ok(true) => {
            let turns = turns.into_inner().unwrap();
            if !turns.active && !turns.completed.is_empty() {
                let scope = format!("{id}/runner/{}", args.id);
                let submitted = tokio::task::block_in_place(|| {
                    factory_platform::checkout::submitted(path, &scope)
                })?;
                let submitted_snapshot = report.phase == wire::TargetPhase::Current
                    || submitted.is_some() && submitted == report.commit;
                if submitted_snapshot {
                    let oid = report
                        .commit
                        .clone()
                        .context("Chat-Sync hat keinen eingereichten Commit")?;
                    for (oid, commands) in tokio::task::block_in_place(|| {
                        crate::journal::chat_sync::pin_submissions(journal, &turns.completed, &oid)
                    })? {
                        client
                            .report_chat_checkout(
                                args.id,
                                reg,
                                id,
                                &factory_protocol::directs::ChatCheckoutReport {
                                    commands: commands.clone(),
                                    oid: Some(oid),
                                    error: None,
                                },
                            )
                            .await?;
                        tokio::task::block_in_place(|| {
                            crate::journal::chat_sync::settle_checkout_turns(journal, &commands)
                        })?;
                    }
                }
            }
            client
                .checkout_report(id, wire::QuietOwner::Runner(args.id, reg), &report)
                .await?;
            if let Some(request) = request.filter(|_| {
                can_complete && !(turns.active && report.phase == wire::TargetPhase::LocalChanges)
            }) {
                client
                    .finish_runner_checkout(args.id, reg, id, request)
                    .await?;
            }
            Ok(true)
        }
        Ok(false) => {
            report_busy_checkout(client, args.id, reg, id, report).await?;
            Ok(false)
        }
        Err(error) => {
            let turns = turns.into_inner().unwrap();
            if !turns.completed.is_empty() {
                let _ = client
                    .report_chat_checkout(
                        args.id,
                        reg,
                        id,
                        &factory_protocol::directs::ChatCheckoutReport {
                            commands: turns.completed,
                            oid: None,
                            error: Some(format!("{error:#}")),
                        },
                    )
                    .await;
            }
            report.phase = if error
                .downcast_ref::<factory_protocol::client::ClientError>()
                .is_some_and(|e| e.transient())
            {
                wire::TargetPhase::Waiting
            } else {
                wire::TargetPhase::Unavailable
            };
            report.auto_submit_at_ms = None;
            if error.is::<factory_platform::checkout_recovery::RepairRequired>() {
                client
                    .request_checkout_repair(args.id, reg, id, report, format!("{error:#}"))
                    .await?;
            } else {
                client
                    .runner_checkout_failure(args.id, reg, id, report, format!("{error:#}"))
                    .await?;
            }
            Err(error)
        }
    }
}

async fn external_worker(
    client: FactoryClient,
    runner: RunnerId,
    reg: RegistrationId,
    root: PathBuf,
    mut input: watch::Receiver<wire::Project>,
    permits: Arc<Semaphore>,
) {
    let mut retry = Retry::default();
    loop {
        let project = input.borrow_and_update().clone();
        let result = async {
            let _slot = permits.acquire().await?;
            super::step_external(&client, runner, reg, &root, project).await
        }
        .await;
        let delay = match result {
            Ok(()) => {
                retry.reset();
                None
            }
            Err(error) => {
                eprintln!("Externe Git-Quelle: {error:#}; automatischer Neuversuch folgt");
                Some(retry.next_delay())
            }
        };
        tokio::select! {
            update=input.changed()=>{if update.is_err(){return;}},
            _=async {if let Some(delay)=delay {tokio::time::sleep(delay).await;} else {std::future::pending::<()>().await;}}=>{},
        }
    }
}
