//! Optional Claude Code sidecar of the Factory itself, used by the Factory-Merger only.
use anyhow::{Context, Result};
use factory_agent_backend::Backend;
use std::path::Path;

/// Runtime files live next to the database, like the Factory-owned OpenCode (`<database>.claude-code/`).
/// shortcut: a sidecar that exits is not restarted; Merger runs then retry until factoryd restarts.
pub(crate) async fn start(sidecar: Option<&Path>, database: &Path) -> Result<(Option<tokio::process::Child>, Option<Backend>)> {
    let Some(sidecar) = sidecar else { return Ok((None, None)) };
    let mut directory = database.file_name().context("Factory database needs a filename")?.to_os_string();
    directory.push(".claude-code");
    let registration = database.with_file_name(directory).join("registration.json");
    let child = factory_agent_backend::launch::start(sidecar, 0, &registration).await?;
    let backend = Backend::from_registration(&registration)?;
    println!("Factory Claude Code sidecar ready for the Merger: {}", factory_agent_backend::AgentBackend::endpoint(&backend));
    Ok((Some(child), Some(backend)))
}
