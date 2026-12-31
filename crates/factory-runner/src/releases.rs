use crate::workspace::{git, git_blob, git_bulk, git_path};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_protocol::{client::FactoryClient, releases::*};
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::{Child, Command},
    sync::mpsc,
};
#[path = "release_returns.rs"]
mod returns;

#[derive(Default)]
pub struct Listener(Option<(RegistrationId, crate::lifecycle::Task<()>)>);

impl Listener {
    pub async fn start(
        &mut self,
        client: &FactoryClient,
        runner: RunnerId,
        registration: RegistrationId,
        cache_root: &Path,
        no_intents: bool,
        health: &crate::health::Health,
    ) -> Result<()> {
        if self
            .0
            .as_ref()
            .is_some_and(|(id, task)| *id == registration && !task.is_finished())
        {
            return Ok(());
        }
        self.stop().await?;
        let client = client.clone();
        let cache_root = cache_root.to_path_buf();
        let health = health.clone();
        self.0 = Some((
            registration,
            crate::lifecycle::spawn(listen(
                client,
                runner,
                registration,
                cache_root,
                no_intents,
                health,
            )),
        ));
        Ok(())
    }

    pub async fn stop(&mut self) -> Result<()> {
        if let Some((_, task)) = self.0.take() {
            task.abort();
            if let Err(error) = task.await {
                if !error.is_cancelled() {
                    return Err(error.into());
                }
            }
        }
        Ok(())
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if let Some((_, task)) = self.0.take() {
            task.abort();
        }
    }
}

async fn listen(
    client: FactoryClient,
    runner: RunnerId,
    registration: RegistrationId,
    cache_root: PathBuf,
    no_intents: bool,
    health: crate::health::Health,
) {
    if no_intents {
        // Preserve delivery of existing release results without polling new
        // checks, discovering release scripts or preparing release checkouts.
        returns::maintain(&client, runner, registration, &cache_root, &health).await;
        return;
    }
    // Both futures belong to the Listener's task, so reconnect/drop cancels both.
    tokio::join!(
        listen_automation(&client, runner, registration, &cache_root),
        returns::maintain(&client, runner, registration, &cache_root, &health),
    );
}

