use super::*;

impl Backend {
    pub(crate) fn configure_local_copies(&mut self, server: &str, settings: &[crate::persistence::LocalCopy]) {
        let copies=settings.iter().filter(|c|c.server.trim_end_matches('/')==server.trim_end_matches('/')).cloned().collect::<Vec<_>>();
        let mut shared = self.shared.borrow_mut();
        if shared.local_copies==copies && shared.local_sync.is_some() {return;}
        let Some(client)=self.client.clone() else {return;};
        #[cfg(test)]
        if self.manual_snapshots {return;}
        shared.local_sync=None;
        for removed in shared.local_copies.iter().filter(|old|!copies.iter().any(|c|c.project==old.project)) {
            let client=client.clone();let project=removed.project;
            self.runtime.spawn(async move {let _=perform_request(&client,"DELETE",&format!("/v1/projects/{project}/local-targets"),&Value::Null).await;});
        }
        shared.local_copies=copies.clone();
        let mut sender=self.sender();
        sender.local_readers = Some(shared.reads.subscribers.clone());
        let desktop=self.desktop_id;
        let changed=self.local_sync_wakeup.clone();
        let immediate=self.local_sync_immediate.clone();
        shared.local_sync=Some(AbortTask(self.runtime.spawn(async move {
            let name=std::env::var("COMPUTERNAME").or_else(|_|std::env::var("HOSTNAME"))
                .unwrap_or_else(|_|"Desktop".into()).chars().take(80).collect::<String>();
            loop {
            let result: anyhow::Result<()> = async {
                let wake=changed.clone();
                let mut watcher=factory_platform::file_changes::FileChanges::new(move ||wake.notify_one())?;
                let mut quiet = std::collections::BTreeMap::new();
                let mut retries = std::collections::BTreeMap::<ProjectId,std::time::Instant>::new();
                loop {
                    let mut next = None;
                    watcher.update(copies.iter().map(|copy|PathBuf::from(&copy.path)).collect())?;
                    watcher.check()?;
                    for copy in &copies {
                        if let Some(due)=retries.get(&copy.project).copied().filter(|due|*due>std::time::Instant::now()) {
                            next=Some(next.map_or(due,|old:std::time::Instant|old.min(due)));
                            continue;
                        }
                        retries.remove(&copy.project);
                        let mut report=project_sync::TargetReport {auto_submit_at_ms:None,name:name.clone(),path:copy.path.clone(),
                            commit:None,phase:project_sync::TargetPhase::Waiting};
                        let force = immediate.lock().unwrap().remove(&copy.project);
                        let gate = quiet.entry(copy.project).or_insert_with(crate::personal_checkout::QuietPeriod::default);
                        let result=sync_local_copy(&client,copy,&mut report,&sender,desktop,gate,force).await;
                        if matches!(result,Ok(false)) {
                            if force { immediate.lock().unwrap().insert(copy.project); }
                            let due = std::time::Instant::now() + Duration::from_secs(1);
                            retries.insert(copy.project,due);
                            next = Some(next.map_or(due, |old: std::time::Instant| old.min(due)));
                            continue;
                        }
                        let error=result.as_ref().err().map(|error|format!("{error:#}"));
                        if let Err(error)=result {
                            if force { immediate.lock().unwrap().insert(copy.project); }
                            eprintln!("Local checkout {}/{}: {error:#}",copy.project,copy.path);
                            sender.send(Event::LocalSyncFailure(copy.project,error.to_string()));
                            report.phase=project_sync::TargetPhase::Unavailable;
                            report.auto_submit_at_ms = None;
                            let due = std::time::Instant::now() + Duration::from_secs(5);
                            retries.insert(copy.project,due);
                            next = Some(next.map_or(due, |old: std::time::Instant| old.min(due)));
                        }
                        if let Some(due) = gate.wake_at().filter(|_|report.auto_submit_at_ms.is_some()) {
                            next = Some(next.map_or(due, |old: std::time::Instant| old.min(due)));
                        }
                        if let Err(failure)=perform_request(&client,"PUT",&format!("/v1/projects/{}/local-targets",copy.project),
                            &serde_json::json!(project_sync::LocalTargetReport {report:report.clone(),error})).await {
                            sender.send(Event::LocalSyncFailure(copy.project,failure.message));
                            let due=std::time::Instant::now()+Duration::from_secs(5);
                            retries.insert(copy.project,due);
                            next=Some(next.map_or(due,|old:std::time::Instant|old.min(due)));
                        }
                        sender.send(Event::LocalTarget(copy.project,report));
                    }
                    match next {
                        Some(due) => { tokio::select! {
                            _ = changed.notified() => {},
                            _ = tokio::time::sleep_until(due.into()) => {},
                        } }
                        None => changed.notified().await,
                    }
                }
            }.await;
            if let Err(error)=result {
                for copy in &copies {
                    sender.send(Event::LocalSyncFailure(copy.project,error.to_string()));
                    let report=project_sync::TargetReport {auto_submit_at_ms:None,name:name.clone(),path:copy.path.clone(),
                        commit:None,phase:project_sync::TargetPhase::Unavailable};
                    let _=perform_request(&client,"PUT",&format!("/v1/projects/{}/local-targets",copy.project),
                        &serde_json::json!(project_sync::LocalTargetReport {report:report.clone(),error:Some(format!("{error:#}"))})).await;
                    sender.send(Event::LocalTarget(copy.project,report));
                }
                // Retry a failed worker only. Healthy idle workers remain event-driven.
                tokio::time::sleep_until((std::time::Instant::now()+Duration::from_secs(5)).into()).await;
            } else {
                break;
            }
            }
        })));
    }

    pub(crate) fn take_over_local(&self, project: ProjectId) {
        self.local_sync_immediate.lock().unwrap().insert(project);
        self.local_sync_wakeup.notify_one();
    }
}
