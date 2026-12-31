use super::*;

fn unpack_runtime(runtime: &[(&str, &[u8])], cache: &Path) -> Result<PathBuf> {
    let entries: Vec<_> = runtime
        .iter()
        .map(|(name, payload)| (*name, *payload, Sha256::digest(payload)))
        .collect();
    let mut fingerprint = Sha256::new();
    for (_, _, digest) in &entries {
        fingerprint.update(digest);
    }
    factory_platform::private_dir(cache)?;
    let destination = cache.join(format!("{:x}", fingerprint.finalize()));
    factory_platform::private_dir(&destination)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(destination.join("extract.lock"))?;
    lock.lock()?;
    for (name, payload, digest) in entries {
        let size = payload.len() as u64;
        let path = destination.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        let present = factory_platform::is_executable(&path);
        if present && factory_platform::ensure_private(&path).is_ok() {
            let mut existing = fs::File::open(&path)?;
            let mut hash = Sha256::new();
            if existing.metadata()?.len() == size
                && std::io::copy(&mut existing, &mut hash)? == size
                && hash.finalize() == digest
            {
                continue;
            }
        }
        let mut file = tempfile::NamedTempFile::new_in(&destination)?;
        file.write_all(payload)?;
        file.as_file().sync_all()?;
        factory_platform::set_private_executable(file.path())?;
        file.persist(&path)?;
    }
    Ok(destination)
}

pub(crate) fn verify_local_runtime(cache: &Path) -> Result<()> {
    ensure!(
        EMBEDDED_RUNTIME.len() == 3,
        "Keine eingebettete Factory-Laufzeit"
    );
    let directory = unpack_runtime(EMBEDDED_RUNTIME, cache)?;
    for (name, _) in EMBEDDED_RUNTIME {
        ensure!(
            std::process::Command::new(
                directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
            )
            .arg("--version")
            .status()?
            .success(),
            "{name} --version fehlgeschlagen"
        );
    }
    Ok(())
}

pub(crate) fn companion_binary(name: &str) -> Result<PathBuf> {
    static RUNTIME: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let gui = std::env::current_exe()?;
    if !EMBEDDED_RUNTIME.is_empty() {
        let mut cached = RUNTIME.lock().unwrap_or_else(|p| p.into_inner());
        if cached.is_none() {
            *cached = Some(unpack_runtime(
                EMBEDDED_RUNTIME,
                &data_dir()?.join("runtime"),
            )?);
        }
        let directory = cached.as_ref().expect("initialized runtime path");
        return Ok(directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)));
    }
    // Never execute Cargo outputs on Windows: the running image would prevent
    // Cargo from replacing it on the next build. Reuse immutable runtime copies
    // so an already running service can keep its version while a new one builds.
    let directory = gui
        .parent()
        .context(crate::tr!("Programmverzeichnis fehlt"))?;
    let source = directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    #[cfg(windows)]
    return development_companion(&source, name, &data_dir()?.join("runtime-development"));
    #[cfg(not(windows))]
    Ok(source)
}

#[cfg(any(windows, test))]
pub(super) fn development_companion(source: &Path, name: &str, cache: &Path) -> Result<PathBuf> {
    let payload = match fs::read(source) {
        Ok(payload) => payload,
        // Optional OpenCode can still use the override or managed download;
        // callers retain their existing error for missing required binaries.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(source.to_path_buf())
        }
        Err(error) => return Err(error.into()),
    };
    factory_platform::private_dir(cache)?;
    let directory = unpack_runtime(&[(name, &payload)], &cache.join(name))?;
    Ok(directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
}

/// Release packages use their included runtime. Cargo development builds can
/// still fall back to the existing explicit override or managed download.
pub(crate) fn configure_bundled_opencode(command: &mut std::process::Command) -> Result<()> {
    let binary = companion_binary("opencode")?;
    if binary.is_file() {
        command.env("FACTORY_OPENCODE_BIN", binary);
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/persistence/runtime.rs"]
mod tests;
