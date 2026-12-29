//! One event-driven lane per project; external sources have a separate budget.
use super::*;
use factory_platform::{checkout::QuietPeriod, file_changes::FileChanges, sync_retry::Retry};
use std::{collections::BTreeMap, sync::Arc, time::Instant};
use tokio::sync::{watch, Notify, Semaphore};

#[cfg(test)]
#[path = "../tests/unit/project_sync_workers.rs"]
mod tests;

#[derive(Clone)]
struct Input { project: wire::Project, checkout: Option<wire::RunnerCheckout>, reconnect: u64 }

#[derive(Clone,Debug,PartialEq,Eq,PartialOrd,Ord)]
enum Lane { Cache, Checkout, Personal(String) }

fn identity(input: &Input, lane: &Lane) -> serde_json::Value {
    let p = &input.project;
    match lane {
        Lane::Cache=>serde_json::json!([p.id,p.branch,p.local,p.legacy,p.initialize,p.authoritative,
            p.state.head,p.state.conflict,p.state.observed,p.state.repairs,p.state.replace,
            input.checkout.as_ref().and_then(|c|c.repair_command),input.reconnect]),
        Lane::Checkout=>serde_json::json!([p.state.head,p.branch,p.state.conflict,
            input.checkout.as_ref().and_then(|c|c.request),
            input.checkout.as_ref().and_then(|c|c.repair_command),input.reconnect]),
        Lane::Personal(_)=>serde_json::json!([p.state.head,p.branch,p.authoritative,
            input.checkout.as_ref().and_then(|c|c.repair_command),input.reconnect]),
    }
}

pub(crate) async fn maintain(client: &FactoryClient, args: &Args, reg: RegistrationId, journal: &Path,
    mut connection: watch::Receiver<Option<factory_protocol::Registration>>) {
    let mut lanes = BTreeMap::<(ProjectId,Lane), watch::Sender<Input>>::new();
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
                Some(current)=>current,
                None=>client.sync_event(None, Some((args.id,reg))).await.map_err(sync_event_error)?,
            };
            let projects = client.sync_projects(args.id, reg).await?;
            let requests = client.runner_checkouts(args.id, reg).await?;
            let configured = args.workspace_root.as_deref().context("Workspace root missing")?;
            fs::create_dir_all(configured)?;
            let root = fs::canonicalize(configured)?;
            lanes.retain(|(id,lane), _| projects.iter().any(|p|p.id==*id
                && match lane {Lane::Personal(path)=>p.personal.contains(path),_=>true}));
            external_lanes.retain(|id, _| projects.iter().any(|p|p.id==*id && p.external.is_some()));
            for project in projects {
                if project.external.is_some() {
                    if let Some(lane) = external_lanes.get(&project.id) {
                        lane.send_if_modified(|old| {
                            let changed = old.external!=project.external || old.branch!=project.branch
                                || old.state.observed.get("external")!=project.state.observed.get("external");
                            if changed { *old=project.clone(); }
                            changed
                        });
                    } else {
                        let (tx, rx) = watch::channel(project.clone());
                        external_lanes.insert(project.id, tx);
                        tasks.spawn(external_worker(client.clone(),args.id,reg,root.clone(),rx,external_permits.clone()));
                    }
                }
                let input = Input { checkout:requests.iter().find(|c|c.project==project.id).cloned(),project,reconnect };
                let targets=std::iter::once(Lane::Cache).chain(std::iter::once(Lane::Checkout))
                    .chain(input.project.personal.iter().cloned().map(Lane::Personal));
                for target in targets {
                    let key=(input.project.id,target.clone());
                    if let Some(lane) = lanes.get(&key) {
                        lane.send_if_modified(|old| {
                            if identity(old,&target)==identity(&input,&target) { false } else { *old=input.clone(); true }
                        });
                    } else {
                        let (tx, rx) = watch::channel(input.clone());
                        lanes.insert(key, tx);
                        tasks.spawn(project_worker(client.clone(),args.clone(),reg,root.clone(),journal.to_owned(),rx,permits.clone(),target));
                    }
                }
            }
            check_personal_path(client,args,reg).await;
            Ok::<_,anyhow::Error>(current)
        }.await;
        match result {
            Ok(current) => { cursor=Some(current); },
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
            },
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

