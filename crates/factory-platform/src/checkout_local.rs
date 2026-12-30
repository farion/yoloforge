//! Opportunistic native object transfer between registered paths on this host.
//! Only the exact Factory-approved commit is fetched, never local work or tags.
use crate::checkout;
use std::path::Path;

pub fn fetch_confirmed(destination: &str, sources: &[String], oid: &str) -> bool {
    if !factory_core::valid_git_oid(oid) {return false;}
    for source in sources {
        let raw=source.to_ascii_lowercase();
        if raw.starts_with("\\\\") && !raw.starts_with("\\\\?\\") || raw.starts_with("\\\\?\\unc\\") {continue;}
        let path=Path::new(source);
        if source==destination || !path.is_absolute() || !path.is_dir() {continue;}
        let Ok(path)=path.canonicalize() else {continue};
        let raw=path.to_string_lossy().to_ascii_lowercase();
        if raw.starts_with("\\\\") && !raw.starts_with("\\\\?\\") || raw.starts_with("\\\\?\\unc\\") {continue;}
        let Some(raw)=path.to_str() else {continue};
        if !checkout::contains(raw,oid) {continue;}
        let Ok(path)=crate::git_path(&path) else {continue};
        let reference=format!("{oid}:refs/factory/commits/{oid}");
        if checkout::git(Path::new(destination),&["-c","protocol.allow=never",
            "-c","protocol.file.allow=always","fetch","--atomic","--no-tags","--no-write-fetch-head",
            "--upload-pack=git-upload-pack","--",path.as_ref(),&reference]).is_ok()
            && checkout::contains(destination,oid) {return true;}
    }
    false
}

#[cfg(test)]
#[path = "../tests/unit/checkout_local_tests.rs"]
mod tests;
