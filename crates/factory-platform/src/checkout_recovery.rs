//! Recovery changes objects and derived metadata, never refs, index or files.
use anyhow::{Context, Result};
use std::path::Path;

#[derive(Debug)]
pub struct ObjectFailure(pub String);

impl std::fmt::Display for ObjectFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ObjectFailure {}

#[derive(Debug)]
pub struct RepairRequired;

impl std::fmt::Display for RepairRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "Automatische Git-Objektreparatur fehlgeschlagen; Integrator-Reparatur erforderlich",
        )
    }
}
impl std::error::Error for RepairRequired {}

pub fn object_failure(error: &anyhow::Error) -> bool {
    error.downcast_ref::<ObjectFailure>().is_some()
}

/// Git diagnostics are read with LC_ALL=C, including on Windows.
pub fn damaged_objects(diagnostic: &str) -> bool {
    let text = diagnostic.to_ascii_lowercase();
    [
        "bad object",
        "bad tree object",
        "not a valid commit name",
        "invalid object",
        "bad revision",
        "bad ref",
        "not a git repository",
        "invalid gitfile format",
        "unable to read tree",
        "unable to read sha1",
        "unable to read sha256",
        "missing blob",
        "missing tree",
        "missing commit",
        "object file",
        "alternate object",
        "unable to find all commit-graph files",
        "commit-graph chain",
        "could not parse object",
        "could not parse commit",
        "couldn't find remote ref",
        "not our ref",
        "did not send all necessary objects",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

pub fn damaged_graph(diagnostic: &str) -> bool {
    let text = diagnostic.to_ascii_lowercase();
    text.contains("unable to find all commit-graph files") || text.contains("commit-graph chain")
}

/// Used only after a failed sync, not on ordinary checkout observations.
pub fn verify(path: &str, head: &str) -> Result<()> {
    anyhow::ensure!(
        factory_core::valid_git_oid(head),
        "Ungültiger Factory-Stand"
    );
    let root = Path::new(path);
    let mut args = vec![
        "-c",
        "core.commitGraph=false",
        "rev-list",
        "--objects",
        "--missing=error",
        "--no-object-names",
        head,
    ];
    if super::checkout::current(path)?.is_some() {
        args.push("HEAD");
    }
    args.push("--");
    super::checkout::git(root, &args).context("Git-Objektbestand ist unvollständig")?;
    Ok(())
}

pub fn rebuild_graph(path: &str) -> Result<()> {
    let root = Path::new(path);
    // core.commitGraph=false also disables `commit-graph write`. Let Git
    // replace its chain natively; warnings about the old chain are expected
    // during the write, but the subsequent verification must be clean.
    let written = super::checkout::git_output(
        root,
        &[
            "-c",
            "core.commitGraph=true",
            "commit-graph",
            "write",
            "--reachable",
            "--split=replace",
        ],
    )?;
    anyhow::ensure!(
        written.status.success(),
        "Git-Commit-Graph konnte nicht neu aufgebaut werden: {}",
        String::from_utf8_lossy(&written.stderr).trim()
    );
    super::checkout::git(
        root,
        &["-c", "core.commitGraph=true", "commit-graph", "verify"],
    )
    .context("Neu aufgebauter Git-Commit-Graph ist fehlerhaft")?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/checkout_recovery.rs"]
mod tests;
