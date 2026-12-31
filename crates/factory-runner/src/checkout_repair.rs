//! Integrator access to an existing, possibly damaged Runner main checkout.
use anyhow::{ensure, Context, Result};
use factory_core::{RunnerCommand, Workspace};
use std::path::Path;

pub(crate) fn workspace(command: &RunnerCommand, root: &Path) -> Result<Workspace> {
    ensure!(
        factory_protocol::project_sync::is_checkout_repair(command),
        "Kein Checkout-Reparaturauftrag"
    );
    let spec = command
        .workspace_spec
        .as_ref()
        .context("Projektidentität fehlt")?;
    let root = root.canonicalize()?;
    let parent = crate::paths::group(&root, ".project-main");
    let path = crate::paths::main(&root, spec.project_id)?;
    ensure!(
        parent.canonicalize()? == parent && path.canonicalize()? == path && path.is_dir(),
        "Runner-Reparaturpfad fehlt oder wurde durch einen Link ersetzt"
    );
    // HEAD, alternates and .git may be the damaged parts being repaired. Do not
    // require working Git object access to start their Integrator.
    Ok(Workspace {
        path: factory_platform::git_path(&path)?.into_owned(),
        branch: spec.branch.clone(),
        base_commit: String::new(),
    })
}

pub(crate) fn verify_result(path: &str) -> Result<()> {
    use factory_platform::{checkout, checkout_recovery};
    let head = checkout::current(path)?
        .context("Integrator-Reparatur hat keinen lesbaren HEAD hergestellt")?;
    checkout::changes(path).context("Git-Status nach Integrator-Reparatur fehlgeschlagen")?;
    checkout_recovery::verify(path, &head)?;
    checkout_recovery::rebuild_graph(path)?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/checkout_repair.rs"]
mod tests;
