//! Optional Claude Code sidecar of the Factory itself, used by the Factory-Merger only.
use anyhow::{Context, Result};
use factory_agent_backend::Backend;
use std::path::Path;

/// Runtime files live next to the database, like the Factory-owned OpenCode (`<database>.claude-code/`).
/// A failed start only disables Claude Code for the Merger; the Factory itself keeps running.
/// shortcut: a sidecar that exits is not restarted; Merger runs then retry until factoryd restarts.
pub(crate) async fn start(sidecar: Option<&Path>, database: &Path) -> Result<(Option<tokio::process::Child>, Option<Backend>)> {
    let Some(sidecar) = sidecar else { return Ok((None, None)) };
    match launch(sidecar, database).await {
        Ok((child, backend)) => {
            println!("Factory Claude Code sidecar ready for the Merger: {}", factory_agent_backend::AgentBackend::endpoint(&backend));
            Ok((Some(child), Some(backend)))
        }
        Err(error) => {
            eprintln!("Factory Claude Code sidecar not started; Merger runs on Claude Code models will fail: {error:#}");
            Ok((None, None))
        }
    }
}

async fn launch(sidecar: &Path, database: &Path) -> Result<(tokio::process::Child, Backend)> {
    let mut directory = database.file_name().context("Factory database needs a filename")?.to_os_string();
    directory.push(".claude-code");
    let root = database.with_file_name(directory);
    // The Merger journals no endpoint, so a fresh port avoids a clash with whatever took the old one.
    match std::fs::remove_file(root.join("port")) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    let registration = root.join("registration.json");
    let child = factory_agent_backend::launch::start(sidecar, 0, &registration).await?;
    Ok((child, Backend::from_registration(&registration)?))
}