async fn project_worker(client: FactoryClient, args: Args, reg: RegistrationId, root: PathBuf,
    journal: PathBuf, mut input: watch::Receiver<Input>, permits: Arc<Semaphore>, lane: Lane) {
    let changed = Arc::new(Notify::new());
    let mut watcher = None;
    let mut quiet = QuietPeriod::default();
    let mut retry = Retry::default();
    loop {
        let snapshot = input.borrow_and_update().clone();
        let id = snapshot.project.id;
        let result = async {
            if watcher.is_none() {
                let wake=changed.clone();
                watcher=Some(FileChanges::new(move ||wake.notify_one())?);
            }
            let paths=match &lane {
                Lane::Checkout=>vec![root.join(".project-main").join(id.to_string())],
                Lane::Personal(path)=>vec![PathBuf::from(path)],
                Lane::Cache=>{
                    let mut paths=snapshot.project.local.iter().map(PathBuf::from).collect::<Vec<_>>();
                    if snapshot.project.legacy.is_some() {
                        if let Some(path)=tokio::task::block_in_place(||legacy(&root,&snapshot.project,args.id,&journal,client.base_url()))? {
                            paths.push(path);
                        }
                    }
                    paths
                },
            };
            let active=watcher.as_mut().expect("watcher created");
            if let Err(error)=active.update(paths).and_then(|()|active.check()) {
                watcher=None;
                return Err(error);
            }
            let _slot=permits.acquire().await?;
            if snapshot.checkout.as_ref().is_some_and(|row|row.repair_command.is_some()) {return Ok(true);}
            let started=Instant::now();
            let result=match &lane {
                Lane::Cache=>project(&client,args.id,&root,reg,snapshot.project.clone(),&journal).await.map(|()|true),
                Lane::Checkout=>checkout(&client,&args,reg,&root,&snapshot,&mut quiet).await,
                Lane::Personal(path)=>{
                    if let Some(head)=snapshot.project.state.head.as_ref().filter(|_|snapshot.project.authoritative) {
                        tokio::task::block_in_place(||update_personal_tracking(path,&repo(&root,id),&snapshot.project.branch,head))?;
                    }
                    Ok(true)
                },
            };
            eprintln!("Sync {id} {lane:?}: {} ms",started.elapsed().as_millis());
            result
        }.await;
        let deadline=match result {
            Ok(true)=>{
                retry.reset();
                quiet.wake_at().filter(|due|*due>Instant::now())
            },
            Ok(false)=>Some(Instant::now()+retry.next_delay()),
            Err(error)=>{
                eprintln!("Projekt-Sync {id}: {error:#}; automatischer Neuversuch folgt");
                if watcher.is_none() {
                    if lane==Lane::Checkout {
                        let report=wire::TargetReport {name:args.name.clone(),
                            path:root.join(".project-main").join(id.to_string()).to_string_lossy().into(),
                            commit:None,phase:wire::TargetPhase::Unavailable,auto_submit_at_ms:None};
                        if let Err(report_error)=client.runner_checkout_failure(args.id,reg,id,report,format!("{error:#}")).await {
                            eprintln!("Checkout-Status {id}: {report_error}; automatischer Neuversuch folgt");
                        }
                    } else if lane==Lane::Cache {
                        if let Err(report_error)=report_failure(&client,args.id,reg,id,snapshot.project.state.head.clone(),&error).await {
                            eprintln!("Cache-Status {id}: {report_error}; automatischer Neuversuch folgt");
                        }
                    }
                }
                Some(Instant::now()+retry.next_delay())
            },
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

async fn checkout(client: &FactoryClient, args: &Args, reg: RegistrationId, root: &Path,
    input: &Input, quiet: &mut QuietPeriod) -> Result<bool> {
    let id=input.project.id;
    let previous=input.checkout.as_ref();
    if previous.is_some_and(|c|c.repair_command.is_some()) { return Ok(true); }
    let path=root.join(".project-main").join(id.to_string());
    if !path.try_exists()? {
        if let Some(previous)=previous {
            let mut report=previous.report.clone();
            report.phase=wire::TargetPhase::Unavailable;
            report.auto_submit_at_ms=None;
            client.runner_checkout_failure(args.id,reg,id,report,
                "Runner-Projekt-Checkout fehlt; wartet auf Wiederherstellung des Projektordners.".into()).await?;
            return Ok(false);
        }
        return Ok(true);
    }
    let path=path.to_str().context("Runner checkout path is not UTF-8")?;
    let request=previous.and_then(|c|c.request);
    let state=wire::CheckoutState {head:input.project.state.head.clone(),branch:input.project.branch.clone(),
        conflicted:!input.project.state.conflict.is_empty()};
    let can_complete=state.head.is_some() && !state.conflicted;
    let mut report=wire::TargetReport {name:args.name.clone(),path:path.into(),commit:None,
        phase:wire::TargetPhase::Waiting,auto_submit_at_ms:None};
    let result=async {
        let parent=Path::new(path).parent().context("Runner main parent missing")?;
        ensure!(Path::new(path).canonicalize()?==Path::new(path) && parent.canonicalize()?==parent,
            "Runner-Projekt-Checkout wurde durch einen Link ersetzt; ursprünglichen Projektordner wiederherstellen");
        client.synchronize_checkout(id,path,false,state,wire::QuietOwner::Runner(args.id,reg),
            &mut report,quiet,request.is_some(), |_|{}).await
    }.await;
    match result {
        Ok(true)=>{
            client.checkout_report(id,wire::QuietOwner::Runner(args.id,reg),&report).await?;
            if let Some(request)=request.filter(|_|can_complete) {
                client.finish_runner_checkout(args.id,reg,id,request).await?;
            }
            Ok(true)
        },
        Ok(false)=>{report_busy_checkout(client,args.id,reg,id,report).await?; Ok(false)},
        Err(error)=>{
            report.phase=if error.downcast_ref::<factory_protocol::client::ClientError>().is_some_and(|e|e.transient()) {
                wire::TargetPhase::Waiting
            } else {wire::TargetPhase::Unavailable};
            report.auto_submit_at_ms=None;
            if error.is::<factory_platform::checkout_recovery::RepairRequired>() {
                client.request_checkout_repair(args.id,reg,id,report,format!("{error:#}")).await?;
            } else {
                client.runner_checkout_failure(args.id,reg,id,report,format!("{error:#}")).await?;
            }
            Err(error)
        },
    }
}

async fn external_worker(client: FactoryClient, runner: RunnerId, reg: RegistrationId, root: PathBuf,
    mut input: watch::Receiver<wire::Project>, permits: Arc<Semaphore>) {
    let mut retry=Retry::default();
    loop {
        let project=input.borrow_and_update().clone();
        let result=async {
            let _slot=permits.acquire().await?;
            super::step_external(&client,runner,reg,&root,project).await
        }.await;
        let delay=match result {
            // External servers cannot deliver local filesystem events. Probe
            // only this source, independently of internal checkout work.
            Ok(())=>{retry.reset();Some(std::time::Duration::from_secs(60))},
            Err(error)=>{eprintln!("Externe Git-Quelle: {error:#}; automatischer Neuversuch folgt");Some(retry.next_delay())},
        };
        tokio::select! {
            update=input.changed()=>{if update.is_err(){return;}},
            _=async {if let Some(delay)=delay {tokio::time::sleep(delay).await;} else {std::future::pending::<()>().await;}}=>{},
        }
    }
}
