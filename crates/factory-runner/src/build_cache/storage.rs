use super::*;
use fs2::FileExt;
use std::{fs::OpenOptions, io};

const LOCKS: [&str; 3] = [".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock"];

pub(super) fn regular(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    true
}

pub(super) fn entries(path: &Path) -> Result<Vec<fs::DirEntry>> {
    match fs::read_dir(path) {
        Ok(entries) => Ok(entries.collect::<io::Result<_>>()?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn owned_directory(root: &Path, path: &Path) -> Result<Option<PathBuf>> {
    // Work in canonical long-path form, but reject links at every descendant
    // component before canonicalizing. In particular never traverse junctions.
    let root_plain = PathBuf::from(crate::workspace::git_path(root)?.as_ref());
    let path_plain = PathBuf::from(crate::workspace::git_path(path)?.as_ref());
    let Ok(relative) = path_plain.strip_prefix(&root_plain) else {
        return Ok(None);
    };
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return Ok(None);
    }
    let mut directory = root.to_path_buf();
    for component in relative.components() {
        directory.push(component);
        match fs::symlink_metadata(&directory) {
            Ok(metadata) if regular(&metadata) && metadata.is_dir() => {}
            Ok(_) => return Ok(None),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(Some(directory))
}

fn profile_directories(directory: &Path, depth: usize, profiles: &mut Vec<PathBuf>) -> Result<()> {
    if directory.join(".cargo-lock").is_file() {
        profiles.push(directory.to_path_buf());
        return Ok(());
    }
    if depth == 0 {
        return Ok(());
    }
    for entry in entries(directory)? {
        let metadata = fs::symlink_metadata(entry.path())?;
        if regular(&metadata) && metadata.is_dir() {
            profile_directories(&entry.path(), depth - 1, profiles)?;
        }
    }
    Ok(())
}

fn measure(directory: &Path, bytes: &mut u64, newest: &mut SystemTime) -> Result<()> {
    for entry in entries(directory)? {
        let metadata = fs::symlink_metadata(entry.path())?;
        if !regular(&metadata) {
            continue;
        }
        if metadata.is_dir() {
            measure(&entry.path(), bytes, newest)?;
        } else if !LOCKS.iter().any(|name| entry.file_name() == *name) {
            *bytes = bytes.saturating_add(metadata.len());
            *newest = (*newest).max(metadata.modified()?);
        }
    }
    Ok(())
}

pub(super) fn inspect(directory: &Path) -> Result<Option<Candidate>> {
    if !directory.join(".rustc_info.json").is_file()
        && !directory.join(".rustc-info.json").is_file()
        && !cargo_temp_cache(directory)
    {
        return Ok(None);
    }
    let mut profiles = Vec::new();
    profile_directories(directory, 2, &mut profiles)?;
    let mut bytes = 0;
    let mut used = SystemTime::UNIX_EPOCH;
    for profile in &profiles {
        measure(profile, &mut bytes, &mut used)?;
    }
    if bytes == 0 {
        return Ok(None);
    }
    if let Ok(metadata) = fs::metadata(directory.join(".last-used")) {
        used = used.max(metadata.modified()?);
    }
    let owner = match fs::read_to_string(directory.join(".worktree")) {
        Ok(owner) if Path::new(&owner).is_absolute() => Some(PathBuf::from(owner)),
        Ok(_) => return Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    Ok(Some(Candidate {
        directory: directory.to_path_buf(),
        profiles,
        bytes,
        used,
        owner,
        project_worktrees: Vec::new(),
    }))
}

fn cargo_temp_cache(directory: &Path) -> bool {
    ["debug", "release"]
        .iter()
        .any(|name| directory.join(name).join(".cargo-lock").is_file())
        && fs::read(directory.join("CACHEDIR.TAG"))
            .is_ok_and(|tag| tag.starts_with(b"Signature: 8a477f597d28d172789f06886806bc55"))
}

// Older shells shared TEMP. Only prune recognizable Cargo outputs, under
// the same locks as normal builds. Other temporary files have no owner here.
pub(super) fn cleanup_temp_builds(runtime: &Path, now: SystemTime) -> Result<u64> {
    let runtime = runtime.canonicalize()?;
    let Some(parent) = owned_directory(&runtime, &runtime.join("tmp/opencode"))? else {
        return Ok(0);
    };
    let mut removed = 0;
    for entry in entries(&parent)? {
        let metadata = entry.metadata()?;
        if !regular(&metadata) || !metadata.is_dir() || !cargo_temp_cache(&entry.path()) {
            continue;
        }
        if let Some(candidate) = inspect(&entry.path())? {
            if now.duration_since(candidate.used).unwrap_or_default() >= Policy::default().idle
                && prune(&candidate)?
            {
                removed += candidate.bytes;
            }
        }
    }
    Ok(removed)
}

fn remove(path: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    let directory_link = {
        use std::os::windows::fs::MetadataExt;
        // is_dir() is false for directory symlinks/junctions. Their native
        // directory attribute determines which unlink operation Windows needs.
        metadata.file_attributes() & 0x10 != 0 && !regular(&metadata)
    };
    #[cfg(not(windows))]
    let directory_link = false;
    if metadata.is_dir() && regular(&metadata) {
        for entry in entries(path)? {
            remove(&entry.path())?;
        }
        fs::remove_dir(path)?;
    } else if directory_link {
        // A Windows directory junction is unlinked, never traversed.
        fs::remove_dir(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub(super) fn prune(candidate: &Candidate) -> Result<bool> {
    let metadata = fs::symlink_metadata(&candidate.directory)?;
    if !regular(&metadata) || candidate.directory.canonicalize()? != candidate.directory {
        return Ok(false);
    }
    let mut locks = Vec::new();
    for profile in &candidate.profiles {
        if owned_directory(&candidate.directory, profile)?.is_none() {
            return Ok(false);
        }
        for name in LOCKS {
            let path = profile.join(name);
            if fs::symlink_metadata(&path).is_ok_and(|metadata| !regular(&metadata)) {
                return Ok(false);
            }
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(path)?;
            match FileExt::try_lock_exclusive(&file) {
                Ok(()) => locks.push(file),
                Err(error)
                    if error.kind() == io::ErrorKind::WouldBlock
                        || error.raw_os_error() == fs2::lock_contended_error().raw_os_error() =>
                {
                    return Ok(false)
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
    // A shell may have reused the cache since discovery. Never act on the old
    // size/age snapshot, even after successfully acquiring Cargo's locks.
    let Some(current) = inspect(&candidate.directory)? else {
        return Ok(false);
    };
    if current.used != candidate.used
        || current.bytes != candidate.bytes
        || current.owner != candidate.owner
    {
        return Ok(false);
    }
    for profile in &candidate.profiles {
        for entry in entries(profile)? {
            if !LOCKS.iter().any(|name| entry.file_name() == *name) {
                remove(&entry.path()).with_context(|| {
                    format!(
                        "Cannot remove Rust build output: {}",
                        entry.path().display()
                    )
                })?;
            }
        }
    }
    // Keep the lock files AND their parent directories. Unlinking a locked
    // inode would let a concurrent Cargo acquire a different lock at that path.
    drop(locks);
    Ok(true)
}