async fn listen_automation(
    client: &FactoryClient,
    runner: RunnerId,
    registration: RegistrationId,
    cache_root: &Path,
) {
    let mut previous = std::collections::BTreeMap::<ProjectId, Observation>::new();
    loop {
        if let Ok(checkouts) = client.release_checkouts(runner, registration).await {
            let workspace_root = cache_root.to_path_buf();
            let cached = std::mem::take(&mut previous);
            let (observations, reusable) = crate::lifecycle::spawn_blocking(move || {
                let mut reusable = std::collections::BTreeMap::new();
                let observations = checkouts
                    .iter()
                    .filter(|c| c.path == PROJECT_CHECKOUT)
                    .filter_map(|c| {
                        let (path, commit) = checked_source(c, &workspace_root).ok()?;
                        // Always verify local sync, even after a missed wakeup.
                        // Only the tracked files of the same commit are immutable.
                        if let Some(old) = cached
                            .get(&c.project)
                            .filter(|old| old.checkout == *c && old.checks.commit == commit)
                        {
                            reusable.insert(c.project, old.clone());
                            return Some(old.clone());
                        }
                        let config = definition(&path, &commit);
                        let validation =
                            blob(&path, &commit, factory_protocol::project_checks::SCRIPT);
                        let complete = config.is_ok() && validation.is_ok();
                        let observation = Observation {
                            checkout: c.clone(),
                            configuration: config.unwrap_or(Configuration::Invalid),
                            checks: factory_protocol::project_checks::Observation {
                                commit,
                                validation: validation.ok().flatten(),
                            },
                        };
                        if complete {
                            reusable.insert(c.project, observation.clone());
                        }
                        Some(observation)
                    })
                    .collect::<Vec<_>>();
                (observations, reusable)
            })
            .await
            .unwrap_or_else(|error| {
                if error.is_panic() {
                    std::panic::resume_unwind(error.into_panic());
                }
                Default::default()
            });
            previous = reusable;
            match client
                .listen_for_release(runner, registration, &observations)
                .await
            {
                Ok(Some(job)) => execute(client, runner, registration, job, cache_root).await,
                Ok(None) => continue,
                Err(_) => {}
            }
        }
        // Also covers rolling upgrades against servers without the endpoint.
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

fn checked_source(checkout: &Checkout, workspace_root: &Path) -> Result<(PathBuf, String)> {
    if checkout.path != PROJECT_CHECKOUT {
        return checked_checkout(checkout);
    }
    let path = crate::project_sync::repo(workspace_root, checkout.project)?;
    let refs = git(
        &path,
        &[
            "rev-parse",
            "--is-bare-repository",
            &format!("refs/heads/{}^{{commit}}", checkout.branch),
            "refs/factory/synced-base^{commit}",
        ],
    )?;
    let mut lines = refs.lines();
    ensure!(
        lines.next() == Some("true"),
        "Release requires the Runner's project cache"
    );
    let commit = lines
        .next()
        .filter(|oid| valid_git_oid(oid))
        .context("Confirmed project branch is not synchronized on this Runner yet")?;
    ensure!(
        lines.next() == Some(commit) && lines.next().is_none(),
        "Project synchronization is applying the confirmed branch; release discovery will retry"
    );
    Ok((path, commit.to_owned()))
}

/// Keep each execution's checkout, including failed release tags and artifacts.
/// A later release must never reset a previous execution or a personal workspace.
fn snapshot_job(job: &Job, workspace_root: &Path) -> Result<Job> {
    snapshot_job_with_bulk_git(job, workspace_root, git_bulk)
}

fn snapshot_job_with_bulk_git(
    job: &Job,
    workspace_root: &Path,
    mut bulk_git: impl FnMut(&Path, &[&str]) -> Result<String>,
) -> Result<Job> {
    ensure!(
        job.checkout.path == PROJECT_CHECKOUT,
        "Release requires a confirmed Factory project snapshot"
    );
    // Admission pins the object, not the mutable branch or synchronization ref.
    // A concurrent integration may already have advanced both by dispatch time.
    let source = crate::project_sync::repo(workspace_root, job.checkout.project)?;
    let commit = job
        .run
        .checkout_commit
        .as_ref()
        .context("Release has no pinned commit")?
        .clone();
    ensure!(
        git(
            &source,
            &["rev-parse", "--verify", &format!("{commit}^{{commit}}")]
        )? == commit,
        "Pinned release commit is missing from the Runner project cache"
    );
    ensure!(
        definition(&source, &commit)? == Configuration::Ready(job.definition.clone()),
        "Release configuration changed; confirm a new release"
    );
    let releases = crate::paths::group(workspace_root, ".project-releases");
    factory_platform::private_dir(&releases)?;
    let parent = releases.join(crate::paths::name(workspace_root, job.run.project)?);
    factory_platform::private_dir(&parent)?;
    let path = parent.join(crate::paths::name(workspace_root, job.run.id)?);
    ensure!(
        !path.exists(),
        "Release execution checkout already exists; inspect the previous execution before retrying"
    );
    // Object copies, pack ingestion and full checkouts are bulk operations, not
    // five-second ref probes. Keep the existing bounded process-tree cleanup.
    bulk_git(
        &parent,
        &[
            "clone",
            "--no-checkout",
            "--no-hardlinks",
            "--",
            git_path(&source)?.as_ref(),
            git_path(&path)?.as_ref(),
        ],
    )?;
    // The pinned object can have become unreachable from the cloned branch refs.
    bulk_git(
        &path,
        &[
            "fetch",
            "--no-tags",
            "--",
            git_path(&source)?.as_ref(),
            &commit,
        ],
    )?;
    // The local cache is an object source, never a publication destination.
    git(&path, &["remote", "remove", "origin"])?;
    bulk_git(&path, &["checkout", "-B", &job.checkout.branch, &commit])?;
    let mut resolved = job.clone();
    resolved.checkout.path = git_path(&path.canonicalize()?)?.into_owned();
    Ok(resolved)
}

pub(crate) fn checked_checkout(checkout: &Checkout) -> Result<(PathBuf, String)> {
    let raw = Path::new(&checkout.path);
    ensure!(
        raw.is_absolute(),
        "Release requires a runner-local checkout"
    );
    let path = raw.canonicalize()?;
    ensure!(
        Path::new(&git(&path, &["rev-parse", "--show-toplevel"])?).canonicalize()? == path,
        "Release requires the root of an existing checkout"
    );
    ensure!(
        git(&path, &["symbolic-ref", "HEAD"])? == format!("refs/heads/{}", checkout.branch),
        "The project target branch is not checked out"
    );
    let commit = git(&path, &["rev-parse", "--verify", "HEAD"])?;
    Ok((path, commit))
}

fn blob(path: &Path, commit: &str, file: &str) -> Result<Option<String>> {
    let output = git(path, &["ls-tree", "-z", commit, "--", file])?;
    if output.is_empty() {
        return Ok(None);
    }
    let (meta, name) = output
        .strip_suffix('\0')
        .and_then(|s| s.split_once('\t'))
        .context("Invalid release file")?;
    let mut fields = meta.split(' ');
    ensure!(
        matches!(fields.next(), Some("100644" | "100755"))
            && fields.next() == Some("blob")
            && name == file,
        "Release files must be ordinary tracked files"
    );
    Ok(Some(
        fields.next().context("Release blob missing")?.to_owned(),
    ))
}

fn definition(path: &Path, commit: &str) -> Result<Configuration> {
    let Some(script) = blob(path, commit, SCRIPT)? else {
        return Ok(Configuration::Missing);
    };
    let manifest_blob = blob(path, commit, MANIFEST)?;
    let manifest: Manifest = if let Some(id) = &manifest_blob {
        serde_json::from_str(&git_blob(path, id)?)?
    } else {
        Manifest::default()
    };
    manifest.validate().map_err(anyhow::Error::msg)?;
    Ok(Configuration::Ready(Definition {
        script,
        manifest_blob,
        manifest,
    }))
}

pub(crate) fn agent_workspace(spec: &WorkspaceSpec) -> Result<Workspace> {
    let checkout = Checkout {
        project: spec.project_id,
        branch: spec.base_branch.clone(),
        path: spec
            .setup
            .as_ref()
            .context("Project checkout is missing")?
            .repository_path
            .clone(),
    };
    let (path, base_commit) = checked_checkout(&checkout)?;
    Ok(Workspace {
        path: git_path(&path)?.into_owned(),
        branch: checkout.branch,
        base_commit,
    })
}

struct Process {
    child: Child,
    #[cfg(unix)]
    group: Option<i32>,
}

impl Drop for Process {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(group) = self.group {
            // Own process group, created as part of spawning the script below.
            unsafe {
                libc::kill(-group, libc::SIGKILL);
            }
        }
    }
}

impl Process {
    async fn cancel(&mut self) -> Result<()> {
        #[cfg(unix)]
        if let Some(group) = self.group.take() {
            unsafe {
                libc::kill(-group, libc::SIGKILL);
            }
        }
        #[cfg(windows)]
        if let Some(pid) = self.child.id() {
            let _ = tokio::time::timeout(
                Duration::from_secs(2),
                Command::from(factory_platform::background_command("taskkill"))
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .output(),
            )
            .await;
        }
        if self.child.try_wait()?.is_none() {
            self.child.kill().await?;
        }
        Ok(())
    }
}

fn prepare(job: &Job) -> Result<(PathBuf, String, bool, tempfile::NamedTempFile)> {
    let (path, commit) = checked_checkout(&job.checkout)?;
    ensure!(
        job.run
            .checkout_commit
            .as_ref()
            .is_none_or(|expected| expected == &commit),
        "Release checkout differs from the verified commit; refresh the release configuration"
    );
    ensure!(
        definition(&path, &commit)? == Configuration::Ready(job.definition.clone()),
        "Release configuration changed; confirm a new release"
    );
    let values = job
        .definition
        .manifest
        .attributes
        .iter()
        .map(|a| {
            (
                a.key.clone(),
                job.run
                    .attributes
                    .get(&a.key)
                    .cloned()
                    .unwrap_or(serde_json::Value::Null),
            )
        })
        .collect();
    ensure!(
        job.definition
            .manifest
            .values(values)
            .map_err(anyhow::Error::msg)?
            == job.run.attributes,
        "Release attribute values changed"
    );
    let script = git_blob(&path, &job.definition.script)?;
    let file = release_script(&path, &script)?;
    let dirty = !git(&path, &["status", "--porcelain", "-z"])?.is_empty();
    Ok((path, commit, dirty, file))
}

fn release_script(checkout: &Path, script: &str) -> Result<tempfile::NamedTempFile> {
    // Keep the script outside the checkout (including its clean-tree checks),
    // but on the same filesystem so Bash can open it with a relative path.
    let parent = checkout
        .parent()
        .context("Release checkout has no parent directory")?;
    let mut file = tempfile::Builder::new()
        .prefix("factory-release-")
        .suffix(".sh")
        .tempfile_in(parent)?;
    file.write_all(script.as_bytes())?;
    Ok(file)
}

fn release_command(checkout: &Path, file: &Path) -> Result<Command> {
    let parent = checkout
        .parent()
        .context("Release checkout has no parent directory")?;
    let relative = Path::new("..").join(file.strip_prefix(parent)?);
    // A native Windows C:/... path is not a Bash path (notably under WSL).
    // Relative arguments work with both Git Bash and WSL without translation.
    let mut command = Command::from(factory_platform::background_bash());
    command
        .arg("--")
        .arg(git_path(&relative)?.as_ref())
        .current_dir(checkout);
    Ok(command)
}

// bash.exe may be the Windows WSL launcher rather than Git Bash. WSL imports
// custom Windows environment variables only when WSLENV explicitly names them.
// Forward names, never values in argv or the temporary script; do not revive
// inherited Factory credentials removed by the release environment sanitizer.
#[cfg(any(windows, test))]
fn release_wslenv(command: &std::process::Command, inherited: &str) -> String {
    let overrides: Vec<_> = command
        .get_envs()
        .map(|(key, value)| (key.to_string_lossy().into_owned(), value.is_some()))
        .collect();
    let mut entries: Vec<String> = inherited
        .split(':')
        .filter(|entry| !entry.is_empty())
        .filter(|entry| {
            let name = entry.split('/').next().unwrap_or_default();
            !overrides
                .iter()
                .any(|(key, _)| key.eq_ignore_ascii_case(name))
        })
        .map(str::to_owned)
        .collect();
    for (key, present) in overrides {
        if present
            && (key.starts_with("FACTORY_RELEASE_")
                || key.starts_with("FACTORY_INPUT_")
                || key == "FACTORY_PROJECT_CACHE")
        {
            // Only the cache is a path. Secrets and attribute strings must not
            // undergo WSL path/list conversion, even if stale flags requested it.
            let flags = if matches!(
                key.as_str(),
                "FACTORY_PROJECT_CACHE" | "FACTORY_RELEASE_FAILURE_FILE"
            ) {
                "pu"
            } else {
                "u"
            };
            entries.push(format!("{key}/{flags}"));
        }
    }
    entries.join(":")
}

#[cfg(any(windows, test))]
fn forward_release_environment(command: &mut Command) {
    let inherited = std::env::var("WSLENV").unwrap_or_default();
    let forwarded = release_wslenv(command.as_std(), &inherited);
    command.env("WSLENV", forwarded);
}

async fn execute(
    client: &FactoryClient,
    runner: RunnerId,
    registration: RegistrationId,
    job: Job,
    cache_root: &Path,
) {
    let id = job.run.id;
    let report = |update| async move {
        report_reliably(
            &|update| async move {
                client
                    .update_release(runner, registration, id, &update)
                    .await
            },
            update,
            Duration::from_millis(250),
        )
        .await
    };
    let inspect = job.clone();
    let workspace_root = cache_root.to_owned();
    let result = async {
        let Some((job, cache)) = prepare_with_reports(&report, async {
            client
                .sync_git_tags(
                    job.run.project,
                    Some((runner, registration)),
                    &crate::project_sync::repo(cache_root, job.run.project)?,
                    git_bulk,
                )
                .await?;
            // The pre-upgrade Factory already pins the source commit. Its Runner
            // cache is sufficient; installing the server must not call new APIs.
            let job =
                crate::lifecycle::spawn_blocking(move || snapshot_job(&inspect, &workspace_root))
                    .await??;
            let cache = crate::project_checks::cache(cache_root, job.run.project)?;
            Ok((job, cache))
        })
        .await?
        else {
            return Ok(());
        };
        execute_inner_in(&job, report, Some(&cache)).await
    }
    .await;
    if let Err(error) = result {
        eprintln!("Release {id}: {error:#}");
        let log = format!("\nRelease failed: {error}\n");
        let _ = report(Update {
            log,
            finish: Some(Status::Failed),
            failure: Some(FailureKind::Infrastructure),
            ..Default::default()
        })
        .await;
    }
}

// Preparation is part of execution ownership, not a gap before its first
// heartbeat. Use the same reporting protocol and cancellation directives as
// script execution; never start preparation before admission is acknowledged.
async fn prepare_with_reports<T, F, Fut>(
    report: &F,
    preparation: impl std::future::Future<Output = Result<T>>,
) -> Result<Option<T>>
where
    F: Fn(Update) -> Fut,
    Fut: std::future::Future<Output = Result<Directive, factory_protocol::client::ClientError>>,
{
    tokio::pin!(preparation);
    let period = Duration::from_millis(500);
    let mut interval = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        match report(Update::default()).await? {
            Directive::Continue => {}
            Directive::Stop => return Ok(None),
            Directive::Cancel => {
                report(Update {
                    finish: Some(Status::Cancelled),
                    ..Default::default()
                })
                .await?;
                return Ok(None);
            }
        }
        tokio::select! {
            biased;
            // Even slow reports must give preparation a chance to progress.
            result = &mut preparation => return result.map(Some),
            _ = interval.tick() => {}
        }
    }
}

