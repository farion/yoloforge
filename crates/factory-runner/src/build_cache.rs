//! Bounded housekeeping of runner-owned Cargo outputs, never user checkouts.
use anyhow::{Context, Result};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

mod compiler;
mod storage;
pub(crate) use compiler::environment as compiler_environment;

const GIB: u64 = 1024 * 1024 * 1024;
const INTERVAL: Duration = Duration::from_secs(5 * 60);

struct Policy {
    budget: u64,
    reserve: u64,
    idle: Duration,
    retention: Duration,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            budget: 40 * GIB,
            reserve: 30 * GIB,
            idle: Duration::from_secs(15 * 60),
            retention: Duration::from_secs(7 * 24 * 60 * 60),
        }
    }
}

#[derive(Deserialize)]
struct Registration {
    cache: PathBuf,
    worktree: PathBuf,
}

struct Candidate {
    directory: PathBuf,
    profiles: Vec<PathBuf>,
    bytes: u64,
    used: SystemTime,
    owner: Option<PathBuf>,
    project_worktrees: Vec<PathBuf>,
}

fn registrations(registry: &Path, allowed: &Path) -> Result<BTreeMap<PathBuf, Vec<PathBuf>>> {
    let mut projects = BTreeMap::<_, Vec<_>>::new();
    for entry in storage::entries(registry)? {
        if entry.path().extension().is_none_or(|ext| ext != "json")
            || !storage::regular(&entry.metadata()?)
        {
            continue;
        }
        let registration: Registration = serde_json::from_slice(&fs::read(entry.path())?)
            .with_context(|| {
                format!(
                    "Invalid build-cache registration: {}",
                    entry.path().display()
                )
            })?;
        if !registration.worktree.is_absolute() {
            continue;
        }
        // A registration is not permission to delete an arbitrary external path.
        if let Some(cache) = storage::owned_directory(allowed, &registration.cache)? {
            projects
                .entry(cache)
                .or_default()
                .push(registration.worktree);
        }
    }
    Ok(projects)
}

fn discover(registry: &Path, allowed: &Path) -> Result<Vec<Candidate>> {
    let mut candidates = Vec::new();
    for (project, worktrees) in registrations(registry, allowed)? {
        // `cargo` contains legacy 64-digit keys; `c` contains current keys.
        for group in ["c", "cargo"] {
            let Some(parent) = storage::owned_directory(allowed, &project.join(group))? else {
                continue;
            };
            for entry in storage::entries(&parent)? {
                let name = entry.file_name();
                let Some(name) = name.to_str() else { continue };
                if !matches!(name.len(), 32 | 64)
                    || !name.bytes().all(|byte| byte.is_ascii_hexdigit())
                {
                    continue;
                }
                let Some(directory) = storage::owned_directory(allowed, &entry.path())? else {
                    continue;
                };
                if let Some(mut candidate) = storage::inspect(&directory)? {
                    candidate.project_worktrees = worktrees.clone();
                    candidates.push(candidate);
                }
            }
        }
    }
    Ok(candidates)
}

fn protected(candidate: &Candidate, active: &BTreeSet<PathBuf>) -> bool {
    match &candidate.owner {
        Some(owner) => active.contains(owner),
        // Older generations did not record their checkout. Be conservative
        // while any checkout of that project has an active runner command.
        None => candidate
            .project_worktrees
            .iter()
            .any(|path| active.contains(path)),
    }
}

fn sweep(
    registry: &Path,
    allowed: &Path,
    policy: &Policy,
    now: SystemTime,
    mut active: impl FnMut() -> Result<BTreeSet<PathBuf>>,
    mut available: impl FnMut() -> Result<u64>,
    mut prune: impl FnMut(&Candidate) -> Result<bool>,
) -> Result<u64> {
    let mut candidates = discover(registry, allowed)?;
    candidates.sort_by_key(|candidate| candidate.used);
    let mut total: u64 = candidates.iter().map(|candidate| candidate.bytes).sum();
    let mut removed = 0;
    let mut failures = Vec::new();
    for candidate in candidates {
        if protected(&candidate, &active()?) {
            continue;
        }
        let age = now.duration_since(candidate.used).unwrap_or_default();
        let orphan = candidate
            .owner
            .as_ref()
            .map(|owner| owner.try_exists().map(|exists| !exists))
            .transpose()?
            .unwrap_or(false);
        let expired = age >= policy.retention;
        let pressure = total > policy.budget || available()? < policy.reserve;
        if !orphan && !expired && !(pressure && age >= policy.idle) {
            continue;
        }
        match prune(&candidate) {
            Ok(true) => {
                total = total.saturating_sub(candidate.bytes);
                removed += candidate.bytes;
            }
            Ok(false) => {}
            Err(error) => failures.push(format!("{}: {error:#}", candidate.directory.display())),
        }
    }
    anyhow::ensure!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(removed)
}

