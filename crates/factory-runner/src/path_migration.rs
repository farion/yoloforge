//! Run under Journal's process lock, before workers or managed OpenCode start.
//! Persist the entire rename set before moving anything. Each move and each
//! metadata transaction is independently replayable after process termination.
use crate::{
    journal::Journal,
    managed_opencode::replace_private,
    paths,
    workspace::{git, git_path},
    Args,
};
use anyhow::{ensure, Context, Result};
use factory_core::{RunnerId, StreamId};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

mod references;
pub(crate) use references::References;

pub async fn open_journal(path: &Path, args: &Args) -> Result<Journal> {
    loop {
        let error = match Journal::open(path, &args.server, args.id) {
            Ok(journal) => return Ok(journal),
            Err(error) => error,
        };
        let busy = error
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| matches!(e.raw_os_error(), Some(32 | 33)))
            || error
                .downcast_ref::<rusqlite::Error>()
                .and_then(|e| e.sqlite_error_code())
                .is_some_and(|code| {
                    matches!(
                        code,
                        rusqlite::ErrorCode::DatabaseBusy
                            | rusqlite::ErrorCode::DatabaseLocked
                            | rusqlite::ErrorCode::CannotOpen
                    )
                });
        if !busy {
            return Err(error);
        }
        eprintln!(
            "Runner-Journal {}: {error:#}; erneuter Versuch in 5 Sekunden",
            path.display()
        );
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

pub async fn prepare(journal: &Journal, args: &mut Args) -> Result<fs::File> {
    let parent = journal
        .path()
        .parent()
        .context("Missing journal directory")?;
    let previous = std::env::var_os("YF_PREVIOUS_RUNNER_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| parent.to_owned());
    loop {
        let attempt = || -> Result<(PathBuf, fs::File)> {
            let root = factory_platform::runner_paths::root(args.id)?;
            factory_platform::private_dir(&root)?;
            let root = root.canonicalize()?;
            let configured = args.workspace_root.as_deref();
            let managed = if let Some(p) = configured {
                let path = git_path(p)?;
                let is_default = |base: &Path| -> Result<bool> {
                    Ok(path == git_path(&base.join("w"))?
                        || path == git_path(&base.join(format!("workspaces-{}", args.id)))?
                        || path == git_path(&base.join(format!("w-{}", args.id)))?)
                };
                path == git_path(&root)? || is_default(parent)? || is_default(&previous)?
            } else {
                true
            };
            let lock = migrate(journal, args.id, &root, parent, &previous, args, managed)?;
            Ok((
                if managed {
                    root
                } else {
                    configured.unwrap().to_owned()
                },
                lock,
            ))
        };
        match attempt() {
            Ok((root, lock)) => {
                args.workspace_root = Some(root);
                return Ok(lock);
            }
            Err(error) => {
                eprintln!("Runner-Pfadmigration: {error:#}; erneuter Versuch in 5 Sekunden");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Plan {
    moves: Vec<(PathBuf, PathBuf)>,
    empty: Vec<PathBuf>,
    mappings: Vec<(PathBuf, PathBuf)>,
    checkouts: Vec<PathBuf>,
    repositories: Vec<PathBuf>,
    directories: Vec<PathBuf>,
}

fn entries(path: &Path) -> Result<Vec<PathBuf>> {
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    ensure!(
        fs::symlink_metadata(path)?.is_dir(),
        "Not a managed directory: {}",
        path.display()
    );
    fs::read_dir(path)?.map(|e| Ok(e?.path())).collect()
}

fn leaf(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|n| n.to_str())
        .context("Non-UTF8 runner directory")
}

fn stream_key(name: &str) -> Option<String> {
    let (id, epoch) = if let Some((id, e)) = name.split_once("-epoch-") {
        (id, e.parse::<u64>().ok()?)
    } else if name.len() > 33 && name.as_bytes()[32] == b'e' {
        (name.get(..32)?, name.get(33..)?.parse().ok()?)
    } else {
        (name, 1)
    };
    let id: StreamId = id.parse().ok()?;
    Some(if epoch == 1 {
        id.to_string()
    } else {
        format!("{id}-epoch-{epoch}")
    })
}

impl Plan {
    fn add(&mut self, source: &Path, destination: &Path) -> Result<()> {
        ensure!(
            source != destination
                && !destination.try_exists()?
                && !self.moves.iter().any(|(_, to)| to == destination),
            "Migration target occupied: {}",
            destination.display()
        );
        let pair = (source.to_owned(), destination.to_owned());
        self.mappings.push(pair.clone());
        self.moves.push(pair);
        Ok(())
    }

    fn checkout(&mut self, root: &Path, source: &Path, target: &Path) -> Result<()> {
        ensure!(
            fs::symlink_metadata(source)?.is_dir(),
            "Checkout replaced: {}",
            source.display()
        );
        let inputs = source.join(crate::input_files::ROOT);
        if crate::input_files::owned(&inputs)? {
            for entry in entries(&inputs)? {
                if let Ok(id) = leaf(&entry)?.parse::<factory_core::CommandId>() {
                    let short = paths::name(root, id)?;
                    self.moves.push((entry.clone(), inputs.join(&short)));
                    self.mappings
                        .push((entry, target.join(crate::input_files::ROOT).join(short)));
                }
            }
        }
        self.checkouts.push(target.to_owned());
        self.add(source, target)
    }

    fn group(&mut self, root: &Path, source: &Path, target: &Path, category: &str) -> Result<()> {
        self.directories.push(target.to_owned());
        self.mappings.push((source.to_owned(), target.to_owned()));
        for item in entries(source)? {
            let raw = leaf(&item)?;
            let name = if category == ".build-cache"
                && raw.len() == 32
                && raw.bytes().all(|c| c.is_ascii_hexdigit())
            {
                paths::name(root, raw)?
            } else if let Ok(id) = raw.parse::<factory_core::CommandId>() {
                paths::name(root, id)?
            } else if category == ".checkpoint-inbox" && raw.ends_with(".bundle") {
                format!(
                    "{}.bundle",
                    paths::name(root, raw.trim_end_matches(".bundle"))?
                )
            } else {
                if category == "repos" && raw == "imports" {
                    self.group(root, &item, &target.join(raw), "imports")?;
                    continue;
                }
                self.add(&item, &target.join(raw))?;
                continue;
            };
            let destination = target.join(name);
            match category {
                ".project-main" | "release" => self.checkout(root, &item, &destination)?,
                ".project-releases" => self.group(root, &item, &destination, "release")?,
                ".repositories" | "imports" => self.group(root, &item, &destination, "repos")?,
                ".project-sync" | ".r" | ".checkpoint-repositories" | "repos" => {
                    self.repositories.push(destination.clone());
                    self.add(&item, &destination)?;
                }
                _ => self.add(&item, &destination)?,
            }
        }
        if source != target {
            self.empty.push(source.to_owned());
        }
        Ok(())
    }

    fn workspace(&mut self, root: &Path, source: &Path) -> Result<()> {
        self.mappings.push((source.to_owned(), root.to_owned()));
        for item in entries(source)? {
            let category = leaf(&item)?;
            if let Some(key) = stream_key(category) {
                self.checkout(root, &item, &paths::intent(root, &key)?)?;
            } else if matches!(
                category,
                ".project-main"
                    | ".project-sync"
                    | ".repositories"
                    | ".r"
                    | ".checkpoint-repositories"
                    | ".project-releases"
                    | ".checkpoints"
                    | ".checkpoint-inbox"
                    | ".build-cache"
                    | "project-automation"
            ) {
                self.group(root, &item, &paths::group(root, category), category)?;
            } else {
                self.add(&item, &root.join(category))?;
            }
        }
        self.empty.push(source.to_owned());
        Ok(())
    }

    fn discover(
        root: &Path,
        parent: &Path,
        previous: &Path,
        runner: RunnerId,
        managed: bool,
    ) -> Result<Self> {
        let mut plan = Self::default();
        if managed {
            let mut names = vec![format!("workspaces-{runner}"), format!("w-{runner}")];
            if parent == root || parent.ends_with(runner.to_string()) {
                names.push("w".to_string());
            }
            for name in names {
                let source = parent.join(name);
                if source.try_exists()? {
                    plan.workspace(root, &source)?;
                }
            }
            let cache = parent.join(".build-cache");
            if cache.try_exists()? && (parent == root || parent.ends_with(runner.to_string())) {
                plan.group(root, &cache, &root.join("b"), ".build-cache")?;
            }
        }
        let runtime = parent.join(format!("opencode-{runner}"));
        if runtime.try_exists()? {
            plan.add(&runtime, &root.join("o"))?;
        }
        if parent == root {
            let blobs = parent.join("archive-blobs");
            if blobs.try_exists()? {
                plan.group(root, &blobs, &root.join("h"), "archive-blobs")?;
            }
        }
        if previous != parent {
            for (from, to) in plan.mappings.clone() {
                plan.mappings
                    .push((previous.join(from.strip_prefix(parent)?), to));
            }
            plan.mappings.push((previous.to_owned(), root.to_owned()));
        }
        Ok(plan)
    }

    fn relocate(&self) -> Result<()> {
        for dir in &self.directories {
            fs::create_dir_all(dir)?;
            ensure!(
                dir.canonicalize()? == *dir,
                "Migration destination replaced: {}",
                dir.display()
            );
        }
        for (from, to) in &self.moves {
            if !from.try_exists()? {
                ensure!(
                    to.try_exists()?
                        || self
                            .mappings
                            .iter()
                            .any(|(old, new)| old == from && new.exists()),
                    "Missing migration source and target: {}",
                    from.display()
                );
                continue;
            }
            ensure!(
                !to.try_exists()?,
                "Migration target occupied: {}",
                to.display()
            );
            fs::create_dir_all(to.parent().unwrap())?;
            fs::rename(from, to)
                .with_context(|| format!("{} -> {}", from.display(), to.display()))?;
        }
        for dir in &self.empty {
            if dir.try_exists()? {
                fs::remove_dir(dir).with_context(|| dir.display().to_string())?;
            }
        }
        Ok(())
    }
}

fn migrate(
    journal: &Journal,
    runner: RunnerId,
    root: &Path,
    parent: &Path,
    previous: &Path,
    args: &Args,
    managed: bool,
) -> Result<fs::File> {
    // Keep this lock for the process lifetime: two command-line journals
    // can otherwise give the same runner concurrent access to its storage.
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join(".layout.lock"))?;
    fs2::FileExt::try_lock_exclusive(&lock)?;
    let pending = root.join(".relocate.json");
    let done = root.join(".layout-v1");
    if done.try_exists()? && !pending.try_exists()? {
        ensure!(
            fs::read_to_string(done)? == runner.to_string(),
            "Runner identity mismatch"
        );
        return Ok(lock);
    }
    let plan: Plan = if pending.try_exists()? {
        serde_json::from_slice(&fs::read(&pending)?)?
    } else {
        let mut plan = Plan::discover(root, parent, previous, runner, managed)?;
        if managed {
            // A crash between saving the workspace plan and `worktree add`
            // leaves no directory for disk discovery to find.
            let mut stmt = journal
                .db
                .prepare("SELECT stream_id,path FROM workspaces")?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (key, path) = row?;
                let path = PathBuf::from(path);
                let Some(dir) = path.parent() else { continue };
                if stream_key(leaf(&path)?).as_deref() == Some(key.as_str())
                    && plan
                        .mappings
                        .iter()
                        .any(|(old, new)| new == root && git_path(old).ok() == git_path(dir).ok())
                {
                    plan.mappings.push((path, paths::intent(root, &key)?));
                }
            }
        }
        replace_private(&pending, &serde_json::to_vec(&plan)?)?;
        factory_platform::sync_dir(root)?;
        plan
    };
    plan.relocate()?;
    let refs = references::References::new(&plan)?;
    refs.repair_git(&plan)?;
    if previous != parent {
        // Journal paths are canonical (verbatim on Windows), even when
        // the launcher passed an ordinary DOS path before the rename.
        let old = previous.join(journal.path().file_name().context("Missing journal name")?);
        let old = format!(r"\\?\{}", git_path(&old)?.replace('/', "\\"));
        let main = paths::group(root, ".project-main");
        for checkout in &plan.checkouts {
            if checkout.parent() == Some(&main) && checkout.join(".git").try_exists()? {
                let lock = factory_platform::checkout::lock(&git_path(checkout)?)?;
                factory_platform::checkout_claims::relocate_owner(
                    &lock,
                    &old,
                    &journal.path().to_string_lossy(),
                )?;
            }
        }
    }
    refs.runtime(root)?;
    for file in [
        args.managed_opencode.as_deref(),
        args.repositories.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        refs.config(file)?;
    }
    if let Some(settings) = args.managed_opencode.as_deref().filter(|p| p.is_file()) {
        let settings: serde_json::Value = serde_json::from_slice(&fs::read(settings)?)?;
        if let Some(config) = settings["config"].as_str().map(Path::new) {
            if config.try_exists()? && config.canonicalize()?.starts_with(root) {
                refs.config(config)?;
            }
        }
    }
    refs.journal(journal)?;
    refs.archives(journal)?;
    replace_private(&done, runner.to_string().as_bytes())?;
    fs::remove_file(pending)?;
    Ok(lock)
}

#[cfg(test)]
#[path = "../tests/unit/desktop_path_migration.rs"]
mod desktop_tests;
#[cfg(test)]
#[path = "../tests/unit/path_migration.rs"]
mod tests;
