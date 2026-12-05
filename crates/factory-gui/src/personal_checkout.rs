use anyhow::{ensure, Context, Result};
use factory_core::{valid_git_oid, RunnerId};
use std::{path::{Path, PathBuf}, process::Command};

#[derive(Clone, Debug)]
pub(crate) struct Copy {
    pub runner: RunnerId,
    pub path: String,
    pub commits: Vec<(String, String)>,
    pub dirty: bool,
    pub at_factory_head: bool,
}

fn git(path: &Path, args: &[&str]) -> Result<String> {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os().filter(|(k,_)| k.to_string_lossy().starts_with("GIT_")) {
        command.env_remove(key);
    }
    let out = command.current_dir(path).env("GIT_OPTIONAL_LOCKS", "0")
        .args(["-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null"])
        .args(args).output()?;
    ensure!(out.status.success(), "Git-Arbeitskopie konnte nicht geprüft werden");
    Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
}

pub(crate) fn checked_copy(path: &str, head: &str) -> Result<PathBuf> {
    ensure!(valid_git_oid(head), "Bestätigter Factory-Commit fehlt");
    let path = Path::new(path);
    ensure!(path.is_absolute(), "Ein absoluter Pfad ist erforderlich");
    let path = path.canonicalize()?;
    ensure!(Path::new(&git(&path, &["rev-parse", "--show-toplevel"])?).canonicalize()? == path,
        "Pfad ist nicht die Wurzel der Arbeitskopie");
    git(&path, &["merge-base", head, "HEAD"]).context("Factory-Stand zuerst in die Arbeitskopie holen")?;
    Ok(path)
}

pub(crate) fn inspect(runner: RunnerId, path: String, head: &str) -> Result<Copy> {
    let checkout = checked_copy(&path, head)?;
    let log = git(&checkout, &["log", "--max-count=16", "--format=%H%x09%s", &format!("{head}..HEAD"), "--"])?;
    let commits = log.lines().filter_map(|line| line.split_once('\t'))
        .filter(|(oid,_)| valid_git_oid(oid)).map(|(oid,subject)| (oid.into(), subject.chars().take(240).collect())).collect();
    let dirty = !git(&checkout, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty();
    let at_factory_head = git(&checkout, &["rev-parse", "HEAD"])? == head;
    Ok(Copy { runner, path, commits, dirty, at_factory_head })
}

pub(crate) fn bundle(path: &str, head: &str, oid: &str) -> Result<(tempfile::TempDir, PathBuf)> {
    ensure!(valid_git_oid(oid), "Ungültiger Commit");
    let source = checked_copy(path, head)?;
    ensure!(git(&source, &["cat-file", "-t", oid])? == "commit", "Ungültiger Commit");
    let temp = tempfile::tempdir()?;
    let format = if oid.len() == 64 { "--object-format=sha256" } else { "--object-format=sha1" };
    git(temp.path(), &["init", "--bare", format])?;
    let reference = "refs/factory/submission";
    git(temp.path(), &["-c", "protocol.file.allow=always", "fetch", "--no-tags", "--", source.to_str().context("Ungültiger Git-Pfad")?,
        &format!("{oid}:{reference}")])?;
    let output = temp.path().join("submission.bundle");
    let filename = output.to_str().context("Ungültiger Bundle-Pfad")?;
    let args = ["bundle", "create", filename, reference];
    if oid != head && git(temp.path(), &["merge-base", "--is-ancestor", head, oid]).is_ok() {
        let exclude = format!("^{head}");
        git(temp.path(), &[&args[..], &[&exclude]].concat())?;
    } else { git(temp.path(), &args)?; }
    Ok((temp, output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_contains_exact_selected_commit_without_touching_branch_or_draft() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let root = path.to_str().unwrap();
        git(path, &["init", "-b", "main"]).unwrap();
        let commit = |msg| git(path, &["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "--allow-empty", "-m", msg]).unwrap();
        commit("base");
        let base = git(path, &["rev-parse", "HEAD"]).unwrap();
        let base_copy = inspect(RunnerId::new(), root.into(), &base).unwrap();
        assert!(base_copy.at_factory_head && base_copy.commits.is_empty() && !base_copy.dirty);
        commit("selected");
        let selected = git(path, &["rev-parse", "HEAD"]).unwrap();
        commit("later");
        let later = git(path, &["rev-parse", "HEAD"]).unwrap();
        std::fs::write(path.join("draft"), b"not committed").unwrap();
        let copy = inspect(RunnerId::new(), root.into(), &base).unwrap();
        assert!(!copy.at_factory_head);
        assert!(copy.dirty);
        assert_eq!(copy.commits.len(), 2);
        let (_bundle_dir, bundle) = bundle(root, &base, &selected).unwrap();
        assert_eq!(git(path, &["bundle", "list-heads", bundle.to_str().unwrap()]).unwrap(), format!("{selected} refs/factory/submission"));
        assert_eq!(git(path, &["rev-parse", "refs/heads/main"]).unwrap(), later);
        assert_eq!(std::fs::read(path.join("draft")).unwrap(), b"not committed");
    }
}
