//! Short Windows storage names. The immutable owner file is published atomically;
//! concurrent allocators either see their own full identity or try the next slot.
use anyhow::{ensure, Context, Result};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

pub fn reserve(base: &Path, identity: &str) -> Result<String> {
    let prefix = identity.get(..8).context("Missing runner path identity")?;
    ensure!(
        prefix.bytes().all(|c| c.is_ascii_hexdigit()),
        "Invalid path identity"
    );
    let index = base.join(".ids");
    if !index.try_exists()? {
        crate::private_dir(&index)?;
    }
    ensure!(
        fs::symlink_metadata(&index)?.is_dir(),
        "Invalid runner path index"
    );
    for slot in 0u64.. {
        let name = if slot == 0 {
            prefix.to_owned()
        } else {
            format!("{prefix}-{slot:x}")
        };
        let owner = index.join(&name);
        match fs::read(&owner) {
            Ok(value) if value == identity.as_bytes() => return Ok(name),
            Ok(_) => continue,
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
        let mut file = tempfile::NamedTempFile::new_in(&index)?;
        file.write_all(identity.as_bytes())?;
        file.as_file().sync_all()?;
        match file.persist_noclobber(&owner) {
            Ok(_) => {
                crate::sync_dir(&index)?;
                return Ok(name);
            }
            Err(e) if e.error.kind() == ErrorKind::AlreadyExists => {
                if fs::read(owner)? == identity.as_bytes() {
                    return Ok(name);
                }
            }
            Err(e) => return Err(e.into()),
        }
    }
    unreachable!()
}

pub fn root(id: factory_core::RunnerId) -> Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA missing")?;
    let base = PathBuf::from(local).join("yf/r");
    ensure!(base.is_absolute(), "LOCALAPPDATA must be absolute");
    if !base.try_exists()? {
        fs::create_dir_all(base.parent().unwrap())?;
        crate::private_dir(&base)?;
    }
    Ok(base.join(reserve(&base, &id.to_string())?))
}

pub fn compact(root: &Path) -> bool {
    cfg!(windows) && root.parent().is_some_and(|p| p.ends_with("yf/r"))
}
