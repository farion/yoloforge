//! Lossless, additive tag transport. Git remains the sole tag store.
//! Never peel annotated tags during transport or move an existing tag.
use anyhow::{ensure, Context, Result};
use std::{collections::BTreeMap, path::{Path, PathBuf}};

pub type Tags = BTreeMap<String, String>;
pub type Git = fn(&Path, &[&str]) -> Result<String>;

pub fn parse(text: &str) -> Result<Tags> {
    let mut tags = Tags::new();
    for line in text.lines() {
        let (oid, name) = line.split_once(' ').context("Invalid tag advertisement")?;
        ensure!(factory_core::valid_git_oid(oid) && valid_ref(name), "Invalid tag reference: {name}");
        ensure!(tags.insert(name.into(), oid.into()).is_none(), "Duplicate tag: {name}");
    }
    Ok(tags)
}

fn valid_ref(name: &str) -> bool {
    name.strip_prefix("refs/tags/").is_some_and(|tail| !tail.is_empty()
        && !tail.contains("..") && !tail.contains("@{") && !tail.contains("//")
        && !tail.chars().any(|c| c.is_control() || c.is_whitespace() || "~^:?*[\\".contains(c))
        && tail.split('/').all(|part| !part.is_empty() && !part.starts_with('.')
            && !part.ends_with('.') && !part.ends_with(".lock")))
}

pub fn list(repo: &Path, git: Git) -> Result<Tags> {
    parse(&git(repo, &["for-each-ref", "--format=%(objectname) %(refname)", "refs/tags/"])?)
}

/// A release returns only its result range, not inherited tags or unfinished
/// later work left in its retained checkout. Preserve annotated tag objects.
pub fn release_tags(repo:&Path,base:&str,result:&str,git:Git)->Result<Tags> {
    ensure!(factory_core::valid_git_oid(base) && factory_core::valid_git_oid(result),
        "Invalid release tag range");
    let commits=git(repo,&["rev-list",result,&format!("^{base}")])?
        .lines().map(str::to_owned).chain([result.to_owned()]).collect::<std::collections::BTreeSet<_>>();
    let mut selected=Tags::new();
    for (name,oid) in list(repo,git)? {
        let Ok(commit)=git(repo,&["rev-parse","--verify",&format!("{oid}^{{commit}}")]) else {continue;};
        if commits.contains(&commit) {selected.insert(name,oid);}
    }
    Ok(selected)
}

/// Return source additions, but never silently overwrite a different tag object.
pub fn additions(source: &Tags, target: &Tags) -> Result<Tags> {
    let mut missing = Tags::new();
    for (name, oid) in source {
        match target.get(name) {
            Some(existing) => ensure!(existing == oid,
                "Git-Tag {name} zeigt auf unterschiedliche Objekte ({existing}, {oid}); kein Tag wurde überschrieben"),
            None => { missing.insert(name.clone(), oid.clone()); }
        }
    }
    Ok(missing)
}

pub fn bundle(repo: &Path, tags: &Tags, base: Option<&str>, git: Git) -> Result<(tempfile::TempDir, PathBuf)> {
    ensure!(!tags.is_empty(), "No tags to transfer");
    let current = list(repo, git)?;
    ensure!(tags.iter().all(|(name, oid)| current.get(name) == Some(oid)),
        "Tags changed during synchronization; retrying automatically");
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("tags.bundle");
    let filename = crate::git_path(&path)?;
    let mut args = vec!["bundle", "create", filename.as_ref()];
    args.extend(tags.keys().map(String::as_str));
    let exclude;
    if let Some(base)=base.filter(|base|factory_core::valid_git_oid(base)
        && git(repo,&["cat-file","-e",&format!("{base}^{{commit}}")]).is_ok()) {
        exclude=format!("^{base}");
        args.push(&exclude);
    }
    git(repo, &args)?;
    // A concurrent tag edit must not cause another object to be published.
    ensure!(parse(&git(repo, &["bundle", "list-heads", filename.as_ref()])?)? == *tags,
        "Tags changed during synchronization; retrying automatically");
    Ok((directory, path))
}

/// Objects already in the receiver need only a ref update, not another pack.
pub fn available(repo: &Path, tags: &Tags, git: Git) -> Tags {
    tags.iter().filter(|(_,oid)|factory_core::valid_git_oid(oid)
        && git(repo,&["cat-file","-e",oid]).is_ok())
        .map(|(name,oid)|(name.clone(),oid.clone())).collect()
}

pub fn ingest(repo: &Path, path: &Path, expected: Option<&Tags>, git: Git) -> Result<Tags> {
    let filename = crate::git_path(path)?;
    let tags = parse(&git(repo, &["bundle", "list-heads", filename.as_ref()])?)?;
    ensure!(!tags.is_empty(), "Empty tag bundle");
    if let Some(expected) = expected { ensure!(&tags == expected, "Unexpected tags in bundle"); }
    additions(&tags, &list(repo, git)?)?;
    git(repo, &["-c", "fetch.fsckObjects=true", "bundle", "unbundle", filename.as_ref()])?;
    Ok(tags)
}

pub fn publish(repo: &Path, tags: &Tags, git: Git) -> Result<()> {
    let missing = additions(tags, &list(repo, git)?)?;
    // CAS creation preserves tags added concurrently. Replays are idempotent.
    for (name, oid) in missing {
        if let Err(error) = git(repo, &["update-ref", &name, &oid, &"0".repeat(oid.len())]) {
            if list(repo, git)?.get(&name) != Some(&oid) { return Err(error); }
        }
    }
    Ok(())
}

