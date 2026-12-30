//! One checkout pipeline for desktop copies and durable Runner main checkouts.
use super::*;
use factory_platform::checkout as git;
use project_sync::{CheckoutState, PersonalSubmission, QuietOwner, TargetPhase, TargetReport};

impl FactoryClient {
    pub async fn report_chat_checkout(&self, runner: RunnerId, reg: RegistrationId, project: ProjectId,
        input: &crate::directs::ChatCheckoutReport) -> Result<(),ClientError> {
        Self::decode(self.http.put(format!("{}/v1/runners/{runner}/sync/{project}/chat-sync",self.base))
            .header(RUNNER_HEADER,reg.to_string()).json(input).send().await).await
    }

    pub async fn runner_checkouts(&self, runner: RunnerId, reg: RegistrationId) -> Result<Vec<project_sync::RunnerCheckout>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/checkouts",self.base))
            .header(RUNNER_HEADER,reg.to_string()).send().await).await
    }

    pub async fn finish_runner_checkout(&self, runner: RunnerId, reg: RegistrationId, project: ProjectId, request: RequestId) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/sync/{project}/checkout/{request}",self.base))
            .header(RUNNER_HEADER,reg.to_string()).send().await).await
    }

    pub async fn runner_checkout_failure(&self, runner: RunnerId, reg: RegistrationId, project: ProjectId,
        report: TargetReport, error: String) -> Result<(),ClientError> {
        Self::decode(self.http.put(format!("{}/v1/runners/{runner}/sync/{project}/checkout",self.base))
            .header(RUNNER_HEADER,reg.to_string()).json(&project_sync::RunnerCheckoutReport {
                report,error:Some(error),repair_required:false}).send().await).await
    }

    pub async fn request_checkout_repair(&self, runner: RunnerId, reg: RegistrationId, project: ProjectId,
        report: TargetReport, error: String) -> Result<(),ClientError> {
        Self::decode(self.http.put(format!("{}/v1/runners/{runner}/sync/{project}/checkout",self.base))
            .header(RUNNER_HEADER,reg.to_string()).json(&project_sync::RunnerCheckoutReport {
                report,error:Some(error),repair_required:true}).send().await).await
    }
    pub async fn checkout_report(&self, project: ProjectId, owner: QuietOwner,
        report: &TargetReport) -> Result<(), ClientError> {
        let (path, registration) = match owner {
            QuietOwner::Desktop(_) | QuietOwner::UnidentifiedDesktop => (format!("/v1/projects/{project}/local-targets"), None),
            QuietOwner::Runner(id, reg) => (format!("/v1/runners/{id}/sync/{project}/checkout"), Some(reg)),
        };
        let mut request = self.http.put(format!("{}{path}", self.base)).json(report);
        if let Some(reg) = registration { request = request.header(RUNNER_HEADER, reg.to_string()); }
        Self::decode(request.send().await).await
    }

    pub async fn synchronize_checkout(&self, project: ProjectId, path: &str, importing: bool,
        state: CheckoutState, owner: QuietOwner, report: &mut TargetReport,
        quiet: &mut git::QuietPeriod, force: bool, on_report: impl Fn(&TargetReport)) -> anyhow::Result<bool> {
        self.synchronize_checkout_guarded(project,path,importing,state,owner,report,quiet,
            &[],|_|Ok(Some(force)),on_report).await
    }

    /// Evaluate execution fences only after taking the checkout's existing lock.
    /// None defers all mutation, including automatic and manually forced syncs.
    pub async fn synchronize_checkout_guarded(&self, project: ProjectId, path: &str, importing: bool,
        state: CheckoutState, owner: QuietOwner, report: &mut TargetReport,
        quiet: &mut git::QuietPeriod, local_sources: &[String], gate: impl Fn(&git::CheckoutLock) -> anyhow::Result<Option<bool>>,
        on_report: impl Fn(&TargetReport)) -> anyhow::Result<bool> {
        ensure!(!state.conflicted, "Factory-Stand widersprüchlich; Synchronisation prüfen");
        let Some(head) = state.head else { report.phase = TargetPhase::Waiting; return Ok(true); };
        let scope = match owner {
            QuietOwner::Desktop(id) => format!("{project}/{id}"),
            QuietOwner::UnidentifiedDesktop => format!("{project}/observer"),
            QuietOwner::Runner(id, _) => format!("{project}/runner/{id}"),
        };
        let runner = matches!(owner, QuietOwner::Runner(..));
        let path = path.to_owned();
        let root = path.clone();
        let branch = state.branch;
        let lock = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
            if importing { git::prepare_import(&root, &branch)?; }
            else if !runner { git::prepare(&root, &branch)?; }
            // Runner provisioning remains separate; never initialize/replace it.
            git::current(&root)?;
            git::try_lock(&root)
        }).await?.map_err(|error| {
            if runner && factory_platform::checkout_recovery::object_failure(&error) {
                error.context(factory_platform::checkout_recovery::RepairRequired)
            } else { error }
        })?;
        let Some(lock) = lock else { return Ok(false); };
        let attempt = self.synchronize_gated_checkout(project, &path, importing, &head, &scope, owner,
            report, quiet, &lock, &gate, local_sources, &on_report).await;
        if let Err(error) = &attempt {
            if factory_platform::checkout_recovery::object_failure(error) {
                let graph_error=error.is::<native_git::GraphFailure>()
                    || factory_platform::checkout_recovery::damaged_graph(&error.to_string());
                self.recover_checkout(project, &path, &head, owner, graph_error).await
                    .with_context(|| format!("Auslöser der Git-Reparatur: {error:#}"))?;
                let retry = self.synchronize_gated_checkout(project, &path, importing, &head, &scope, owner,
                    report, quiet, &lock, &gate, local_sources, &on_report).await;
                return retry.map_err(|error| {
                    if factory_platform::checkout_recovery::object_failure(&error) {
                        error.context(factory_platform::checkout_recovery::RepairRequired)
                    } else { error }
                });
            }
        }
        drop(lock);
        attempt
    }

    async fn synchronize_gated_checkout(&self, project: ProjectId, path: &str, importing: bool,
        head: &str, scope: &str, owner: QuietOwner, report: &mut TargetReport, quiet: &mut git::QuietPeriod,
        lock: &git::CheckoutLock, gate: &impl Fn(&git::CheckoutLock) -> anyhow::Result<Option<bool>>,
        local_sources: &[String], on_report: &impl Fn(&TargetReport)) -> anyhow::Result<bool> {
        let force=gate(lock)?;
        if force.is_none() || factory_platform::checkout_claims::active(lock)? {
            report.commit=git::current(path)?;
            report.phase=TargetPhase::Waiting;
            report.auto_submit_at_ms=None;
            return Ok(true);
        }
        self.synchronize_locked_checkout(project,path,importing,head,scope,owner,report,quiet,
            force.unwrap(),local_sources,on_report).await
    }

    async fn recover_checkout(&self, project: ProjectId, path: &str, head: &str, owner: QuietOwner,
        graph_error: bool) -> anyhow::Result<()> {
        use factory_platform::checkout_recovery as recovery;
        if graph_error && recovery::verify(path,head).is_ok() {
            return recovery::rebuild_graph(path).map_err(|error|error.context(recovery::RepairRequired));
        }
        let runner=match owner {QuietOwner::Runner(id,reg)=>Some((id,reg)),_=>None};
        let local=git::current(path)?;
        let first=self.refetch_checkout_commit(project,runner,std::path::Path::new(path),head,true).await;
        if let Err(error)=first {
            if !recovery::object_failure(&error) {return Err(error);}
        }
        if recovery::verify(path,head).is_err() {
            if let Some(local)=local.filter(|oid|oid!=head) {
                self.refetch_checkout_commit(project,runner,std::path::Path::new(path),&local,false).await
                    .map_err(|error|if recovery::object_failure(&error) {
                        error.context(recovery::RepairRequired)
                    } else {error})?;
            }
        }
        recovery::verify(path,head).and_then(|()|recovery::rebuild_graph(path))
            .map_err(|error|error.context(recovery::RepairRequired))
    }

    async fn synchronize_locked_checkout(&self, project: ProjectId, path: &str, importing: bool,
        head: &str, scope: &str, owner: QuietOwner, report: &mut TargetReport,
        quiet: &mut git::QuietPeriod, force: bool, local_sources: &[String], on_report: &impl Fn(&TargetReport)) -> anyhow::Result<bool> {
        let runner = matches!(owner, QuietOwner::Runner(..));
        let present = git::contains(&path, &head);
        if !present && !factory_platform::checkout_local::fetch_confirmed(path,local_sources,head) {
            let runner=match owner {QuietOwner::Runner(id,reg)=>Some((id,reg)),_=>None};
            self.fetch_git_commit(project,runner,std::path::Path::new(&path),&head).await?;
        }
        let observe = |quiet: &mut git::QuietPeriod, report: &mut TargetReport, force: bool| -> anyhow::Result<()> {
            let fingerprint = git::pending_contents(&path, &head, &scope)?;
            let now = std::time::Instant::now();
            let unix_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as u64;
            quiet.observe_saved(&path, &scope, fingerprint, now, unix_ms)?;
            report.commit = git::current(&path)?;
            report.auto_submit_at_ms = quiet.deadline_ms(now, unix_ms, force);
            if fingerprint.is_some() { report.phase = TargetPhase::LocalChanges; }
            Ok(())
        };
        observe(quiet, report, force)?;
        if report.auto_submit_at_ms.is_some() { return Ok(true); }
        report.commit = git::current(&path)?;
        if report.commit.as_deref()==Some(&head) && git::changes(&path)?.is_none() {
            report.phase=TargetPhase::Current;
            return Ok(true);
        }
        if git::changes(&path)?.is_none()
            && git::awaiting_integration(&path, &head, report.commit.as_deref(), &scope)? {
            report.phase = TargetPhase::Waiting;
            return Ok(true);
        }
        report.phase = TargetPhase::Syncing;
        on_report(report);
        self.checkout_report(project, owner, report).await?;
        let (commit, phase) = if runner { git::advance_runner(&path, &head)? }
            else { git::advance(&path, &head)? };
        report.commit = commit;
        report.phase = phase;
        if phase == TargetPhase::LocalChanges {
            observe(quiet, report, force)?;
            if report.auto_submit_at_ms.is_some() { return Ok(true); }
            if importing { git::attach_import_base(&path, &head)?; }
            let oid = if runner { git::commit_runner(&path, &head)? } else { git::commit_all(&path, &head)? };
            if git::changes(&path)?.is_none() {
                if let Some(fingerprint)=git::pending_contents(&path,&head,&scope)? {
                    quiet.committed(&path,&scope,fingerprint)?;
                }
            }
            if git::submitted(&path, &scope)?.as_ref() != Some(&oid) {
                let (endpoint, registration, input) = match owner {
                    QuietOwner::Desktop(id) => (format!("/v1/projects/{project}/integrations"), None,
                        PersonalSubmission { oid: oid.clone(), desktop: Some(id), runner: None }),
                    QuietOwner::UnidentifiedDesktop => anyhow::bail!("Desktop-Identität für automatische Integration fehlt"),
                    QuietOwner::Runner(id, reg) => (format!("/v1/runners/{id}/sync/{project}/checkout/integrate"), Some(reg),
                        PersonalSubmission { oid: oid.clone(), desktop: None, runner: Some(id) }),
                };
                let runner=match owner {QuietOwner::Runner(id,reg)=>Some((id,reg)),_=>None};
                self.push_git_objects(project,runner,std::path::Path::new(&path),std::slice::from_ref(&oid)).await?;
                let result = self.submit_git_integration(&endpoint, registration, &input).await?;
                ensure!(result.oid == oid, "Factory hat einen anderen lokalen Commit angenommen");
                git::acknowledge_submission(&path, &scope, &oid)?;
            }
            report.commit = Some(oid);
            report.phase = TargetPhase::Waiting;
        }
        observe(quiet, report, false)?;
        Ok(true)
    }
}
