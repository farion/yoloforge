use super::*;

pub(super) fn start(runner: &LocalRunner) -> Result<()> {
    start_instance(runner, None)
}

#[cfg(windows)]
fn relocate_idle_runner(root: &Path, target: &Path) -> Result<()> {
    // The catalog lock serializes launchers. Windows requires the child
    // handles closed before renaming their parent. Move journal, WAL, token
    // and workspaces as one directory before opening the new log and cwd.
    ensure!(
        runner_locks_released(root).context(RestoreDeferred)?,
        RestoreDeferred
    );
    ensure!(
        !target.try_exists()?,
        "Runner storage already exists: {}",
        target.display()
    );
    fs::rename(root, target)
        .with_context(|| format!("{} -> {}", root.display(), target.display()))
        .context(RestoreDeferred)
}

#[cfg(all(test, windows))]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/local_runners/relocate.rs"
));

pub(super) fn start_instance(runner: &LocalRunner, instance: Option<InstanceId>) -> Result<()> {
    let root = runner.root()?;
    private_dir(&root)?;
    let owned_factory = runner.server == crate::persistence::LOCAL_FACTORY_URL;
    if let Some(process) = find_process(runner, &root)? {
        ensure!(!owned_factory || crate::persistence::owns_local_runner(runner.id, process.pid),
            "Älterer lokaler Runner läuft noch. Bitte gezielt beenden; fremde Prozesse werden nicht verändert.");
        ensure!(
            instance.is_none(),
            crate::tr!("Runner wurde noch nicht vollständig beendet")
        );
        return Ok(());
    }
    ensure!(
        root.join("runner.token").is_file(),
        crate::tr!("Gespeicherter Runner-Zugang fehlt")
    );
    #[cfg(windows)]
    let root = if !runner.legacy && !factory_platform::runner_paths::compact(&root) {
        let target = factory_platform::runner_paths::root(runner.id)?;
        relocate_idle_runner(&root, &target)?;
        target
    } else {
        root
    };
    let managed = root.join("managed-opencode.json");
    if !managed.exists() {
        // Keep this endpoint stable across runner/GUI restarts for journal recovery.
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        atomic_json(
            &managed,
            &serde_json::json!({
                "port": port, "model_key_file": root.join("runner.token"),
            }),
        )?;
    }
    if owned_factory {
        migrate_builtin_model_key(&root, &managed)?;
    }
    let mut options = fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let log = options.open(root.join("factory-runner.log"))?;
    let mut command = Command::new(runner_executable()?);
    #[cfg(windows)]
    if !runner.legacy {
        command.env(
            "YF_PREVIOUS_RUNNER_ROOT",
            crate::persistence::data_dir()?
                .join("runners")
                .join(runner.id.to_string()),
        );
    }
    crate::persistence::configure_bundled_opencode(&mut command)?;
    if let Some(instance) = instance {
        command.args(["--instance-id", &instance.to_string()]);
    }
    if runner.restarting.is_some() {
        command.arg("--replace-managed-opencode");
    }
    command
        .args([
            "--server",
            &runner.server,
            "--id",
            &runner.id.to_string(),
            "--name",
            &runner.name,
            "--journal",
            &root.join("runner.sqlite3").display().to_string(),
            "--managed-opencode",
            &managed.display().to_string(),
            "--control-file",
            &root.join("runner-control.json").display().to_string(),
        ])
        .current_dir(&root)
        .env_remove("FACTORY_TOKEN")
        .env("FACTORY_TOKEN_FILE", root.join("runner.token"))
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000200); // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
    }
    if owned_factory {
        return crate::persistence::spawn_owned(runner.id.to_string(), &mut command);
    }
    let mut child = command
        .env_remove(factory_platform::GUI_LIFETIME_PIPE)
        .spawn()?;
    // Reap eventual exits but keep the runner independent of GUI lifetime.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

pub(super) async fn start_and_confirm(_client: &FactoryClient, runner: &LocalRunner) -> Result<()> {
    #[cfg(target_os = "linux")]
    if let Some(identity) = find_process(runner, &runner.root()?)? {
        if identity.boot != "control" {
            let bytes = fs::read(format!("/proc/{}/cmdline", identity.pid))?;
            let managed = bytes
                .split(|b| *b == 0)
                .any(|arg| arg == b"--managed-opencode");
            if !managed && runner.server != crate::persistence::LOCAL_FACTORY_URL {
                if _client.runner_work_status(runner.id).await?.busy {
                    return Err(ConfirmationPending(crate::tr!(
                        "Runner bearbeitet noch Aufträge. Die automatische OpenCode-Einrichtung wartet bis zum nächsten Verbinden."
                    ).into()).into());
                }
                stop(runner).await?;
            }
        }
    }
    let expected = if find_process(runner, &runner.root()?)?.is_none() {
        wait_for_runner_release(&runner.root()?).await?;
        let instance = InstanceId::new();
        start_instance(runner, Some(instance))?;
        Some(instance)
    } else {
        start(runner)?;
        None
    };
    confirm_start(runner, expected).await
}