// Retry reports, never release execution. Keep one receipt ID and payload until
// acknowledged; the server commits that receipt atomically with the log append.
// Use the whole retry window even when a disconnected server fails immediately.
// The total deadline stays below the server's 45-second execution lease.
async fn report_reliably<F, Fut>(
    report: &F,
    mut update: Update,
    delay: Duration,
) -> Result<Directive, factory_protocol::client::ClientError>
where
    F: Fn(Update) -> Fut,
    Fut: std::future::Future<Output = Result<Directive, factory_protocol::client::ClientError>>,
{
    use factory_protocol::client::ClientError;
    update.report_id = Some(update.report_id.unwrap_or_else(RequestId::new));
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            match report(update.clone()).await {
                Err(error) if matches!(&error, ClientError::Transport(_) | ClientError::RequestTimeout)
                    || matches!(&error, ClientError::Http { status, .. } if status.is_server_error()) => {
                    tokio::time::sleep(delay).await;
                }
                result => return result,
            }
        }
    }).await.unwrap_or(Err(ClientError::RequestTimeout))
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/releases/support/execute_inner.rs"
));

async fn execute_inner_in<F, Fut>(job: &Job, report: F, cache: Option<&Path>) -> Result<()>
where
    F: Fn(Update) -> Fut,
    Fut: std::future::Future<Output = Result<Directive, factory_protocol::client::ClientError>>,
{
    let inspect = job.clone();
    let Some((path, commit, dirty, file)) = prepare_with_reports(&report, async {
        crate::lifecycle::spawn_blocking(move || prepare(&inspect)).await?
    })
    .await?
    else {
        return Ok(());
    };
    match report(Update {
        checkout: Some((commit.clone(), dirty)),
        ..Default::default()
    })
    .await?
    {
        Directive::Stop => return Ok(()),
        Directive::Cancel => {
            report(Update {
                finish: Some(Status::Cancelled),
                ..Default::default()
            })
            .await?;
            return Ok(());
        }
        Directive::Continue => {}
    }
    let checkout = job.checkout.clone();
    let current = crate::lifecycle::spawn_blocking(move || checked_checkout(&checkout)).await??;
    ensure!(
        current == (path.clone(), commit),
        "Checkout changed before script launch; start a new release"
    );
    let mut command = release_command(&path, file.path())?;
    let temp_root = cache
        .or_else(|| file.path().parent())
        .context("Release script has no parent")?;
    let mut failure_receipt = tempfile::NamedTempFile::new_in(temp_root)
        .context("Could not create failure receipt in release storage")?;
    failure_receipt.write_all(b"infrastructure\n")?;
    ensure!(
        job.script_inputs.len() == job.definition.manifest.inputs.len()
            && job
                .definition
                .manifest
                .inputs
                .iter()
                .all(|input| job.script_inputs.contains_key(&input.key)),
        "Release inputs are missing; refresh the configuration and start a new release"
    );
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy().to_ascii_uppercase();
        if name.starts_with("FACTORY_RELEASE_")
            || name.starts_with("FACTORY_INPUT_")
            || matches!(
                name.as_str(),
                "FACTORY_TOKEN" | "FACTORY_TOKEN_FILE" | "BASH_ENV" | "ENV"
            )
        {
            command.env_remove(key);
        }
    }
    command
        .env("FACTORY_RELEASE_ID", job.run.id.to_string())
        .env("FACTORY_RELEASE_RUNNER_ID", job.run.runner.to_string())
        .env(
            "FACTORY_RELEASE_FAILURE_FILE",
            git_path(failure_receipt.path())?.as_ref(),
        );
    if let Some(cache) = cache {
        command.env("FACTORY_PROJECT_CACHE", git_path(cache)?.as_ref());
    }
    for (key, value) in &job.run.attributes {
        command.env(
            format!("FACTORY_RELEASE_{key}"),
            value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string()),
        );
    }
    for (key, value) in &job.script_inputs {
        command.env(format!("FACTORY_INPUT_{key}"), value);
    }
    #[cfg(windows)]
    forward_release_environment(&mut command);
    #[cfg(unix)]
    command.process_group(0);
    let child = command
        .spawn()
        .context("Could not start Bash; install Bash on this runner")?;
    let mut process = Process {
        #[cfg(unix)]
        group: child.id().map(|id| id as i32),
        child,
    };
    let (tx, mut rx) = mpsc::channel(8);
    let out = crate::lifecycle::spawn(copy_output(
        process.child.stdout.take().unwrap(),
        tx.clone(),
    ));
    let err = crate::lifecycle::spawn(copy_output(process.child.stderr.take().unwrap(), tx));
    let _drain = Drain([out, err]);
    let mut interval = tokio::time::interval(Duration::from_millis(500));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut log = String::new();
    let mut status = None;
    let mut output_done = false;
    let mut finishing = None;
    loop {
        tokio::select! {
            piece = rx.recv(), if !output_done && log.len() < 24 * 1024 => {
                if let Some(piece) = piece { log.push_str(&piece); } else { output_done = true; }
            }
            result = process.child.wait(), if status.is_none() => {
                status = Some(result?);
                finishing = Some(tokio::time::Instant::now());
            }
            _ = interval.tick() => {
                if let Some(status) = status.filter(|_| output_done || finishing.is_some_and(|since| since.elapsed() > Duration::from_secs(2))) {
                    let finish = if status.success() { Status::Succeeded } else { Status::Failed };
                    log.push_str(&format!("\n{status}\n"));
                    let failure=(finish==Status::Failed).then(||FailureKind::from_receipt(
                        &std::fs::read_to_string(failure_receipt.path()).unwrap_or_default()));
                    if finish==Status::Succeeded {
                        let completed=job.clone();
                        match crate::lifecycle::spawn_blocking(move ||returns::record_completed(&completed)).await {
                            Ok(Ok(()))=>{},
                            result=>log.push_str(&format!("\nRelease-Ergebnis konnte noch nicht festgehalten werden: {result:?}. Die unabhängige Rückführung versucht es erneut; das Deployment wird nicht wiederholt.\n")),
                        }
                    }
                    report(Update { log, finish: Some(finish), failure, ..Default::default() }).await?;
                    return Ok(());
                }
                match report(Update { log: std::mem::take(&mut log), ..Default::default() }).await? {
                    Directive::Continue => {}
                    Directive::Stop => { process.cancel().await?; return Ok(()); }
                    Directive::Cancel => {
                        if status.is_none() {
                            status = process.child.try_wait()?;
                            if status.is_some() { finishing = Some(tokio::time::Instant::now()); }
                        }
                        if status.is_some() { continue; }
                        process.cancel().await?;
                        report(Update { log: "\nRelease cancelled; completed steps were not rolled back.\n".into(),
                            finish: Some(Status::Cancelled), ..Default::default() }).await?;
                        return Ok(());
                    }
                }
            }
        }
    }
}

