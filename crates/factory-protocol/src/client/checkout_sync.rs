//! One checkout pipeline for desktop copies and durable Runner main checkouts.
use super::*;
use factory_platform::checkout as git;
use project_sync::{CheckoutState, PersonalSubmission, QuietOwner, TargetPhase, TargetReport};

impl FactoryClient {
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
            .header(RUNNER_HEADER,reg.to_string()).json(&project_sync::RunnerCheckoutReport {report,error:Some(error)}).send().await).await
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
        }).await??;
        let Some(lock) = lock else { return Ok(false); };
        let present = git::contains(&path, &head);
        if !present {
            let dir = tempfile::tempdir()?;
            let bundle = dir.path().join("factory.bundle");
            let download = project_sync::Download { oid: head.clone(), from: git::current(&path)? };
            match owner {
                QuietOwner::Desktop(_) | QuietOwner::UnidentifiedDesktop => self.local_sync_bundle(project, &download, &bundle).await?,
                QuietOwner::Runner(id, reg) => self.sync_bundle(id, reg, project, &download, &bundle).await?,
            }
            git::import(&path, &head, &bundle)?;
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
                let (_dir, bundle) = git::bundle(&path, &head, &oid)?;
                let (endpoint, registration, input) = match owner {
                    QuietOwner::Desktop(id) => (format!("/v1/projects/{project}/integrations"), None,
                        PersonalSubmission { oid: oid.clone(), desktop: Some(id), runner: None }),
                    QuietOwner::UnidentifiedDesktop => anyhow::bail!("Desktop-Identität für automatische Integration fehlt"),
                    QuietOwner::Runner(id, reg) => (format!("/v1/runners/{id}/sync/{project}/checkout/integrate"), Some(reg),
                        PersonalSubmission { oid: oid.clone(), desktop: None, runner: Some(id) }),
                };
                let result = self.submit_integration(&endpoint, registration, &input, &bundle).await?;
                ensure!(result.oid == oid, "Factory hat einen anderen lokalen Commit angenommen");
                git::acknowledge_submission(&path, &scope, &oid)?;
            }
            report.commit = Some(oid);
            report.phase = TargetPhase::Waiting;
        }
        observe(quiet, report, false)?;
        drop(lock);
        Ok(true)
    }
}
