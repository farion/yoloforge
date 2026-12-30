//! Cross-process protection against staging unfinished files, including
//! across Runner restarts. Never a lease on Git transport or fast-forward.
use crate::checkout::{self,CheckoutLock};
use anyhow::{Context,Result};
use std::{collections::BTreeSet,path::PathBuf};

fn file(lock: &CheckoutLock) -> Result<PathBuf> {
    let path=PathBuf::from(checkout::git(lock.path(),&["rev-parse","--git-path","factory-local-sync-chats"])?);
    Ok(if path.is_absolute() {path} else {lock.path().join(path)})
}

fn owners(lock: &CheckoutLock) -> Result<BTreeSet<String>> {
    let path=file(lock)?;
    match std::fs::read(&path) {
        Ok(bytes)=>serde_json::from_slice(&bytes).with_context(||format!("Chat-Checkout-Belegung lesen: {}",path.display())),
        Err(error) if error.kind()==std::io::ErrorKind::NotFound=>Ok(BTreeSet::new()),
        Err(error)=>Err(error).context("Chat-Checkout-Belegung lesen"),
    }
}

pub fn active(lock: &CheckoutLock) -> Result<bool> {Ok(!owners(lock)?.is_empty())}

/// Each Runner reconciles only its own resource claim from its authoritative
/// journal, never another owner's state or a timeout. No command data is copied.
pub fn reconcile(lock: &CheckoutLock, owner: &str, active: bool) -> Result<bool> {
    let mut owners=owners(lock)?;
    let changed=if active {owners.insert(owner.to_owned())} else {owners.remove(owner)};
    if changed {
        let path=file(lock)?;
        let mut temp=tempfile::NamedTempFile::new_in(path.parent().context("Git directory missing")?)?;
        serde_json::to_writer(temp.as_file_mut(),&owners)?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
    }
    Ok(!owners.is_empty())
}

#[cfg(test)]
#[path = "../tests/unit/checkout_claims_tests.rs"]
mod tests;