struct Drain([crate::lifecycle::Task<()>; 2]);
impl Drop for Drain {
    fn drop(&mut self) {
        for task in &self.0 {
            task.abort();
        }
    }
}

async fn copy_output(mut pipe: impl AsyncRead + Unpin, tx: mpsc::Sender<String>) {
    let mut buf = [0; 4096];
    let mut tail = Vec::new();
    while let Ok(n) = pipe.read(&mut buf).await {
        if n == 0 {
            break;
        }
        tail.extend_from_slice(&buf[..n]);
        let mut end = tail.len();
        for i in (end.saturating_sub(3)..end).rev() {
            if std::str::from_utf8(&tail[i..])
                .is_err_and(|e| e.valid_up_to() == 0 && e.error_len().is_none())
            {
                end = i;
                break;
            }
        }
        if end > 0
            && tx
                .send(String::from_utf8_lossy(&tail[..end]).into_owned())
                .await
                .is_err()
        {
            return;
        }
        tail.drain(..end);
    }
    if !tail.is_empty() {
        let _ = tx.send(String::from_utf8_lossy(&tail).into_owned()).await;
    }
}

#[cfg(test)]
#[path = "../tests/unit/releases/script_tests.rs"]
mod script_tests;

#[cfg(test)]
#[path = "../tests/unit/releases/preparation_tests.rs"]
mod preparation_tests;

#[cfg(test)]
#[path = "../tests/unit/releases/reporting_tests.rs"]
mod reporting_tests;

#[cfg(all(test, unix))]
#[path = "../tests/unit/releases/tests.rs"]
mod tests;