fn workspace_streams(journal: &crate::Journal) -> Result<Vec<(PathBuf, factory_core::StreamId)>> {
    let mut statement = journal
        .db
        .prepare("SELECT path,stream_id FROM workspaces WHERE ready=1")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut workspaces = Vec::new();
    for row in rows {
        let (path, key) = row?;
        let Some((stream, _, _)) = crate::worktree_cleanup::identity(&format!("factory/{key}"))
        else {
            continue;
        };
        workspaces.push((
            PathBuf::from(crate::workspace::git_path(Path::new(&path))?.as_ref()),
            stream,
        ));
    }
    Ok(workspaces)
}

fn active_worktrees(journal: &crate::Journal) -> Result<BTreeSet<PathBuf>> {
    Ok(workspace_streams(journal)?
        .into_iter()
        .filter_map(|(path, stream)| journal.stream_is_claimed(stream).then_some(path))
        .collect())
}

fn prune_claimed(journal: &crate::Journal, candidate: &Candidate) -> Result<bool> {
    let mut claims = Vec::new();
    let mut streams = BTreeSet::new();
    for (path, stream) in workspace_streams(journal)? {
        let owns_cache = candidate
            .owner
            .as_ref()
            .map(|owner| owner == &path)
            .unwrap_or_else(|| candidate.project_worktrees.contains(&path));
        if owns_cache && streams.insert(stream) {
            // Reuse the runner's checkout/session exclusion to close the gap
            // between the activity snapshot and a newly admitted command.
            let Some(claim) = journal.claim(Some(stream), factory_core::CommandId::new()) else {
                return Ok(false);
            };
            claims.push(claim);
        }
    }
    let result = storage::prune(candidate);
    drop(claims);
    result
}

pub(crate) fn start(
    args: crate::Args,
    journal: crate::Journal,
    health: crate::health::Health,
) -> tokio::sync::oneshot::Sender<()> {
    let (stop, mut stopped) = tokio::sync::oneshot::channel();
    crate::spawn_maintenance(move || {
        tokio::runtime::Handle::current().block_on(async {
            let mut interval = tokio::time::interval(INTERVAL);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    biased;
                    _ = &mut stopped => break,
                    _ = interval.tick() => {}
                }
                if let Some(root) = args.workspace_root.as_deref() {
                    let result = crate::worktree_cleanup::cleanup_previous_outputs(root);
                    if let Err(error) = health.deferred("Intent output cleanup", result) {
                        eprintln!("Intent output cleanup: {error:#}");
                    }
                }
                let result = maintain(&args, &journal);
                if let Err(error) = health.deferred("Rust build-cache cleanup", result) {
                    eprintln!("Rust build-cache cleanup: {error:#}");
                }
            }
        });
    });
    stop
}

fn maintain(args: &crate::Args, journal: &crate::Journal) -> Result<()> {
    if args.managed_opencode.is_none() {
        return Ok(());
    }
    let Some(registration) = args.opencode_registration.as_deref() else {
        return Ok(());
    };
    let Some(workspace) = args.workspace_root.as_deref() else {
        return Ok(());
    };
    let allowed = crate::managed_opencode::build_cache_root(workspace, args.id);
    if !allowed.try_exists()? {
        return Ok(());
    }
    let metadata = fs::symlink_metadata(&allowed)?;
    anyhow::ensure!(
        storage::regular(&metadata) && metadata.is_dir(),
        "Runner build-cache root was replaced by a link: {}",
        allowed.display()
    );
    let allowed = allowed.canonicalize()?;
    let runtime = registration
        .parent()
        .context("Missing OpenCode runtime directory")?;
    let registry = runtime.join("config/opencode/yoloforge-build-cache/worktrees");
    let mut removed = sweep(
        &registry,
        &allowed,
        &Policy::default(),
        SystemTime::now(),
        || active_worktrees(journal),
        || Ok(fs2::available_space(&allowed)?),
        |candidate| prune_claimed(journal, candidate),
    )?;
    if active_worktrees(journal)?.is_empty() {
        removed += storage::cleanup_temp_builds(runtime, SystemTime::now())?;
    }
    if removed > 0 {
        eprintln!(
            "Rust build-cache cleanup reclaimed {} MiB of build files",
            removed / (1024 * 1024)
        );
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/build_cache.rs"]
mod tests;
