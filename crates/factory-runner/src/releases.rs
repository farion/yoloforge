use crate::workspace::{git, git_blob, git_bulk, git_path};
use anyhow::{Context, Result, ensure};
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
        let cache_root=cache_root.to_path_buf();
        self.0 = Some((
            registration,
            crate::lifecycle::spawn(listen(client, runner, registration,cache_root)),
        ));
        Ok(())
    }

    pub async fn stop(&mut self) -> Result<()> {
        if let Some((_, task)) = self.0.take() {
            task.abort();
            if let Err(error) = task.await {
                if !error.is_cancelled() { return Err(error.into()); }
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

async fn listen(client: FactoryClient, runner: RunnerId, registration: RegistrationId,cache_root:PathBuf) {
    // Both futures belong to the Listener's task, so reconnect/drop cancels
    // both. A long release/validation must never block Engineer publication.
    tokio::join!(
        publish_engineers(&client,runner,registration),
        listen_automation(&client,runner,registration,&cache_root),
        returns::maintain(&client,runner,registration,&cache_root),
    );
}

async fn publish_engineers(client: &FactoryClient, runner: RunnerId, registration: RegistrationId) {
    loop {
        if let Ok(checkouts) = client.release_checkouts(runner, registration).await {
            for checkout in &checkouts {
                if checkout.path == PROJECT_CHECKOUT { continue; }
                if let Ok(Some(command))=client.engineer_publication_for_checkout(runner,registration,checkout).await {
                    if let Err(error)=crate::project_checks::publish_engineer(client,runner,registration,checkout,command).await {
                        eprintln!("Project Engineer publication: {error:#}");
                        if let Err(report_error)=client.engineer_publication_error(runner,registration,checkout.project,
                            &factory_protocol::project_checks::PublicationError {command,error:format!("{error:#}")}).await {
                            eprintln!("Project Engineer publication error report: {report_error}");
                        }
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

async fn listen_automation(client: &FactoryClient, runner: RunnerId, registration: RegistrationId,cache_root:&Path) {
    loop {
        if let Ok(Some(job))=client.next_project_check(runner,registration).await {
            crate::project_checks::execute(client,runner,registration,job,cache_root).await;
            continue;
        }
        if let Ok(checkouts) = client.release_checkouts(runner, registration).await {
            let workspace_root = cache_root.to_path_buf();
            let observations = crate::lifecycle::spawn_blocking(move || {
                checkouts
                    .iter()
                    .filter(|c| c.path == PROJECT_CHECKOUT)
                    .filter_map(|c| {
                        let (path, commit) = checked_source(c, &workspace_root).ok()?;
                        let config = definition(&path, &commit).unwrap_or(Configuration::Invalid);
                        Some(Observation {
                            checkout: c.clone(),
                            configuration: config,
                            checks:factory_protocol::project_checks::Observation {
                                commit:commit.clone(),validation:blob(&path,&commit,factory_protocol::project_checks::SCRIPT).ok().flatten(),
                            },
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .await
            .unwrap_or_else(|error| {
                if error.is_panic() { std::panic::resume_unwind(error.into_panic()); }
                Vec::new()
            });
            match client
                .listen_for_release(runner, registration, &observations)
                .await
            {
                Ok(Some(job)) => execute(client, runner, registration, job,cache_root).await,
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
    let path = crate::project_sync::repo(workspace_root, checkout.project);
    ensure!(git(&path, &["rev-parse", "--is-bare-repository"])? == "true",
        "Release requires the Runner's project cache");
    let commit = crate::project_sync::tip(&path, &format!("refs/heads/{}", checkout.branch))
        .context("Confirmed project branch is not synchronized on this Runner yet")?;
    ensure!(crate::project_sync::tip(&path, "refs/factory/synced-base").as_ref() == Some(&commit),
        "Project synchronization is applying the confirmed branch; release discovery will retry");
    Ok((path, commit))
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
    ensure!(job.checkout.path == PROJECT_CHECKOUT, "Release requires a confirmed Factory project snapshot");
    // Admission pins the object, not the mutable branch or synchronization ref.
    // A concurrent integration may already have advanced both by dispatch time.
    let source = crate::project_sync::repo(workspace_root, job.checkout.project);
    let commit = job.run.checkout_commit.as_ref().context("Release has no pinned commit")?.clone();
    ensure!(git(&source, &["rev-parse", "--verify", &format!("{commit}^{{commit}}")])? == commit,
        "Pinned release commit is missing from the Runner project cache");
    ensure!(definition(&source, &commit)? == Configuration::Ready(job.definition.clone()),
        "Release configuration changed; confirm a new release");
    let releases = workspace_root.join(".project-releases");
    factory_platform::private_dir(&releases)?;
    let parent = releases.join(job.run.project.to_string());
    factory_platform::private_dir(&parent)?;
    let path = parent.join(job.run.id.to_string());
    ensure!(!path.exists(), "Release execution checkout already exists; inspect the previous execution before retrying");
    // Object copies, pack ingestion and full checkouts are bulk operations, not
    // five-second ref probes. Keep the existing bounded process-tree cleanup.
    bulk_git(&parent, &["clone", "--no-checkout", "--no-hardlinks", "--",
        git_path(&source)?.as_ref(), git_path(&path)?.as_ref()])?;
    // The pinned object can have become unreachable from the cloned branch refs.
    bulk_git(&path, &["fetch", "--no-tags", "--", git_path(&source)?.as_ref(), &commit])?;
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
    ensure!(job.run.checkout_commit.as_ref().is_none_or(|expected|expected==&commit),
        "Release checkout differs from the verified commit; refresh the release configuration");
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
    let parent = checkout.parent().context("Release checkout has no parent directory")?;
    let mut file = tempfile::Builder::new()
        .prefix("factory-release-")
        .suffix(".sh")
        .tempfile_in(parent)?;
    file.write_all(script.as_bytes())?;
    Ok(file)
}

fn release_command(checkout: &Path, file: &Path) -> Result<Command> {
    let parent = checkout.parent().context("Release checkout has no parent directory")?;
    let relative = Path::new("..").join(file.strip_prefix(parent)?);
    // A native Windows C:/... path is not a Bash path (notably under WSL).
    // Relative arguments work with both Git Bash and WSL without translation.
    let mut command = Command::from(factory_platform::background_bash());
    command.arg("--").arg(git_path(&relative)?.as_ref()).current_dir(checkout);
    Ok(command)
}

// bash.exe may be the Windows WSL launcher rather than Git Bash. WSL imports
// custom Windows environment variables only when WSLENV explicitly names them.
// Forward names, never values in argv or the temporary script; do not revive
// inherited Factory credentials removed by the release environment sanitizer.
#[cfg(any(windows, test))]
fn release_wslenv(command: &std::process::Command, inherited: &str) -> String {
    let overrides: Vec<_> = command.get_envs()
        .map(|(key, value)| (key.to_string_lossy().into_owned(), value.is_some()))
        .collect();
    let mut entries: Vec<String> = inherited.split(':')
        .filter(|entry| !entry.is_empty())
        .filter(|entry| {
            let name = entry.split('/').next().unwrap_or_default();
            !overrides.iter().any(|(key, _)| key.eq_ignore_ascii_case(name))
        })
        .map(str::to_owned)
        .collect();
    for (key, present) in overrides {
        if present && (key.starts_with("FACTORY_RELEASE_")
            || key.starts_with("FACTORY_INPUT_") || key == "FACTORY_PROJECT_CACHE")
        {
            // Only the cache is a path. Secrets and attribute strings must not
            // undergo WSL path/list conversion, even if stale flags requested it.
            let flags = if matches!(key.as_str(),"FACTORY_PROJECT_CACHE"|"FACTORY_RELEASE_FAILURE_FILE") { "pu" } else { "u" };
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

async fn execute(client: &FactoryClient, runner: RunnerId, registration: RegistrationId, job: Job,cache_root:&Path) {
    let id = job.run.id;
    let report = |update| async move {
        report_reliably(&|update| async move {
            client.update_release(runner, registration, id, &update).await
        }, update, Duration::from_millis(250)).await
    };
    let inspect = job.clone();
    let workspace_root = cache_root.to_owned();
    let result = async {
        // The pre-upgrade Factory already pins the source commit. Its Runner
        // cache is sufficient; installing the server must not call new APIs.
        let job = crate::lifecycle::spawn_blocking(move ||snapshot_job(&inspect,&workspace_root)).await??;
        let cache = crate::project_checks::cache(cache_root, job.run.project)?;
        execute_inner_in(&job, report, Some(&cache)).await
    }.await;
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

// Retry reports, never release execution. Keep one receipt ID and payload until
// acknowledged; the server commits that receipt atomically with the log append.
// The total deadline stays below the server's 45-second execution lease.
async fn report_reliably<F, Fut>(
    report: &F, mut update: Update, delay: Duration,
) -> Result<Directive, factory_protocol::client::ClientError>
where
    F: Fn(Update) -> Fut,
    Fut: std::future::Future<Output = Result<Directive, factory_protocol::client::ClientError>>,
{
    use factory_protocol::client::ClientError;
    update.report_id = Some(update.report_id.unwrap_or_else(RequestId::new));
    tokio::time::timeout(Duration::from_secs(30), async {
        for attempt in 0..3 {
            match report(update.clone()).await {
                Err(error) if attempt < 2 && (matches!(&error, ClientError::Transport)
                    || matches!(&error, ClientError::Http { status, .. } if status.is_server_error())) => {
                    tokio::time::sleep(delay).await;
                }
                result => return result,
            }
        }
        unreachable!()
    }).await.unwrap_or(Err(ClientError::Transport))
}

#[cfg(all(test, unix))]
async fn execute_inner<F,Fut>(job:&Job,report:F) -> Result<()>
where F:Fn(Update)->Fut,
    Fut:std::future::Future<Output=Result<Directive,factory_protocol::client::ClientError>> {
    execute_inner_in(job,report,None).await
}

async fn execute_inner_in<F, Fut>(job: &Job, report: F,cache:Option<&Path>) -> Result<()>
where
    F: Fn(Update) -> Fut,
    Fut: std::future::Future<Output = Result<Directive, factory_protocol::client::ClientError>>,
{
    let inspect = job.clone();
    let (path, commit, dirty, file) =
        crate::lifecycle::spawn_blocking(move || prepare(&inspect)).await??;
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
    let mut failure_receipt=tempfile::NamedTempFile::new()?;
    failure_receipt.write_all(b"infrastructure\n")?;
    ensure!(job.script_inputs.len() == job.definition.manifest.inputs.len()
        && job.definition.manifest.inputs.iter().all(|input| job.script_inputs.contains_key(&input.key)),
        "Release inputs are missing; refresh the configuration and start a new release");
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy().to_ascii_uppercase();
        if name.starts_with("FACTORY_RELEASE_") || name.starts_with("FACTORY_INPUT_")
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
        .env("FACTORY_RELEASE_FAILURE_FILE",git_path(failure_receipt.path())?.as_ref());
    if let Some(cache)=cache {command.env("FACTORY_PROJECT_CACHE",git_path(cache)?.as_ref());}
    for (key, value) in &job.run.attributes {
        command.env(
            format!("FACTORY_RELEASE_{key}"),
            value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string()),
        );
    }
    for (key, value) in &job.script_inputs { command.env(format!("FACTORY_INPUT_{key}"), value); }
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
mod script_tests {
    use super::*;

    #[test]
    fn release_wsl_environment_forwards_only_fresh_values_without_stale_flags() {
        let mut command = std::process::Command::new("bash");
        command
            .env("FACTORY_RELEASE_ID", "release-fixture")
            .env("FACTORY_RELEASE_RUNNER_ID", "runner-fixture")
            .env("FACTORY_RELEASE_DEPLOY_PLAY_INTERNAL", "true")
            .env("FACTORY_RELEASE_RESUME_TAG", "")
            .env("FACTORY_INPUT_ANDROID_PLAY_PUBLISHING", "private:\njson/value")
            .env("FACTORY_PROJECT_CACHE", "C:/cache with spaces")
            .env_remove("FACTORY_INPUT_OLD_SECRET")
            .env_remove("FACTORY_RELEASE_OLD_ATTRIBUTE")
            .env_remove("FACTORY_TOKEN")
            .env_remove("BASH_ENV")
            .env_remove("ENV");
        let forwarded = release_wslenv(&command,
            "CUSTOM/p:factory_release_id/lp:FACTORY_INPUT_ANDROID_PLAY_PUBLISHING/p:\
             FACTORY_INPUT_OLD_SECRET/u:FACTORY_RELEASE_OLD_ATTRIBUTE:FACTORY_TOKEN:\
             BASH_ENV:ENV::");
        let entries: Vec<_> = forwarded.split(':').collect();
        for expected in [
            "CUSTOM/p", "FACTORY_RELEASE_ID/u", "FACTORY_RELEASE_RUNNER_ID/u",
            "FACTORY_RELEASE_DEPLOY_PLAY_INTERNAL/u", "FACTORY_RELEASE_RESUME_TAG/u",
            "FACTORY_INPUT_ANDROID_PLAY_PUBLISHING/u", "FACTORY_PROJECT_CACHE/pu",
        ] {
            assert!(entries.contains(&expected), "{forwarded}");
        }
        assert_eq!(entries.len(), 7, "{forwarded}");
        assert!(!forwarded.contains("private"));
        assert_eq!(command.get_args().count(), 0, "Never put secrets in argv");
    }

    #[test]
    fn release_wsl_environment_also_supports_new_releases_without_inputs_or_cache() {
        let mut command = std::process::Command::new("bash");
        command.env("FACTORY_RELEASE_ID", "release").env("FACTORY_RELEASE_RUNNER_ID", "runner");
        assert_eq!(release_wslenv(&command, ""),
            "FACTORY_RELEASE_ID/u:FACTORY_RELEASE_RUNNER_ID/u");
        assert_eq!(release_wslenv(&std::process::Command::new("bash"), "CUSTOM/p"),
            "CUSTOM/p");
    }

    #[tokio::test]
    async fn release_bash_uses_relative_script_and_preserves_failures() {
        let directory = tempfile::tempdir().unwrap();
        let checkout = directory.path().join("checkout with spaces and 'quotes'");
        std::fs::create_dir(&checkout).unwrap();
        std::fs::write(checkout.join("checkout-marker"), "fixture").unwrap();
        for code in [0, 7] {
            let file = release_script(&checkout, &format!(
                "test -f checkout-marker || exit 99\n\
                 test \"$FACTORY_RELEASE_ID\" = fixture || exit 98\n\
                 test \"$FACTORY_RELEASE_RUNNER_ID\" = runner || exit 97\n\
                 test \"$FACTORY_RELEASE_DEPLOY_PLAY_INTERNAL\" = true || exit 96\n\
                 test \"$FACTORY_INPUT_CHANNEL\" = 'private: value/with spaces' || exit 95\n\
                 printf 'release fixture\\n'\nprintf 'diagnostic\\n' >&2\nexit {code}\n"
            )).unwrap();
            assert_eq!(std::fs::read_dir(&checkout).unwrap().count(), 1,
                "Release script must not dirty the checkout");
            let script_path = file.path().to_owned();
            let mut command = release_command(&checkout, &script_path).unwrap();
            command.env("FACTORY_RELEASE_ID", "fixture")
                .env("FACTORY_RELEASE_RUNNER_ID", "runner")
                .env("FACTORY_RELEASE_DEPLOY_PLAY_INTERNAL", "true")
                .env("FACTORY_INPUT_CHANNEL", "private: value/with spaces");
            forward_release_environment(&mut command);
            let expected = format!("../{}", script_path.file_name().unwrap().to_str().unwrap());
            assert_eq!(command.as_std().get_args().collect::<Vec<_>>(),
                vec![std::ffi::OsStr::new("--"), std::ffi::OsStr::new(&expected)]);
            assert_eq!(command.as_std().get_current_dir(), Some(checkout.as_path()));
            let output = command.stdin(Stdio::null()).output().await.unwrap();
            assert_eq!(output.status.code(), Some(code), "Bash stderr: {}",
                String::from_utf8_lossy(&output.stderr));
            assert_eq!(output.stdout, b"release fixture\n");
            assert_eq!(output.stderr, b"diagnostic\n");
            drop(file);
            assert!(!script_path.exists(), "Temporary release script must be removed");
        }
    }

    #[tokio::test]
    async fn release_bash_missing_script_fails_without_executing_checkout_script() {
        let directory = tempfile::tempdir().unwrap();
        let checkout = directory.path().join("checkout");
        std::fs::create_dir(&checkout).unwrap();
        let file = release_script(&checkout, "exit 0\n").unwrap();
        let script_path = file.path().to_owned();
        std::fs::write(checkout.join(script_path.file_name().unwrap()), "exit 0\n").unwrap();
        drop(file);
        let output = release_command(&checkout, &script_path).unwrap()
            .stdin(Stdio::null()).output().await.unwrap();
        assert!(!output.status.success());
        assert!(!output.stderr.is_empty());
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[tokio::test]
    async fn release_reporting_retries_transient_errors_with_one_receipt_and_payload() {
        use factory_protocol::client::ClientError;
        for directive in [Directive::Continue, Directive::Cancel, Directive::Stop] {
            let updates = Mutex::new(Vec::<Update>::new());
            let report = |update: Update| {
                let mut updates = updates.lock().unwrap();
                updates.push(update);
                std::future::ready(match updates.len() {
                    1 => Err(ClientError::Transport),
                    2 => Err(ClientError::Http {
                        status: reqwest::StatusCode::SERVICE_UNAVAILABLE,
                        code: None, current_revision: None,
                    }),
                    _ => Ok(directive),
                })
            };
            let input = Update {
                log: "retained output\n".into(),
                finish: Some(Status::Failed),
                ..Default::default()
            };
            assert_eq!(report_reliably(&report, input, Duration::ZERO).await.unwrap(), directive);
            let updates = updates.into_inner().unwrap();
            assert_eq!(updates.len(), 3);
            assert!(updates[0].report_id.is_some());
            for update in &updates {
                assert_eq!(update.report_id, updates[0].report_id);
                assert_eq!(update.log, "retained output\n");
                assert_eq!(update.finish, Some(Status::Failed));
            }
        }
    }

    #[tokio::test]
    async fn release_reporting_bounds_outages_and_does_not_retry_permanent_errors() {
        use factory_protocol::client::ClientError;
        for transient in [false, true] {
            let calls = Mutex::new(0);
            let report = |_: Update| {
                *calls.lock().unwrap() += 1;
                std::future::ready(Err(if transient { ClientError::Transport } else {
                    ClientError::Http { status: reqwest::StatusCode::FORBIDDEN,
                        code: None, current_revision: None }
                }))
            };
            assert!(report_reliably(&report, Update::default(), Duration::ZERO).await.is_err());
            assert_eq!(*calls.lock().unwrap(), if transient { 3 } else { 1 });
        }
    }

    #[tokio::test]
    async fn release_reporting_does_not_retry_invalid_response_payloads() {
        use factory_protocol::client::ClientError;
        let calls = Mutex::new(0);
        let report = |_: Update| {
            *calls.lock().unwrap() += 1;
            std::future::ready(Err(ClientError::InvalidResponse))
        };
        assert!(matches!(
            report_reliably(&report, Update::default(), Duration::ZERO).await,
            Err(ClientError::InvalidResponse)
        ));
        assert_eq!(*calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn releases_discover_and_execute_the_confirmed_snapshot_without_personal_files() {
        let dir = tempfile::tempdir().unwrap();
        let personal = dir.path().join("personal");
        std::fs::create_dir(&personal).unwrap();
        git(&personal, &["init", "-b", "main"]).unwrap();
        std::fs::create_dir(personal.join(".factory")).unwrap();
        std::fs::write(personal.join(SCRIPT),
            "test \"$(git symbolic-ref HEAD)\" = refs/heads/main\n\
             test ! -e personal-only\n\
             test -z \"$(git remote)\"\n\
             printf 'project snapshot\\n'\n").unwrap();
        git(&personal, &["add", "."]).unwrap();
        git(&personal, &["-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
            "commit", "-m", "Fixture"]).unwrap();
        let commit = git(&personal, &["rev-parse", "HEAD"]).unwrap();
        let project = ProjectId::new();
        let workspace = dir.path().join("workspaces");
        let source = crate::project_sync::repo(&workspace, project);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        git(dir.path(), &["clone", "--bare", "--", personal.to_str().unwrap(), source.to_str().unwrap()]).unwrap();
        let checkout = Checkout { project, branch: "main".into(), path: PROJECT_CHECKOUT.into() };
        assert!(checked_source(&checkout, &workspace).is_err(), "wait for synchronization acknowledgement");
        git(&source, &["update-ref", "refs/factory/synced-base", &commit]).unwrap();
        let (path, observed) = checked_source(&checkout, &workspace).unwrap();
        assert_eq!(observed, commit);
        let Configuration::Ready(definition) = definition(&path, &commit).unwrap() else { panic!("ready"); };
        std::fs::write(personal.join(SCRIPT), "exit 99\n").unwrap();
        std::fs::write(personal.join("personal-only"), "leave untouched").unwrap();
        let job = Job {
            run: Release {
                id: RequestId::new(), project, runner: RunnerId::new(), status: Status::Running,
                cancel_requested: false, started_unix_ms: 0, finished_unix_ms: None, script: definition.script.clone(),
                checkout_commit: Some(commit.clone()), checkout_dirty: None, tag: None, attributes: Values::new(),
            },
            checkout, definition, script_inputs: Default::default(),
        };
        let mut stale = job.clone();
        stale.run.checkout_commit = Some("a".repeat(40));
        assert!(snapshot_job(&stale, &workspace).is_err());
        stale = job.clone();
        stale.definition.script = "b".repeat(40);
        assert!(snapshot_job(&stale, &workspace).is_err());
        stale = job.clone();
        stale.definition.manifest_blob = Some("c".repeat(40));
        assert!(snapshot_job(&stale, &workspace).is_err(), "manifest blob is part of the execution pin");
        stale = job.clone();
        stale.definition.manifest.runner_selection = !stale.definition.manifest.runner_selection;
        assert!(snapshot_job(&stale, &workspace).is_err(), "manifest content must match the pinned commit too");
        let mut personal_source = job.clone();
        personal_source.checkout.path = personal.to_str().unwrap().into();
        assert!(snapshot_job(&personal_source, &workspace).is_err());
        // An integration after admission must not change or reject this release.
        // Neither the mutable branch nor the sync acknowledgement is its pin.
        git(&personal, &["add", SCRIPT]).unwrap();
        git(&personal, &["-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
            "commit", "-m", "Concurrent intent merge"]).unwrap();
        let next = git(&personal, &["rev-parse", "HEAD"]).unwrap();
        git(&source, &["fetch", "--", personal.to_str().unwrap(), "main:refs/heads/main"]).unwrap();
        git(&source,&["-c","user.name=Fixture","-c","user.email=fixture@example.invalid",
            "-c","tag.gpgsign=false","tag","-a","v1.2.3",&commit,"-m","original release tag"]).unwrap();
        let tag_object=git(&source,&["rev-parse","refs/tags/v1.2.3"]).unwrap();
        let mut bulk_operations = Vec::new();
        let resolved = snapshot_job_with_bulk_git(&job, &workspace, |path, args| {
            bulk_operations.push(args[0].to_owned());
            git_bulk(path, args)
        }).unwrap();
        assert_eq!(bulk_operations, ["clone", "fetch", "checkout"]);
        assert_eq!(git(Path::new(&resolved.checkout.path), &["rev-parse", "HEAD"]).unwrap(), commit);
        assert_eq!(git(Path::new(&resolved.checkout.path),&["rev-parse","refs/tags/v1.2.3"]).unwrap(),
            tag_object,"The release snapshot must preserve the Factory tag object despite newer main commits");
        assert_eq!(git(&source, &["rev-parse", "refs/heads/main"]).unwrap(), next);
        // Writes to a release branch cannot compete with the project target.
        std::fs::write(Path::new(&resolved.checkout.path).join("release-artifact"), "isolated").unwrap();
        assert!(!source.join("release-artifact").exists());
        std::fs::remove_file(Path::new(&resolved.checkout.path).join("release-artifact")).unwrap();
        let updates = Mutex::new(Vec::new());
        execute_inner(&resolved, |update| {
            updates.lock().unwrap().push(update);
            std::future::ready(Ok(Directive::Continue))
        }).await.unwrap();
        let updates = updates.into_inner().unwrap();
        assert_eq!(updates[0].checkout, Some((commit, false)));
        assert_eq!(updates.last().unwrap().finish, Some(Status::Succeeded));
        assert!(updates.iter().any(|u| u.log.contains("project snapshot")));
        assert!(snapshot_job(&job, &workspace).is_err(), "never overwrite an earlier release execution");
        assert!(Path::new(&resolved.checkout.path).is_dir(), "retain execution checkout");
        // A failed bulk operation must stop preparation without deleting its
        // checkout or allowing a retry to overwrite the previous execution.
        let mut failed = job.clone();
        failed.run.id = RequestId::new();
        let failed_path = workspace.join(".project-releases")
            .join(failed.run.project.to_string()).join(failed.run.id.to_string());
        let mut bulk_operations = Vec::new();
        let error = snapshot_job_with_bulk_git(&failed, &workspace, |path, args| {
            bulk_operations.push(args[0].to_owned());
            if args[0] == "fetch" {
                anyhow::bail!("injected bulk fetch failure");
            }
            git_bulk(path, args)
        }).err().expect("injected bulk fetch must fail");
        assert!(error.to_string().contains("injected bulk fetch failure"));
        assert_eq!(bulk_operations, ["clone", "fetch"]);
        assert!(failed_path.join(".git").is_dir());
        assert!(!failed_path.join(SCRIPT).exists(), "no checkout or release script after failure");
        assert!(snapshot_job(&failed, &workspace).is_err());
        assert!(failed_path.join(".git").is_dir(), "retain failed execution");
        assert_eq!(std::fs::read_to_string(personal.join(SCRIPT)).unwrap(), "exit 99\n");
        assert_eq!(std::fs::read_to_string(personal.join("personal-only")).unwrap(), "leave untouched");
    }

    #[tokio::test]
    async fn release_failure_classification_uses_the_receipt_not_console_output() {
        for (script,finish,failure) in [
            ("printf 'product\\n' > \"$FACTORY_RELEASE_FAILURE_FILE\"\nexit 7\n",
                Status::Failed,Some(FailureKind::Product)),
            ("printf 'product test failed\\n'\nexit 7\n",
                Status::Failed,Some(FailureKind::Infrastructure)),
            ("printf 'timeout\\n' > \"$FACTORY_RELEASE_FAILURE_FILE\"\nexit 7\n",
                Status::Failed,Some(FailureKind::Infrastructure)),
            ("printf 'product\\n' > \"$FACTORY_RELEASE_FAILURE_FILE\"\nexit 0\n",
                Status::Succeeded,None),
        ] {
            let dir=tempfile::tempdir().unwrap();
            let path=dir.path();
            git(path,&["init","-b","main"]).unwrap();
            std::fs::create_dir(path.join(".factory")).unwrap();
            std::fs::write(path.join(SCRIPT),script).unwrap();
            git(path,&["add",".factory"]).unwrap();
            git(path,&["-c","user.name=Fixture","-c","user.email=fixture@example.invalid",
                "commit","-m","Fixture"]).unwrap();
            let project=ProjectId::new();
            let checkout=Checkout {project,branch:"main".into(),path:path.to_str().unwrap().into()};
            let (_,commit)=checked_checkout(&checkout).unwrap();
            let Configuration::Ready(definition)=definition(path,&commit).unwrap() else {panic!("release script");};
            let job=Job {
                run:Release {
                    tag:None,id:RequestId::new(),project,runner:RunnerId::new(),status:Status::Running,
                    cancel_requested:false,started_unix_ms:0,finished_unix_ms:None,script:definition.script.clone(),
                    checkout_commit:None,checkout_dirty:None,attributes:Values::new(),
                },
                checkout,definition,script_inputs:Default::default(),
            };
            let updates=Mutex::new(Vec::<Update>::new());
            execute_inner(&job,|update| {
                updates.lock().unwrap().push(update);
                std::future::ready(Ok(Directive::Continue))
            }).await.unwrap();
            let updates=updates.into_inner().unwrap();
            let result=updates.last().unwrap();
            assert_eq!(result.finish,Some(finish),"{script}");
            assert_eq!(result.failure,failure,"{script}");
        }
    }

    #[tokio::test]
    async fn releases_run_committed_script_once_despite_transient_reporting_errors_in_dirty_checkout() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        git(path, &["init", "-b", "main"]).unwrap();
        std::fs::create_dir(path.join(".factory")).unwrap();
        std::fs::write(
            path.join(SCRIPT),
            "printf 'launched\\n' >> launches\nprintf '%s\\n' \"$FACTORY_RELEASE_NOTE\" \"$FACTORY_INPUT_CHANNEL\"\nprintf '%s\\n' stderr >&2\nsleep 1\n",
        )
        .unwrap();
        std::fs::write(
            path.join(MANIFEST),
            r#"{"attributes":[{"key":"NOTE","label":"Note","kind":"text","required":true}],"inputs":[{"key":"CHANNEL","kind":"value"}]}"#,
        )
        .unwrap();
        git(path, &["add", ".factory"]).unwrap();
        git(
            path,
            &[
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "commit",
                "-m",
                "Fixture",
            ],
        )
        .unwrap();
        std::fs::write(path.join(SCRIPT), "exit 99\n").unwrap();
        let project = ProjectId::new();
        let checkout = Checkout {
            project,
            branch: "main".into(),
            path: path.to_str().unwrap().into(),
        };
        let (_, commit) = checked_checkout(&checkout).unwrap();
        assert!(
            checked_checkout(&Checkout {
                branch: "other".into(),
                ..checkout.clone()
            })
            .is_err()
        );
        let Configuration::Ready(definition) = definition(path, &commit).unwrap() else {
            panic!("Expected a release script");
        };
        let literal = "$(touch not-executed)";
        let run = Release {
            tag: None,
            id: RequestId::new(),
            project,
            runner: RunnerId::new(),
            status: Status::Running,
            cancel_requested: false,
            started_unix_ms: 0,
            finished_unix_ms: None,
            script: definition.script.clone(),
            checkout_commit: None,
            checkout_dirty: None,
            attributes: Values::from([("NOTE".into(), serde_json::json!(literal))]),
        };
        let job = Job {
            run,
            checkout,
            definition,
            script_inputs: [("CHANNEL".into(), "$(touch also-not-executed)".into())].into(),
        };
        let updates = Mutex::new(Vec::<Update>::new());
        let attempts = Mutex::new(Vec::<Update>::new());
        let transport = |update: Update| {
            let mut attempts = attempts.lock().unwrap();
            attempts.push(update.clone());
            if attempts.len() % 2 == 1 {
                std::future::ready(Err(factory_protocol::client::ClientError::Transport))
            } else {
                updates.lock().unwrap().push(update);
                std::future::ready(Ok(Directive::Continue))
            }
        };
        execute_inner(&job, |update| {
            report_reliably(&transport, update, Duration::ZERO)
        })
        .await
        .unwrap();
        let attempts = attempts.into_inner().unwrap();
        assert_eq!(attempts.len() % 2, 0);
        for pair in attempts.chunks_exact(2) {
            assert!(pair[0].report_id.is_some());
            assert_eq!(pair[0].report_id, pair[1].report_id);
            assert_eq!(pair[0].log, pair[1].log);
            assert_eq!(pair[0].checkout, pair[1].checkout);
            assert_eq!(pair[0].finish, pair[1].finish);
        }
        assert_eq!(std::fs::read_to_string(path.join("launches")).unwrap(), "launched\n");
        let updates = updates.into_inner().unwrap();
        assert_eq!(updates[0].checkout, Some((commit, true)));
        assert!(updates.iter().any(|u| u.checkout.is_none() && u.finish.is_none()),
            "exercise a progress report while the release script is running");
        assert_eq!(updates.last().unwrap().finish, Some(Status::Succeeded));
        let log: String = updates.iter().map(|u| u.log.as_str()).collect();
        assert!(log.contains(literal) && log.contains("stderr"));
        assert!(log.contains("$(touch also-not-executed)"));
        assert!(!path.join("not-executed").exists());
        assert!(!path.join("also-not-executed").exists());
        assert_eq!(
            std::fs::read_to_string(path.join(SCRIPT)).unwrap(),
            "exit 99\n"
        );
    }
}
