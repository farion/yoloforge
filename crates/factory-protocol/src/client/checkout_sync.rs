//! One checkout pipeline for desktop copies and durable Runner main checkouts.
use super::*;
use factory_platform::checkout as git;
use factory_platform::sync_retry::Step;
use project_sync::{CheckoutState, PersonalSubmission, QuietOwner, TargetPhase, TargetReport};

#[cfg(test)]
#[path = "../../tests/unit/client/checkout_download.rs"]
mod download_tests;

async fn join_download(
    project: ProjectId,
    oid: String,
) -> Option<factory_platform::checkout_local::FetchLock> {
    let wait = tokio::task::spawn_blocking(move || {
        factory_platform::checkout_local::FetchLock::download(project, &oid)
    });
    tokio::time::timeout(native_git::TRANSFER_TIMEOUT, wait)
        .await
        .ok()
        .and_then(Result::ok)
        .and_then(Result::ok)
}

#[derive(Clone)]
struct CheckoutIo {
    project: ProjectId,
    path: String,
    head: String,
    scope: String,
    lock: std::sync::Arc<git::CheckoutLock>,
}

impl CheckoutIo {
    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&str, &str, &str) -> anyhow::Result<T> + Send + 'static,
    ) -> anyhow::Result<T> {
        let context = self.clone();
        tokio::task::spawn_blocking(move || {
            let _project = factory_platform::sync_cli::ProjectScope::new(context.project);
            let _lock = context.lock;
            work(&context.path, &context.head, &context.scope)
        })
        .await?
    }

    async fn quiet(
        &self,
        quiet: &mut git::QuietPeriod,
        work: impl FnOnce(&mut git::QuietPeriod, &str, &str) -> anyhow::Result<()> + Send + 'static,
    ) -> anyhow::Result<()> {
        let mut state = std::mem::take(quiet);
        let (state, result) = self
            .run(move |path, _, scope| {
                let result = work(&mut state, path, scope);
                Ok((state, result))
            })
            .await?;
        *quiet = state;
        result
    }
}

impl FactoryClient {
    pub async fn fetch_sync_head(
        &self,
        project: ProjectId,
        runner: Option<(RunnerId, RegistrationId)>,
        path: &str,
        head: &str,
        sources: &[String],
    ) -> anyhow::Result<()> {
        use factory_platform::checkout_local::{fetch_confirmed, FetchLock};
        let (destination, oid) = (path.to_owned(), head.to_owned());
        if tokio::task::spawn_blocking(move || {
            let _project = factory_platform::sync_cli::ProjectScope::new(project);
            git::contains(&destination, &oid)
        })
        .await?
        {
            return Ok(());
        }
        // A healthy large transfer can exceed eight seconds. Let Git's own
        // low-speed detection and process deadline govern its lifetime. The OS
        // releases the lock on peer exit; the timed worker only takes a lock.
        let mut transfer = join_download(project, head.to_owned()).await;
        let (destination, oid, sources) = (path.to_owned(), head.to_owned(), sources.to_vec());
        let (guard, found) = tokio::task::spawn_blocking(move || {
            let _project = factory_platform::sync_cli::ProjectScope::new(project);
            let _step = Step::new(project, "check and fetch local objects");
            // Both the destination and the last successful source may have
            // changed while waiting, including when a peer just removed its lock.
            let found = git::contains(&destination, &oid)
                || transfer
                    .as_mut()
                    .is_some_and(|g| g.fetch_local(&destination, &[], &oid))
                || FetchLock::acquire(project)
                    .is_ok_and(|mut g| g.fetch_local(&destination, &[], &oid))
                || fetch_confirmed(&destination, &sources, &oid);
            (transfer, found)
        })
        .await?;
        if found {
            return Ok(());
        }
        let mut transfer = guard;
        let _step = Step::new(project, "fetch objects");
        self.fetch_git_commit(project, runner, std::path::Path::new(path), head)
            .await?;
        if let Some(guard) = &mut transfer {
            let _ = guard.downloaded(path, head);
        }
        if let Ok(mut hint) = factory_platform::checkout_local::FetchLock::acquire(project) {
            let _ = hint.downloaded(path, head);
        }
        Ok(())
    }

