//! Native OS notifications only. Never fall back to a polling watcher.
use anyhow::{Context, Result};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};

pub struct FileChanges {
    watcher: RecommendedWatcher,
    watched: BTreeMap<PathBuf, RecursiveMode>,
    requested: Arc<Mutex<Vec<(PathBuf, bool)>>>,
    error: Arc<Mutex<Option<String>>>,
}

fn native_watcher(handler: impl notify::EventHandler) -> notify::Result<RecommendedWatcher> {
    #[cfg(any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        target_os = "ios",
        target_os = "windows",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        notify::recommended_watcher(handler)
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        target_os = "ios",
        target_os = "windows",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    )))]
    {
        let _ = handler;
        Err(notify::Error::generic(
            "Native Dateisystemüberwachung wird auf dieser Plattform nicht unterstützt",
        ))
    }
}

fn relevant(event: &Event, roots: &[(PathBuf, bool)]) -> bool {
    if !matches!(
        event.kind,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
    ) {
        return false;
    }
    event.paths.iter().any(|path| {
        roots.iter().any(|(root, metadata)| {
            let Ok(relative) = path.strip_prefix(root) else {
                return root.starts_with(path);
            };
            let parts = relative
                .components()
                .map(|p| p.as_os_str().to_string_lossy())
                .collect::<Vec<_>>();
            if parts.iter().any(|p| p.as_ref() == ".factory-sync.lock") {
                return false;
            }
            let git_parts = if *metadata {
                Some(parts.as_slice())
            } else if parts.first().is_some_and(|p| p.as_ref() == ".git") {
                Some(&parts[1..])
            } else {
                None
            };
            if let Some(parts) = git_parts {
                // Git's internal locks are housekeeping; tracked lockfiles such
                // as Cargo.lock and yarn.lock are ordinary user content.
                if parts.iter().any(|p| p.ends_with(".lock")) {
                    return false;
                }
                if parts.is_empty() {
                    return matches!(event.kind, EventKind::Create(_) | EventKind::Remove(_))
                        || !metadata
                            && matches!(
                                event.kind,
                                EventKind::Modify(notify::event::ModifyKind::Data(_))
                            );
                }
                return matches!(
                    parts[0].as_ref(),
                    "HEAD"
                        | "index"
                        | "packed-refs"
                        | "config"
                        | "shallow"
                        | "factory-local-sync-chats"
                ) || parts[0].as_ref() == "refs"
                    && parts
                        .get(1)
                        .is_none_or(|p| matches!(p.as_ref(), "heads" | "tags"));
            }
            true
        })
    })
}

impl FileChanges {
    pub fn new(changed: impl Fn() + Send + 'static) -> Result<Self> {
        let requested = Arc::new(Mutex::new(Vec::new()));
        let error = Arc::new(Mutex::new(None));
        let (roots, failures) = (requested.clone(), error.clone());
        let watcher = native_watcher(move |event: notify::Result<Event>| match event {
            Ok(event) if relevant(&event, &roots.lock().unwrap()) => changed(),
            Ok(_) => {}
            Err(failure) => {
                *failures.lock().unwrap() = Some(failure.to_string());
                changed();
            }
        })
        .context("Native Dateisystemüberwachung konnte nicht gestartet werden")?;
        Ok(Self {
            watcher,
            watched: BTreeMap::new(),
            requested,
            error,
        })
    }

    pub fn update(&mut self, roots: Vec<PathBuf>) -> Result<()> {
        let mut requested = roots
            .iter()
            .cloned()
            .map(|root| (root, false))
            .collect::<Vec<_>>();
        for root in &roots {
            let dotgit = root.join(".git");
            let gitdir = if dotgit.is_file() {
                let text = std::fs::read_to_string(&dotgit)
                    .with_context(|| format!("Git-Verknüpfung lesen: {}", dotgit.display()))?;
                let target = text
                    .trim()
                    .strip_prefix("gitdir:")
                    .context("Ungültige .git-Verknüpfung")?
                    .trim();
                Some(
                    root.join(target)
                        .canonicalize()
                        .context("Git-Verzeichnis der Arbeitskopie fehlt")?,
                )
            } else if dotgit.is_dir() {
                Some(dotgit.canonicalize()?)
            } else {
                None
            };
            if let Some(gitdir) = gitdir {
                if gitdir.join("commondir").is_file() {
                    let common = std::fs::read_to_string(gitdir.join("commondir"))?;
                    requested.push((gitdir.join(common.trim()).canonicalize()?, true));
                }
                requested.push((gitdir, true));
            }
        }
        let mut wanted = BTreeMap::new();
        let mut resolved = Vec::new();
        for (root, metadata) in &requested {
            let mut existing = root.as_path();
            while !existing.exists() {
                existing = existing
                    .parent()
                    .context("Kein erreichbares Elternverzeichnis für Dateisystemüberwachung")?;
            }
            // Watch a file's parent so removal/recreation (including atomic
            // replacement) remains observable. An inode/file-handle watch
            // would disappear after the first consumed diagnostic request.
            if existing.is_file() {
                existing = existing
                    .parent()
                    .context("Kein Elternverzeichnis für Dateiüberwachung")?;
            }
            // macOS reports real paths, so a root behind a symbolic link (/var) also needs that spelling.
            resolved.push((
                existing.canonicalize()?.join(root.strip_prefix(existing)?),
                *metadata,
            ));
            let mode = if existing == root {
                RecursiveMode::Recursive
            } else {
                RecursiveMode::NonRecursive
            };
            wanted
                .entry(existing.to_path_buf())
                .and_modify(|previous| {
                    if mode == RecursiveMode::Recursive {
                        *previous = mode;
                    }
                })
                .or_insert(mode);
        }
        requested.extend(resolved);
        *self.requested.lock().unwrap() = requested;
        let removed = self
            .watched
            .iter()
            .filter(|(path, mode)| wanted.get(*path) != Some(*mode))
            .map(|(path, _)| path.clone())
            .collect::<Vec<_>>();
        for path in removed {
            if let Err(error) = self.watcher.unwatch(&path) {
                // Native backends may already have removed a deleted directory.
                if !matches!(
                    error.kind,
                    notify::ErrorKind::WatchNotFound | notify::ErrorKind::PathNotFound
                ) {
                    return Err(error).with_context(|| {
                        format!("Dateisystemüberwachung beenden: {}", path.display())
                    });
                }
            }
            self.watched.remove(&path);
        }
        for (path, mode) in wanted {
            if self.watched.contains_key(&path) {
                continue;
            }
            self.watcher
                .watch(&path, mode)
                .with_context(|| format!("Dateisystemüberwachung starten: {}", path.display()))?;
            self.watched.insert(path, mode);
        }
        Ok(())
    }

    pub fn check(&self) -> Result<()> {
        if let Some(error) = self.error.lock().unwrap().take() {
            anyhow::bail!("Native Dateisystemüberwachung: {error}");
        }
        Ok(())
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/file_changes/support/native_changes_ignore_reads_and_git_housekeeping_but_keep_user_changes.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/file_changes/support/linked_worktree_git_directories_are_watched_without_git_processes.rs"));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/file_changes/support/native_file_write_delivers_a_change_without_a_poll_tick.rs"
));
