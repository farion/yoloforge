use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_protocol::{client::FactoryClient, project_checks as wire};
use std::{
    path::Path,
    process::Stdio,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
    sync::mpsc,
};

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/project_checks/support/engineer_history_uses_the_runner_scoped_route_and_registration.rs"));

pub(crate) fn cache(root: &Path, project: ProjectId) -> Result<std::path::PathBuf> {
    let base = crate::paths::group(root, "project-automation");
    factory_platform::private_dir(&base)?;
    let path = base.join(crate::paths::name(root, project)?);
    factory_platform::private_dir(&path)?;
    Ok(path)
}

async fn pipe<R: AsyncRead + Unpin>(mut reader: R, sender: mpsc::Sender<Vec<u8>>) {
    let mut buffer = [0; 8192];
    let mut pending = Vec::new();
    loop {
        match reader.read(&mut buffer).await {
            Ok(0) | Err(_) => {
                if !pending.is_empty() {
                    let _ = sender.send(pending).await;
                }
                break;
            }
            Ok(n) => {
                pending.extend_from_slice(&buffer[..n]);
                let ready = match std::str::from_utf8(&pending) {
                    Ok(_) => pending.len(),
                    Err(error) if error.error_len().is_none() => error.valid_up_to(),
                    Err(_) => pending.len(), // Non-text output remains visible via lossy decoding.
                };
                if ready > 0 {
                    let tail = pending.split_off(ready);
                    if sender
                        .send(std::mem::replace(&mut pending, tail))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
    }
}

async fn output_batch(receiver: &mut mpsc::Receiver<Vec<u8>>, first: Vec<u8>) -> String {
    let mut log = String::from_utf8_lossy(&first).into_owned();
    let deadline = tokio::time::Instant::now() + Duration::from_millis(250);
    // Each pipe read is at most 8 KiB. Leave room for UTF-8 lossy expansion
    // while staying below the existing 64 KiB update limit.
    while log.len() < 32 * 1024 {
        match tokio::time::timeout_at(deadline, receiver.recv()).await {
            Ok(Some(bytes)) => log.push_str(&String::from_utf8_lossy(&bytes)),
            _ => break,
        }
    }
    log
}

async fn report(
    client: &FactoryClient,
    runner: RunnerId,
    reg: RegistrationId,
    job: &wire::Job,
    update: &wire::Update,
) -> Result<()> {
    // Same offset and bytes are safe to retry after an acknowledgement is lost.
    let mut last_error = String::new();
    let update = wire::Update {
        lease_token: job.lease_token,
        ..update.clone()
    };
    for _ in 0..3 {
        match client
            .update_project_check(runner, reg, job.id, &update)
            .await
        {
            Ok(true) => return Ok(()),
            Ok(false) => {
                return Err(ValidationInterrupted(
                    "Factory rejected the validation lease; execution stopped".into(),
                )
                .into())
            }
            Err(error) => {
                last_error = format!("{error:#}");
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
    Err(ValidationInterrupted(format!("Factory did not acknowledge validation updates after three attempts: {last_error}; execution stopped")).into())
}

#[derive(Debug)]
struct ValidationInterrupted(String);
impl std::fmt::Display for ValidationInterrupted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ValidationInterrupted {}

fn execution_error(offset: u64, error: &anyhow::Error) -> wire::Update {
    let interrupted = error.downcast_ref::<ValidationInterrupted>().is_some();
    wire::Update {
        offset,
        log: format!("\nValidation execution error: {error:#}\n"),
        interrupted,
        exit_code: (!interrupted).then_some(2),
        script_error: !interrupted,
        ..Default::default()
    }
}

pub(crate) async fn execute(
    client: &FactoryClient,
    runner: RunnerId,
    reg: RegistrationId,
    job: wire::Job,
    cache_root: &Path,
) {
    let offset = Arc::new(AtomicU64::new(0));
    let mut heartbeat = {
        let (client, offset, job) = (client.clone(), offset.clone(), job.clone());
        crate::lifecycle::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                report(
                    &client,
                    runner,
                    reg,
                    &job,
                    &wire::Update {
                        offset: offset.load(Ordering::SeqCst),
                        ..Default::default()
                    },
                )
                .await?;
            }
            #[allow(unreachable_code)]
            Ok::<(), anyhow::Error>(())
        })
    };
    let result = tokio::select! {
        result=tokio::time::timeout(Duration::from_secs(75*60),run(client,runner,reg,&job,&offset,cache_root))=>
            result.unwrap_or_else(|_|Err(anyhow::anyhow!("Validation exceeded 75 minutes; Project Engineer repair required"))),
        heartbeat_result=&mut heartbeat=>Err(match heartbeat_result {
            Ok(Err(error))=>error,
            other=>ValidationInterrupted(format!("Validation heartbeat stopped: {other:?}; execution stopped")).into(),
        }),
    };
    heartbeat.abort();
    if let Err(error) = result {
        let _ = report(
            client,
            runner,
            reg,
            &job,
            &execution_error(offset.load(Ordering::SeqCst), &error),
        )
        .await;
    }
}

struct ProcessGroup(Option<u32>);
impl ProcessGroup {
    fn stop(&mut self) {
        if let Some(pid) = self.0.take() {
            #[cfg(unix)]
            unsafe {
                libc::kill(-(pid as i32), libc::SIGKILL);
            }
            #[cfg(windows)]
            let _ = factory_platform::background_command("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .spawn();
        }
    }
}
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        self.stop();
    }
}

fn validation_command(root: &Path) -> Command {
    let mut command = Command::from(factory_platform::background_bash());
    // Let the OS set cwd and pass the tracked relative script path to MSYS.
    command.arg("--").arg(wire::SCRIPT).current_dir(root);
    command
}

async fn run(
    client: &FactoryClient,
    runner: RunnerId,
    reg: RegistrationId,
    job: &wire::Job,
    offset: &AtomicU64,
    cache_root: &Path,
) -> Result<()> {
    if job.lease_token.is_some() {
        report(
            client,
            runner,
            reg,
            job,
            &wire::Update {
                preparing: true,
                ..Default::default()
            },
        )
        .await?;
    }
    let repository = crate::project_sync::repo(cache_root, job.project)?;
    crate::project_sync::init(&repository, &job.commit)?;
    if crate::project_sync::tip(&repository, &job.commit).is_none() {
        client
            .fetch_git_commit(job.project, Some((runner, reg)), &repository, &job.commit)
            .await
            .map_err(|error| {
                ValidationInterrupted(format!(
                    "Validation candidate transfer failed before script start: {error:#}"
                ))
            })?;
    }
    let oid = job.commit.clone();
    let workspace_root = cache_root.to_owned();
    let checkout =
        crate::lifecycle::spawn_blocking(move || prepare(&repository, &oid, &workspace_root))
            .await??;
    let root = checkout.directory.path().join("source");
    let script = root.join(wire::SCRIPT);
    let entry = crate::workspace::git(&root, &["ls-tree", "-z", &job.commit, "--", wire::SCRIPT])?;
    ensure!(
        entry.starts_with("100644 blob ") || entry.starts_with("100755 blob "),
        "Validation script must be an ordinary tracked file"
    );
    ensure!(
        script.is_file() && !script.is_symlink(),
        "Missing ordinary tracked .factory/validate.sh; Project Engineer setup required"
    );
    let mut command = validation_command(&root);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (name, _) in std::env::vars_os() {
        let name_upper = name.to_string_lossy().to_ascii_uppercase();
        if matches!(
            name_upper.as_str(),
            "FACTORY_TOKEN"
                | "FACTORY_TOKEN_FILE"
                | "BASH_ENV"
                | "ENV"
                | "DATABASE_URL"
                | "TEST_DATABASE_URL"
                | "FACTORY_TEST_DATABASE_URL"
                | "FACTORY_TEST_POSTGRES_URL"
                | "PGHOST"
                | "PGPORT"
                | "PGDATABASE"
                | "PGUSER"
                | "PGPASSWORD"
                | "PGSERVICE"
                | "GIT_DIR"
                | "GIT_WORK_TREE"
                | "GIT_INDEX_FILE"
                | "GIT_OBJECT_DIRECTORY"
                | "GIT_COMMON_DIR"
                | "GIT_ALTERNATE_OBJECT_DIRECTORIES"
        ) {
            command.env_remove(name);
        }
    }
    let cache = cache(cache_root, job.project)?;
    command
        .env("FACTORY_VALIDATION_COMMIT", &job.commit)
        .env("FACTORY_VALIDATION_RUNNER_ID", runner.to_string())
        .env("FACTORY_VALIDATION_ID", job.id.to_string())
        .env(
            "FACTORY_PROJECT_CACHE",
            crate::workspace::git_path(&cache)?.as_ref(),
        );
    #[cfg(unix)]
    command.process_group(0);
    // Admission is durable before execution. A lost acknowledgement is retried
    // with the same run, never by claiming or starting a second script.
    if job.lease_token.is_some() {
        report(
            client,
            runner,
            reg,
            job,
            &wire::Update {
                offset: offset.load(Ordering::SeqCst),
                script_started: true,
                ..Default::default()
            },
        )
        .await?;
    }
    let mut child = command
        .spawn()
        .context("Cannot start validation Bash interpreter")?;
    let mut group = ProcessGroup(child.id());
    let (sender, mut receiver) = mpsc::channel(16);
    let stdout = crate::lifecycle::spawn(pipe(
        child.stdout.take().context("Missing stdout")?,
        sender.clone(),
    ));
    let stderr =
        crate::lifecycle::spawn(pipe(child.stderr.take().context("Missing stderr")?, sender));
    let outcome=async {
        let mut finished=None;
        loop {
            let bytes=tokio::select! {
                status=child.wait(),if finished.is_none()=>{
                    finished=Some(status?);
                    group.stop();
                    continue;
                },
                bytes=receiver.recv()=>match bytes {Some(bytes)=>bytes,None=>break},
            };
            let log=output_batch(&mut receiver,bytes).await;
            report(client,runner,reg,job,&wire::Update {offset:offset.load(Ordering::SeqCst),
                log:log.clone(),..Default::default()}).await?;
            offset.fetch_add(log.len() as u64,Ordering::SeqCst);
        }
        stdout.await?;
        stderr.await?;
        let status=match finished {Some(status)=>status,None=>child.wait().await?};
        group.stop();
        if status.success() {
            let source=root.clone();let oid=job.commit.clone();
            crate::lifecycle::spawn_blocking(move || -> Result<()> {
                ensure!(crate::workspace::git(&source,&["rev-parse","HEAD"])?==oid,
                    "Validator changed its pinned commit");
                ensure!(crate::workspace::git(&source,&["diff","--name-only","HEAD","--"])?.is_empty(),
                    "Validator modified tracked source files; validation cannot authorize integration");
                Ok(())
            }).await??;
        }
        // A validator may explicitly use exit 2 for tooling/setup problems.
        // Other failures are diagnosed by the Engineer before code repair.
        report(client,runner,reg,job,&wire::Update {offset:offset.load(Ordering::SeqCst),
            exit_code:Some(status.code().unwrap_or(-1)),script_error:status.code()==Some(2),
            ..Default::default()}).await
    }.await;
    if outcome.is_err() {
        #[cfg(unix)]
        if let Some(pid) = child.id() {
            unsafe {
                libc::kill(-(pid as i32), libc::SIGKILL);
            }
        }
        let _ = child.kill().await;
    }
    outcome
}

struct ValidationCheckout {
    directory: tempfile::TempDir,
    repository: std::path::PathBuf,
}

impl Drop for ValidationCheckout {
    fn drop(&mut self) {
        let source = self.directory.path().join("source");
        if let Ok(path) = crate::workspace::git_path(&source) {
            if let Err(error) = crate::workspace::git_bulk(
                &self.repository,
                &["worktree", "remove", "--force", "--", path.as_ref()],
            ) {
                eprintln!("Validation worktree cleanup failed: {error:#}");
            }
        }
    }
}

fn prepare(repository: &Path, oid: &str, workspace_root: &Path) -> Result<ValidationCheckout> {
    ensure!(valid_git_oid(oid), "Invalid validation commit");
    // Validation materializes the entire candidate. Use configured runner
    // storage from the start; system temp may be a small RAM filesystem.
    let directory = tempfile::Builder::new()
        .prefix("factory-validation-")
        .tempdir_in(workspace_root)
        .with_context(|| {
            format!(
                "Cannot create validation directory in {}",
                workspace_root.display()
            )
        })?;
    let root = directory.path().join("source");
    crate::workspace::git_bulk(
        repository,
        &[
            "worktree",
            "add",
            "--detach",
            "--",
            crate::workspace::git_path(&root)?.as_ref(),
            oid,
        ],
    )?;
    let checkout = ValidationCheckout {
        directory,
        repository: repository.to_owned(),
    };
    ensure!(
        crate::workspace::git(&root, &["rev-parse", "HEAD"])? == oid,
        "Validation checkout differs from candidate"
    );
    Ok(checkout)
}

#[cfg(test)]
#[path = "../tests/unit/project_checks/tests.rs"]
mod tests;