    pub async fn report_chat_checkout(
        &self,
        runner: RunnerId,
        reg: RegistrationId,
        project: ProjectId,
        input: &crate::directs::ChatCheckoutReport,
    ) -> Result<(), ClientError> {
        Self::decode(
            self.http
                .put(format!(
                    "{}/v1/runners/{runner}/sync/{project}/chat-sync",
                    self.base
                ))
                .header(RUNNER_HEADER, reg.to_string())
                .json(input)
                .send()
                .await,
        )
        .await
    }

    pub async fn runner_checkouts(
        &self,
        runner: RunnerId,
        reg: RegistrationId,
    ) -> Result<Vec<project_sync::RunnerCheckout>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/runners/{runner}/checkouts", self.base))
                .header(RUNNER_HEADER, reg.to_string())
                .send()
                .await,
        )
        .await
    }

    pub async fn finish_runner_checkout(
        &self,
        runner: RunnerId,
        reg: RegistrationId,
        project: ProjectId,
        request: RequestId,
    ) -> Result<(), ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/sync/{project}/checkout/{request}",
                    self.base
                ))
                .header(RUNNER_HEADER, reg.to_string())
                .send()
                .await,
        )
        .await
    }

    pub async fn runner_checkout_failure(
        &self,
        runner: RunnerId,
        reg: RegistrationId,
        project: ProjectId,
        report: TargetReport,
        error: String,
    ) -> Result<(), ClientError> {
        Self::decode(
            self.http
                .put(format!(
                    "{}/v1/runners/{runner}/sync/{project}/checkout",
                    self.base
                ))
                .header(RUNNER_HEADER, reg.to_string())
                .json(&project_sync::RunnerCheckoutReport {
                    report,
                    error: Some(error),
                    repair_required: false,
                })
                .send()
                .await,
        )
        .await
    }

    pub async fn request_checkout_repair(
        &self,
        runner: RunnerId,
        reg: RegistrationId,
        project: ProjectId,
        report: TargetReport,
        error: String,
    ) -> Result<(), ClientError> {
        Self::decode(
            self.http
                .put(format!(
                    "{}/v1/runners/{runner}/sync/{project}/checkout",
                    self.base
                ))
                .header(RUNNER_HEADER, reg.to_string())
                .json(&project_sync::RunnerCheckoutReport {
                    report,
                    error: Some(error),
                    repair_required: true,
                })
                .send()
                .await,
        )
        .await
    }
    pub async fn checkout_report(
        &self,
        project: ProjectId,
        owner: QuietOwner,
        report: &TargetReport,
    ) -> Result<(), ClientError> {
        let (path, registration) = match owner {
            QuietOwner::Desktop(_) | QuietOwner::UnidentifiedDesktop => {
                (format!("/v1/projects/{project}/local-targets"), None)
            }
            QuietOwner::Runner(id, reg) => (
                format!("/v1/runners/{id}/sync/{project}/checkout"),
                Some(reg),
            ),
        };
        let mut request = self.http.put(format!("{}{path}", self.base)).json(report);
        if let Some(reg) = registration {
            request = request.header(RUNNER_HEADER, reg.to_string());
        }
        Self::decode(request.send().await).await
    }

    pub async fn synchronize_checkout(
        &self,
        project: ProjectId,
        path: &str,
        importing: bool,
        state: CheckoutState,
        owner: QuietOwner,
        report: &mut TargetReport,
        quiet: &mut git::QuietPeriod,
        force: bool,
        on_report: impl Fn(&TargetReport),
    ) -> anyhow::Result<bool> {
        self.synchronize_checkout_guarded(
            project,
            path,
            importing,
            state,
            owner,
            report,
            quiet,
            &[],
            |_| Ok(Some(force)),
            on_report,
        )
        .await
    }

    /// None protects open files from staging, never immutable Git transfers.
    pub async fn synchronize_checkout_guarded(
        &self,
        project: ProjectId,
        path: &str,
        importing: bool,
        state: CheckoutState,
        owner: QuietOwner,
        report: &mut TargetReport,
        quiet: &mut git::QuietPeriod,
        local_sources: &[String],
        gate: impl Fn(&git::CheckoutLock) -> anyhow::Result<Option<bool>>,
        on_report: impl Fn(&TargetReport),
    ) -> anyhow::Result<bool> {
        ensure!(
            !state.conflicted,
            "Factory-Stand widersprüchlich; Synchronisation prüfen"
        );
        let Some(head) = state.head else {
            report.phase = TargetPhase::Waiting;
            return Ok(true);
        };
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
            let _project = factory_platform::sync_cli::ProjectScope::new(project);
            let _step = Step::new(project, "prepare and acquire checkout");
            if importing {
                git::prepare_import(&root, &branch)?;
            } else if !runner {
                git::prepare(&root, &branch)?;
            }
            // Runner provisioning remains separate; never initialize/replace it.
            git::current(&root)?;
            git::try_lock(&root)
        })
        .await?
        .map_err(|error| {
            if runner && factory_platform::checkout_recovery::object_failure(&error) {
                error.context(factory_platform::checkout_recovery::RepairRequired)
            } else {
                error
            }
        })?;
        let Some(lock) = lock else {
            return Ok(false);
        };
        let lock = std::sync::Arc::new(lock);
        // A retry (including object recovery) is still part of the failed
        // desktop sync. Only its outcome can replace the last error.
        let progress = (runner || report.phase != TargetPhase::Unavailable).then_some(&on_report);
        let attempt = self
            .synchronize_gated_checkout(
                project,
                &path,
                importing,
                &head,
                &scope,
                owner,
                report,
                quiet,
                lock.clone(),
                &gate,
                local_sources,
                progress,
            )
            .await;
        if let Err(error) = &attempt {
            if factory_platform::checkout_recovery::object_failure(error) {
                let graph_error = error.is::<native_git::GraphFailure>()
                    || factory_platform::checkout_recovery::damaged_graph(&error.to_string());
                self.recover_checkout(project, &path, &head, owner, graph_error, lock.clone())
                    .await
                    .with_context(|| format!("Auslöser der Git-Reparatur: {error:#}"))?;
                let retry = self
                    .synchronize_gated_checkout(
                        project,
                        &path,
                        importing,
                        &head,
                        &scope,
                        owner,
                        report,
                        quiet,
                        lock.clone(),
                        &gate,
                        local_sources,
                        progress,
                    )
                    .await;
                return retry.map_err(|error| {
                    if factory_platform::checkout_recovery::object_failure(&error) {
                        error.context(factory_platform::checkout_recovery::RepairRequired)
                    } else {
                        error
                    }
                });
            }
        }
        drop(lock);
        attempt
    }

    async fn synchronize_gated_checkout(
        &self,
        project: ProjectId,
        path: &str,
        importing: bool,
        head: &str,
        scope: &str,
        owner: QuietOwner,
        report: &mut TargetReport,
        quiet: &mut git::QuietPeriod,
        lock: std::sync::Arc<git::CheckoutLock>,
        gate: &impl Fn(&git::CheckoutLock) -> anyhow::Result<Option<bool>>,
        local_sources: &[String],
        on_report: Option<&impl Fn(&TargetReport)>,
    ) -> anyhow::Result<bool> {
        let force = gate(&lock)?;
        let io = CheckoutIo {
            project,
            path: path.into(),
            head: head.into(),
            scope: scope.into(),
            lock: lock.clone(),
        };
        let claim_lock = lock.clone();
        let protected = force.is_none()
            || io
                .run(move |_, _, _| factory_platform::checkout_claims::active(&claim_lock))
                .await?;
        self.synchronize_locked_checkout(
            project,
            path,
            importing,
            head,
            scope,
            owner,
            report,
            quiet,
            force.unwrap_or_default(),
            protected,
            local_sources,
            on_report,
            lock,
        )
        .await
    }

    async fn recover_checkout(
        &self,
        project: ProjectId,
        path: &str,
        head: &str,
        owner: QuietOwner,
        graph_error: bool,
        lock: std::sync::Arc<git::CheckoutLock>,
    ) -> anyhow::Result<()> {
        use factory_platform::checkout_recovery as recovery;
        let io = CheckoutIo {
            project,
            path: path.into(),
            head: head.into(),
            scope: String::new(),
            lock,
        };
        if graph_error
            && io
                .run(|path, head, _| Ok(recovery::verify(path, head).is_ok()))
                .await?
        {
            return io
                .run(|path, _, _| recovery::rebuild_graph(path))
                .await
                .map_err(|error| error.context(recovery::RepairRequired));
        }
        let runner = match owner {
            QuietOwner::Runner(id, reg) => Some((id, reg)),
            _ => None,
        };
        let local = io.run(|path, _, _| git::current(path)).await?;
        let first = self
            .refetch_checkout_commit(project, runner, std::path::Path::new(path), head, true)
            .await;
        if let Err(error) = first {
            if !recovery::object_failure(&error) {
                return Err(error);
            }
        }
        if !io
            .run(|path, head, _| Ok(recovery::verify(path, head).is_ok()))
            .await?
        {
            if let Some(local) = local.filter(|oid| oid != head) {
                self.refetch_checkout_commit(
                    project,
                    runner,
                    std::path::Path::new(path),
                    &local,
                    false,
                )
                .await
                .map_err(|error| {
                    if recovery::object_failure(&error) {
                        error.context(recovery::RepairRequired)
                    } else {
                        error
                    }
                })?;
            }
        }
        io.run(|path, head, _| {
            recovery::verify(path, head).and_then(|()| recovery::rebuild_graph(path))
        })
        .await
        .map_err(|error| error.context(recovery::RepairRequired))
    }

    async fn synchronize_locked_checkout(
        &self,
        project: ProjectId,
        path: &str,
        importing: bool,
        head: &str,
        scope: &str,
        owner: QuietOwner,
        report: &mut TargetReport,
        quiet: &mut git::QuietPeriod,
        force: bool,
        protected: bool,
        local_sources: &[String],
        on_report: Option<&impl Fn(&TargetReport)>,
        lock: std::sync::Arc<git::CheckoutLock>,
    ) -> anyhow::Result<bool> {
        let runner = matches!(owner, QuietOwner::Runner(..));
        let io = CheckoutIo {
            project,
            path: path.into(),
            head: head.into(),
            scope: scope.into(),
            lock: lock.clone(),
        };
        if force && !protected {
            io.run(|path, _, scope| git::QuietPeriod::request_now(path, scope))
                .await?;
        }
        let registration = match owner {
            QuietOwner::Runner(id, reg) => Some((id, reg)),
            _ => None,
        };
        self.fetch_sync_head(project, registration, path, head, local_sources)
            .await?;
        if protected {
            quiet.observe(None, std::time::Instant::now());
            report.auto_submit_at_ms = None;
            let (current, dirty) = io
                .run(move |path, head, _| {
                    // Incoming changes may overlap with edits that this session
                    // still owns. Defer those without stashing or staging them.
                    git::advance_during_edits(path, head, runner)?;
                    // No quiet deadline while staging is protected: avoid hashing
                    // the entire in-progress worktree on each filesystem event.
                    Ok((
                        git::current(path)?,
                        git::has_project_changes(std::path::Path::new(path))?,
                    ))
                })
                .await?;
            report.commit = current;
            report.phase = if dirty {
                TargetPhase::LocalChanges
            } else if report.commit.as_deref() == Some(head) {
                TargetPhase::Current
            } else {
                TargetPhase::Waiting
            };
            if let Some(oid) = report.commit.clone().filter(|oid| oid != head) {
                self.submit_checkout(project, owner, &io, &oid).await?;
            }
            return Ok(true);
        }
        let observed = {
            let _step = Step::new(project, "observe checkout contents");
            observe_checkout(&io, quiet, report, force).await?
        };
        if report.auto_submit_at_ms.is_some() {
            // Debounce only outbound edits. Native Git protects overlapping
            // worktree/index entries and never stashes an unfinished change.
            if observed.dirty && observed.current.as_deref().is_some_and(|oid| oid != head) {
                let _step = Step::new(project, "advance during local edits");
                if io
                    .run(move |path, head, _| git::advance_during_edits(path, head, runner))
                    .await?
                {
                    observe_checkout(&io, quiet, report, force).await?;
                    if report.auto_submit_at_ms.is_none() && report.commit.as_deref() == Some(head)
                    {
                        report.phase = TargetPhase::Current;
                    }
                }
            }
            return Ok(true);
        }
        if report.commit.as_deref() == Some(head) && !observed.dirty {
            report.phase = TargetPhase::Current;
            return Ok(true);
        }
        let commit = report.commit.clone();
        if !observed.dirty
            && io
                .run(move |path, head, scope| {
                    git::awaiting_integration(path, head, commit.as_deref(), scope)
                })
                .await?
        {
            report.phase = TargetPhase::Waiting;
            return Ok(true);
        }
        if let Some(on_report) = on_report {
            report.phase = TargetPhase::Syncing;
            on_report(report);
            let _step = Step::new(project, "report active checkout");
            self.checkout_report(project, owner, report).await?;
        }
        let (root, confirmed) = (path.to_owned(), head.to_owned());
        let operation_lock = lock.clone();
        let advance_step = Step::new(project, "advance checkout");
        let (commit, phase) = tokio::task::spawn_blocking(move || {
            let _project = factory_platform::sync_cli::ProjectScope::new(project);
            let _lock = operation_lock;
            let _step = advance_step;
            if runner {
                git::advance_runner(&root, &confirmed)
            } else {
                git::advance(&root, &confirmed)
            }
        })
        .await??;
        report.commit = commit;
        report.phase = phase;
        if phase == TargetPhase::LocalChanges {
            observe_checkout(&io, quiet, report, force).await?;
            if report.auto_submit_at_ms.is_some() {
                return Ok(true);
            }
            let (root, confirmed, identity) = (path.to_owned(), head.to_owned(), scope.to_owned());
            let operation_lock = lock.clone();
            let commit_step = Step::new(project, "commit checkout");
            let (oid, after) = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
                let _project = factory_platform::sync_cli::ProjectScope::new(project);
                let _lock = operation_lock;
                let _step = commit_step;
                if importing {
                    git::attach_import_base(&root, &confirmed)?;
                }
                let oid = if runner {
                    git::commit_runner(&root, &confirmed)?
                } else {
                    git::commit_all(&root, &confirmed)?
                };
                let after = git::observe_contents(&root, &confirmed, &identity)?;
                Ok((oid, after))
            })
            .await??;
            if !after.dirty {
                if let Some(fingerprint) = after.pending {
                    io.quiet(quiet, move |quiet, path, scope| {
                        quiet.committed(path, scope, fingerprint)
                    })
                    .await?;
                }
            }
            self.submit_checkout(project, owner, &io, &oid).await?;
            report.commit = Some(oid);
            report.phase = TargetPhase::Waiting;
        }
        io.quiet(quiet, |quiet, path, scope| {
            quiet.finish_request(path, scope)
        })
        .await?;
        observe_checkout(&io, quiet, report, false).await?;
        Ok(true)
    }

    async fn submit_checkout(
        &self,
        project: ProjectId,
        owner: QuietOwner,
        io: &CheckoutIo,
        oid: &str,
    ) -> anyhow::Result<()> {
        if io
            .run(|path, _, scope| git::submitted(path, scope))
            .await?
            .as_deref()
            != Some(oid)
        {
            let (endpoint, registration, input) = match owner {
                QuietOwner::Desktop(id) => (
                    format!("/v1/projects/{project}/integrations"),
                    None,
                    PersonalSubmission {
                        oid: oid.into(),
                        desktop: Some(id),
                        runner: None,
                    },
                ),
                QuietOwner::UnidentifiedDesktop => {
                    anyhow::bail!("Desktop-Identität für automatische Integration fehlt")
                }
                QuietOwner::Runner(id, reg) => (
                    format!("/v1/runners/{id}/sync/{project}/checkout/integrate"),
                    Some(reg),
                    PersonalSubmission {
                        oid: oid.into(),
                        desktop: None,
                        runner: Some(id),
                    },
                ),
            };
            let runner = match owner {
                QuietOwner::Runner(id, reg) => Some((id, reg)),
                _ => None,
            };
            {
                let _step = Step::new(project, "push objects");
                self.push_git_objects(
                    project,
                    runner,
                    std::path::Path::new(&io.path),
                    &[oid.to_owned()],
                )
                .await?;
            }
            let result = {
                let _step = Step::new(project, "submit integration");
                self.submit_git_integration(&endpoint, registration, &input)
                    .await?
            };
            ensure!(
                result.oid == oid,
                "Factory hat einen anderen lokalen Commit angenommen"
            );
            let accepted = oid.to_owned();
            io.run(move |path, _, scope| git::acknowledge_submission(path, scope, &accepted))
                .await?;
        }
        Ok(())
    }
}

async fn observe_checkout(
    io: &CheckoutIo,
    quiet: &mut git::QuietPeriod,
    report: &mut TargetReport,
    force: bool,
) -> anyhow::Result<git::Contents> {
    let observed = io.run(git::observe_contents).await?;
    let now = std::time::Instant::now();
    let unix_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as u64;
    let pending = observed.pending;
    io.quiet(quiet, move |quiet, path, scope| {
        quiet.observe_saved(path, scope, pending, now, unix_ms)
    })
    .await?;
    report.commit = observed.current.clone();
    report.auto_submit_at_ms = quiet.deadline_ms(now, unix_ms, force);
    if observed.pending.is_some() {
        report.phase = TargetPhase::LocalChanges;
    }
    Ok(observed)
}
