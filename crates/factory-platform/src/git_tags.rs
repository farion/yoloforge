//! Lossless, additive tag transport. Git remains the sole tag store.
//! Never peel annotated tags during transport or move an existing tag.
use anyhow::{ensure, Context, Result};
use std::{collections::BTreeMap, path::Path};

pub type Tags = BTreeMap<String, String>;
pub type Git = fn(&Path, &[&str]) -> Result<String>;

#[derive(Debug)]
pub struct TagConflict {
    pub name: String,
    pub existing: String,
    pub incoming: String,
}
impl std::fmt::Display for TagConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Git-Tag {} zeigt auf unterschiedliche Objekte ({}, {}); kein Tag wurde überschrieben",
            self.name, self.existing, self.incoming
        )
    }
}
impl std::error::Error for TagConflict {}

pub fn parse(text: &str) -> Result<Tags> {
    let mut tags = Tags::new();
    for line in text.lines() {
        let (oid, name) = line.split_once(' ').context("Invalid tag advertisement")?;
        ensure!(
            factory_core::valid_git_oid(oid) && valid_ref(name),
            "Invalid tag reference: {name}"
        );
        ensure!(
            tags.insert(name.into(), oid.into()).is_none(),
            "Duplicate tag: {name}"
        );
    }
    Ok(tags)
}

fn valid_ref(name: &str) -> bool {
    name.strip_prefix("refs/tags/").is_some_and(|tail| {
        !tail.is_empty()
            && !tail.contains("..")
            && !tail.contains("@{")
            && !tail.contains("//")
            && !tail
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || "~^:?*[\\".contains(c))
            && tail.split('/').all(|part| {
                !part.is_empty()
                    && !part.starts_with('.')
                    && !part.ends_with('.')
                    && !part.ends_with(".lock")
            })
    })
}

pub fn list(repo: &Path, git: Git) -> Result<Tags> {
    parse(&git(
        repo,
        &[
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/tags/",
        ],
    )?)
}

/// A release returns only its result range, not inherited tags or unfinished
/// later work left in its retained checkout. Preserve annotated tag objects.
pub fn release_tags(repo: &Path, base: &str, result: &str, git: Git) -> Result<Tags> {
    ensure!(
        factory_core::valid_git_oid(base) && factory_core::valid_git_oid(result),
        "Invalid release tag range"
    );
    let commits = git(repo, &["rev-list", result, &format!("^{base}")])?
        .lines()
        .map(str::to_owned)
        .chain([result.to_owned()])
        .collect::<std::collections::BTreeSet<_>>();
    let mut selected = Tags::new();
    for (name, oid) in list(repo, git)? {
        let Ok(commit) = git(
            repo,
            &["rev-parse", "--verify", &format!("{oid}^{{commit}}")],
        ) else {
            continue;
        };
        if commits.contains(&commit) {
            selected.insert(name, oid);
        }
    }
    Ok(selected)
}

/// Return source additions, but never silently overwrite a different tag object.
pub fn additions(source: &Tags, target: &Tags) -> Result<Tags> {
    let mut missing = Tags::new();
    for (name, oid) in source {
        match target.get(name) {
            Some(existing) if existing != oid => {
                return Err(TagConflict {
                    name: name.clone(),
                    existing: existing.clone(),
                    incoming: oid.clone(),
                }
                .into())
            }
            Some(_) => {}
            None => {
                missing.insert(name.clone(), oid.clone());
            }
        }
    }
    Ok(missing)
}

/// Objects already in the receiver need only a ref update, not another pack.
pub fn available(repo: &Path, tags: &Tags, git: Git) -> Tags {
    tags.iter()
        .filter(|(_, oid)| {
            factory_core::valid_git_oid(oid) && git(repo, &["cat-file", "-e", oid]).is_ok()
        })
        .map(|(name, oid)| (name.clone(), oid.clone()))
        .collect()
}

pub fn publish(repo: &Path, tags: &Tags, git: Git) -> Result<()> {
    let missing = additions(tags, &list(repo, git)?)?;
    // CAS creation preserves tags added concurrently. Replays are idempotent.
    for (name, oid) in missing {
        if let Err(error) = git(repo, &["update-ref", &name, &oid, &"0".repeat(oid.len())]) {
            if list(repo, git)?.get(&name) != Some(&oid) {
                return Err(error);
            }
        }
    }
    Ok(())
}

/// Same-machine repositories share objects through Git's local transport, not
/// another HTTP round trip or a reconstructed tag.
pub fn copy(
    source: &Path,
    target: &Path,
    mut git: impl FnMut(&Path, &[&str]) -> Result<String>,
) -> Result<()> {
    let advertised = parse(&git(
        source,
        &[
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/tags/",
        ],
    )?)?;
    let existing = parse(&git(
        target,
        &[
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/tags/",
        ],
    )?)?;
    let missing = additions(&advertised, &existing)?;
    if missing.is_empty() {
        return Ok(());
    }
    let path = crate::git_path(source)?;
    let specs = missing
        .iter()
        .map(|(name, oid)| format!("{oid}:{name}"))
        .collect::<Vec<_>>();
    let mut args = vec![
        "-c",
        "protocol.file.allow=always",
        "fetch",
        "--atomic",
        "--no-tags",
        "--no-write-fetch-head",
        "--",
        path.as_ref(),
    ];
    args.extend(specs.iter().map(String::as_str));
    git(target, &args)?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/git_tags/tests.rs"]
mod tests;