/// Same-machine repositories share objects through Git's local transport, not
/// another HTTP round trip or a reconstructed tag.
pub fn copy(source: &Path, target: &Path,
    mut git: impl FnMut(&Path,&[&str])->Result<String>) -> Result<()> {
    let advertised=parse(&git(source,&["for-each-ref","--format=%(objectname) %(refname)","refs/tags/"])?)?;
    let existing=parse(&git(target,&["for-each-ref","--format=%(objectname) %(refname)","refs/tags/"])?)?;
    let missing=additions(&advertised,&existing)?;
    if missing.is_empty() {return Ok(());}
    let path=crate::git_path(source)?;
    let specs=missing.iter().map(|(name,oid)|format!("{oid}:{name}")).collect::<Vec<_>>();
    let mut args=vec!["-c","protocol.file.allow=always","fetch","--atomic","--no-tags","--no-write-fetch-head","--",path.as_ref()];
    args.extend(specs.iter().map(String::as_str));
    git(target,&args)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn git(repo: &Path, args: &[&str]) -> Result<String> {
        let output = std::process::Command::new("git").current_dir(repo)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false", "-c", "core.hooksPath=/dev/null"])
            .args(args).output()?;
        ensure!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        Ok(String::from_utf8(output.stdout)?.trim().into())
    }

    #[test]
    fn tags_sync_when_main_is_identical_including_annotated_objects_and_dirty_files() {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        git(source.path(), &["init", "-b", "main"]).unwrap();
        git(source.path(), &["commit", "--allow-empty", "-m", "main"]).unwrap();
        git(target.path(), &["clone", "--no-tags", source.path().to_str().unwrap(), "."]).unwrap();
        let head = git(target.path(), &["rev-parse", "HEAD"]).unwrap();
        git(source.path(), &["tag", "light"]).unwrap();
        git(source.path(), &["tag", "-a", "annotated", "-m", "preserve this annotation"]).unwrap();
        std::fs::write(target.path().join("file"), "staged").unwrap();
        git(target.path(), &["add", "file"]).unwrap();
        std::fs::write(target.path().join("file"), "unstaged").unwrap();
        let before = git(target.path(), &["status", "--porcelain"]).unwrap();
        let tags = list(source.path(), git).unwrap();
        let known=available(target.path(),&tags,git);
        assert_eq!(known.len(),1,"A lightweight tag at current main needs no object pack");
        publish(target.path(),&known,git).unwrap();
        let missing=additions(&tags,&known).unwrap();
        let (_dir, pack) = bundle(source.path(), &missing, Some(&head), git).unwrap();
        for _ in 0..2 {
            let imported = ingest(target.path(), &pack, Some(&missing), git).unwrap();
            publish(target.path(), &imported, git).unwrap();
            assert_eq!(list(target.path(), git).unwrap(), tags);
            assert_eq!(git(target.path(), &["rev-parse", "HEAD"]).unwrap(), head);
            assert_eq!(git(target.path(), &["status", "--porcelain"]).unwrap(), before);
        }
        assert!(git(target.path(), &["cat-file", "-p", "refs/tags/annotated"]).unwrap().contains("preserve this annotation"));
        git(source.path(), &["tag", "-f", "-a", "annotated", "-m", "changed"]).unwrap();
        assert!(additions(&list(source.path(), git).unwrap(), &tags).is_err());
        assert_eq!(list(target.path(), git).unwrap(), tags);
    }

    #[test]
    fn release_return_excludes_inherited_and_unfinished_tags_without_changing_any_tag() {
        let directory=tempfile::tempdir().unwrap();
        let repo=directory.path();
        git(repo,&["init","-b","main"]).unwrap();
        git(repo,&["commit","--allow-empty","-m","base"]).unwrap();
        let base=git(repo,&["rev-parse","HEAD"]).unwrap();
        git(repo,&["tag","old-release"]).unwrap();
        git(repo,&["commit","--allow-empty","-m","release"]).unwrap();
        let result=git(repo,&["rev-parse","HEAD"]).unwrap();
        git(repo,&["tag","-a","released","-m","retain annotation"]).unwrap();
        git(repo,&["commit","--allow-empty","-m","unfinished later work"]).unwrap();
        git(repo,&["tag","partial"]).unwrap();
        let before=list(repo,git).unwrap();
        let selected=release_tags(repo,&base,&result,git).unwrap();
        assert_eq!(selected.len(),1);
        assert_eq!(selected.get("refs/tags/released"),before.get("refs/tags/released"));
        assert_ne!(selected["refs/tags/released"],result,"Annotated objects must not be peeled during transport");
        assert_eq!(list(repo,git).unwrap(),before);
        assert!(release_tags(repo,&base,&base,git).unwrap().contains_key("refs/tags/old-release"),
            "Tag-only releases at an unchanged commit still return their tags");
    }

    #[test]
    fn only_valid_tag_refs_are_accepted() {
        for name in ["refs/heads/main", "refs/tags/", "refs/tags/a..b", "refs/tags/.hidden",
            "refs/tags/a.lock", "refs/tags/a b", "refs/tags/a^{}", "refs/tags/a\nb"] {
            assert!(parse(&format!("{} {name}", "a".repeat(40))).is_err(), "{name}");
        }
        assert!(parse(&format!("{} refs/tags/release/v1", "a".repeat(40))).is_ok());
    }
}
