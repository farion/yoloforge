//! Opportunistic native object transfer between registered paths on this host.
//! Only the exact Factory-approved commit is fetched, never local work or tags.
use crate::checkout;
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::Path;

/// Short-lived project hint or an in-flight download of one exact commit.
pub struct FetchLock(File, Option<std::path::PathBuf>);

impl Drop for FetchLock {
    fn drop(&mut self) {
        // Waiters already have a handle to this file. Remove the name before
        // unlocking, so an unrelated future transfer never inherits the lock.
        if let Some(path) = &self.1 {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl FetchLock {
    fn directory() -> anyhow::Result<std::path::PathBuf> {
        let dirs = directories::ProjectDirs::from("de", "yoloforge", "YoloForge")
            .ok_or_else(|| anyhow::anyhow!("Lokales Cache-Verzeichnis fehlt"))?;
        let root = dirs.cache_dir().join("fetch");
        std::fs::create_dir_all(&root)?;
        Ok(root)
    }

    pub fn acquire(project: factory_core::ProjectId) -> anyhow::Result<Self> {
        Self::open(&Self::directory()?.join(format!("{project}.lock")))
    }

    /// Only call on a blocking worker, with a bounded wait at the caller.
    pub fn download(project: factory_core::ProjectId, oid: &str) -> anyhow::Result<Self> {
        anyhow::ensure!(factory_core::valid_git_oid(oid), "Invalid commit");
        Self::join(&Self::directory()?.join(format!("{project}-{oid}.lock")))
    }

    fn join(path: &Path) -> anyhow::Result<Self> {
        let file = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        Self::join_file(path, file)
    }

    fn join_file(path: &Path, file: File) -> anyhow::Result<Self> {
        match file.try_lock() {
            Ok(()) => Ok(Self(file, Some(path.to_owned()))),
            Err(std::fs::TryLockError::WouldBlock) => {
                file.lock()?;
                Ok(Self(file, None))
            }
            Err(error) => Err(error.into()),
        }
    }

    fn open(path: &Path) -> anyhow::Result<Self> {
        let file = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        file.try_lock()?;
        Ok(Self(file, None))
    }

    pub fn fetch_local(&mut self, destination: &str, sources: &[String], oid: &str) -> bool {
        let mut previous = String::new();
        if self.0.rewind().is_ok()
            && Read::by_ref(&mut self.0)
                .take(65536)
                .read_to_string(&mut previous)
                .is_ok()
        {
            if let Some(path) = previous
                .strip_prefix(oid)
                .and_then(|s| s.strip_prefix('\n'))
            {
                if fetch_confirmed(destination, &[path.to_owned()], oid) {
                    return true;
                }
            }
        }
        fetch_confirmed(destination, sources, oid)
    }

    pub fn downloaded(&mut self, destination: &str, oid: &str) -> std::io::Result<()> {
        self.0.rewind()?;
        self.0.set_len(0)?;
        write!(self.0, "{oid}\n{destination}")
    }
}

pub fn fetch_confirmed(destination: &str, sources: &[String], oid: &str) -> bool {
    if !factory_core::valid_git_oid(oid) {
        return false;
    }
    for source in sources {
        let raw = source.to_ascii_lowercase();
        if raw.starts_with("\\\\") && !raw.starts_with("\\\\?\\") || raw.starts_with("\\\\?\\unc\\")
        {
            continue;
        }
        let path = Path::new(source);
        if source == destination || !path.is_absolute() || !path.is_dir() {
            continue;
        }
        let Ok(path) = path.canonicalize() else {
            continue;
        };
        let raw = path.to_string_lossy().to_ascii_lowercase();
        if raw.starts_with("\\\\") && !raw.starts_with("\\\\?\\") || raw.starts_with("\\\\?\\unc\\")
        {
            continue;
        }
        let Some(raw) = path.to_str() else { continue };
        if !checkout::contains(raw, oid) {
            continue;
        }
        let Ok(path) = crate::git_path(&path) else {
            continue;
        };
        let reference = format!("{oid}:refs/factory/commits/{oid}");
        if checkout::git(
            Path::new(destination),
            &[
                "-c",
                "protocol.allow=never",
                "-c",
                "protocol.file.allow=always",
                "fetch",
                "--atomic",
                "--no-tags",
                "--no-write-fetch-head",
                "--upload-pack=git-upload-pack",
                "--",
                path.as_ref(),
                &reference,
            ],
        )
        .is_ok()
            && checkout::contains(destination, oid)
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
#[path = "../tests/unit/checkout_local_tests.rs"]
mod tests;