pub(super) fn factory_temporarily_unavailable(error: &anyhow::Error) -> bool {
    match error.downcast_ref::<ClientError>() {
        Some(
            ClientError::Transport(_)
            | ClientError::RequestTimeout
            | ClientError::DesktopSnapshotTimeout,
        ) => true,
        Some(ClientError::Http { status, .. }) => {
            status.is_server_error() || status.as_u16() == 429
        }
        _ => false,
    }
}

pub(super) async fn confirm_start(
    runner: &LocalRunner,
    expected: Option<InstanceId>,
) -> Result<()> {
    let root = runner.root()?;
    let started = tokio::time::Instant::now();
    // Process replacement is confirmed locally, even while Factory is offline.
    let deadline = started + Duration::from_secs(15);
    loop {
        let running = find_process(runner, &root)?.is_some();
        if running && expected.is_none() {
            return Ok(());
        }
        if !running {
            if started.elapsed() < Duration::from_secs(2) {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
            bail!("{}", startup_diagnostic(&root, &runner.name));
        }
        if control_endpoint(runner, &root)?.is_some_and(|endpoint| {
            restart_confirmed(&endpoint, expected) && endpoint.request("ping").is_ok()
        }) {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    ensure!(
        find_process(runner, &root)?.is_some(),
        "{}",
        startup_diagnostic(&root, &runner.name)
    );
    bail!(
        "{}",
        crate::tr!(
        "Die lokale Runner-Steuerung hat die gestartete Instanz nach 15 Sekunden nicht bestätigt."
    )
    )
}

pub(super) fn startup_diagnostic(root: &Path, name: &str) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let path = root.join("factory-runner.log");
    let tail = (|| -> Result<String> {
        let mut file = fs::File::open(&path)?;
        let length = file.metadata()?.len();
        file.seek(SeekFrom::Start(length.saturating_sub(16 * 1024)))?;
        let mut bytes = vec![];
        file.take(16 * 1024).read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })();
    match tail {
        Ok(text) if !text.trim().is_empty() => crate::tr!(
            "{name} wurde beim Start beendet.\nProtokoll: {}\n\n{}",
            path.display(),
            text.trim(),
            name = name
        ),
        _ => crate::tr!(
            "{name} wurde beim Start beendet. Protokoll: {}",
            path.display(),
            name = name
        ),
    }
}

pub(super) async fn stop(runner: &LocalRunner) -> Result<()> {
    let root = runner.root()?;
    // An enrollment can be removed before its first local launch.
    if !root.try_exists()? {
        return Ok(());
    }
    if let Some(endpoint) = control_endpoint(runner, &root)? {
        if endpoint.request("ping").is_ok() {
            endpoint.request("stop")?;
            return wait_for_runner_release(&root).await;
        }
    }
    #[cfg(target_os = "linux")]
    return legacy_stop(runner).await;
    #[cfg(not(target_os = "linux"))]
    wait_for_runner_release(&root).await
}

#[cfg(target_os = "linux")]
pub(super) async fn legacy_stop(runner: &LocalRunner) -> Result<()> {
    let root = runner.root()?;
    let Some(identity) = find_process(runner, &root)? else {
        return Ok(());
    };
    // Pin the process before rechecking its identity. Never signal a recycled PID.
    use std::os::fd::{AsRawFd, FromRawFd};
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, identity.pid, 0) };
    if fd < 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            return Ok(());
        }
        return Err(error.into());
    }
    let fd = unsafe { std::os::fd::OwnedFd::from_raw_fd(fd as i32) };
    ensure!(
        owns_process(&identity, runner, &root.join("runner.sqlite3")),
        crate::tr!("Prozessidentität hat sich geändert; kein Prozess beendet")
    );
    let result = unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            fd.as_raw_fd(),
            libc::SIGTERM,
            std::ptr::null::<libc::siginfo_t>(),
            0,
        )
    };
    if result < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    for _ in 0..50 {
        if !owns_process(&identity, runner, &root.join("runner.sqlite3")) {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    Err(RestoreDeferred.into())
}
