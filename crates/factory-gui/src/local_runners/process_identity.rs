use super::*;

#[cfg(target_os = "linux")]
pub(super) fn process(pid: u32) -> Result<Process> {
    let root = PathBuf::from(format!("/proc/{pid}"));
    let stat = fs::read_to_string(root.join("stat"))?;
    Ok(Process {
        pid,
        boot: fs::read_to_string("/proc/sys/kernel/random/boot_id")?,
        started: start_ticks(&stat)?.into(),
        executable: {
            let path = fs::read_link(root.join("exe"))?;
            // A replaced on-disk binary does not change ownership of a surviving child.
            path.to_str()
                .and_then(|s| s.strip_suffix(" (deleted)"))
                .map(PathBuf::from)
                .unwrap_or(path)
        },
    })
}

#[cfg(target_os = "linux")]
pub(super) fn start_ticks(stat: &str) -> Result<&str> {
    // comm may contain spaces and parentheses. Field 22 is starttime.
    stat.rsplit_once(") ")
        .and_then(|(_, fields)| fields.split_whitespace().nth(19))
        .context(crate::tr!("Prozessidentität ist unvollständig"))
}

#[cfg(any(target_os = "linux", test))]
pub(super) fn arguments_match(arguments: &[String], runner: &LocalRunner, journal: &Path) -> bool {
    [
        ("--server", runner.server.clone()),
        ("--id", runner.id.to_string()),
        ("--journal", journal.display().to_string()),
    ]
    .iter()
    .all(|(key, value)| {
        arguments
            .windows(2)
            .any(|pair| pair[0] == *key && pair[1] == *value)
    })
}

#[cfg(target_os = "linux")]
pub(super) fn owns_process(identity: &Process, runner: &LocalRunner, journal: &Path) -> bool {
    if process(identity.pid).ok().as_ref() != Some(identity) {
        return false;
    }
    let Ok(bytes) = fs::read(format!("/proc/{}/cmdline", identity.pid)) else {
        return false;
    };
    let args: Vec<_> = bytes
        .split(|b| *b == 0)
        .filter(|b| !b.is_empty())
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .collect();
    arguments_match(&args, runner, journal)
}

pub(super) fn runner_executable() -> Result<PathBuf> {
    let path = crate::persistence::companion_binary("factory-runner")?;
    ensure!(
        path.is_file(),
        crate::tr!("factory-runner fehlt neben der GUI")
    );
    Ok(fs::canonicalize(path)?)
}

pub(super) fn find_process(runner: &LocalRunner, root: &Path) -> Result<Option<Process>> {
    if let Some(endpoint) = control_endpoint(runner, root)? {
        if endpoint.request("ping").is_ok() {
            return Ok(Some(Process {
                pid: endpoint.pid,
                boot: "control".into(),
                started: endpoint.secret,
                executable: runner_executable()?,
            }));
        }
    }
    #[cfg(target_os = "linux")]
    return legacy_find_process(runner, root);
    #[cfg(not(target_os = "linux"))]
    Ok(None)
}

pub(super) fn control_endpoint(
    runner: &LocalRunner,
    root: &Path,
) -> Result<Option<factory_platform::runner_control::Endpoint>> {
    let path = root.join("runner-control.json");
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    factory_platform::ensure_private(&path)?;
    let endpoint: factory_platform::runner_control::Endpoint = serde_json::from_slice(&bytes)?;
    ensure!(
        endpoint.runner == runner.id.to_string()
            && endpoint.server == runner.server
            && endpoint.journal == root.join("runner.sqlite3"),
        crate::tr!("Prozessidentität hat sich geändert; kein Prozess beendet")
    );
    Ok(Some(endpoint))
}

#[cfg(target_os = "linux")]
pub(super) fn legacy_find_process(runner: &LocalRunner, root: &Path) -> Result<Option<Process>> {
    let journal = root.join("runner.sqlite3");
    let record = root.join("runner-process.json");
    if record.exists() {
        let identity: Process = serde_json::from_slice(&fs::read(record)?)?;
        if owns_process(&identity, runner, &journal) {
            return Ok(Some(identity));
        }
    }
    // Also adopt surviving children after a crash between spawn and record write,
    // and the original built-in local runner from earlier GUI versions.
    let executable = runner_executable()?;
    let mut found = None;
    for entry in fs::read_dir("/proc")?.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(identity) = process(pid) else {
            continue;
        };
        if identity.executable == executable && owns_process(&identity, runner, &journal) {
            ensure!(
                found.is_none(),
                crate::tr!("Mehrere Prozesse für denselben lokalen Runner gefunden; keine Prozesse verändert")
            );
            found = Some(identity);
        }
    }
    if let Some(identity) = &found {
        atomic_json(&root.join("runner-process.json"), identity)?;
    }
    Ok(found)
}
