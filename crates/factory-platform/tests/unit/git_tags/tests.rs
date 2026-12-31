use super::*;
fn git(repo: &Path, args: &[&str]) -> Result<String> {
    let output = std::process::Command::new("git")
        .current_dir(repo)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?.trim().into())
}

#[test]
fn tags_sync_when_main_is_identical_including_annotated_objects_and_dirty_files() {
    let source = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    git(source.path(), &["init", "-b", "main"]).unwrap();
    git(source.path(), &["commit", "--allow-empty", "-m", "main"]).unwrap();
    git(
        target.path(),
        &["clone", "--no-tags", source.path().to_str().unwrap(), "."],
    )
    .unwrap();
    let head = git(target.path(), &["rev-parse", "HEAD"]).unwrap();
    git(source.path(), &["tag", "light"]).unwrap();
    git(
        source.path(),
        &["tag", "-a", "annotated", "-m", "preserve this annotation"],
    )
    .unwrap();
    std::fs::write(target.path().join("file"), "staged").unwrap();
    git(target.path(), &["add", "file"]).unwrap();
    std::fs::write(target.path().join("file"), "unstaged").unwrap();
    let before = git(target.path(), &["status", "--porcelain"]).unwrap();
    let tags = list(source.path(), git).unwrap();
    let known = available(target.path(), &tags, git);
    assert_eq!(
        known.len(),
        1,
        "A lightweight tag at current main needs no object pack"
    );
    publish(target.path(), &known, git).unwrap();
    for _ in 0..2 {
        copy(source.path(), target.path(), git).unwrap();
        assert_eq!(list(target.path(), git).unwrap(), tags);
        assert_eq!(git(target.path(), &["rev-parse", "HEAD"]).unwrap(), head);
        assert_eq!(
            git(target.path(), &["status", "--porcelain"]).unwrap(),
            before
        );
    }
    assert!(
        git(target.path(), &["cat-file", "-p", "refs/tags/annotated"])
            .unwrap()
            .contains("preserve this annotation")
    );
    git(
        source.path(),
        &["tag", "-f", "-a", "annotated", "-m", "changed"],
    )
    .unwrap();
    assert!(additions(&list(source.path(), git).unwrap(), &tags).is_err());
    assert_eq!(list(target.path(), git).unwrap(), tags);
}

#[test]
fn release_return_excludes_inherited_and_unfinished_tags_without_changing_any_tag() {
    let directory = tempfile::tempdir().unwrap();
    let repo = directory.path();
    git(repo, &["init", "-b", "main"]).unwrap();
    git(repo, &["commit", "--allow-empty", "-m", "base"]).unwrap();
    let base = git(repo, &["rev-parse", "HEAD"]).unwrap();
    git(repo, &["tag", "old-release"]).unwrap();
    git(repo, &["commit", "--allow-empty", "-m", "release"]).unwrap();
    let result = git(repo, &["rev-parse", "HEAD"]).unwrap();
    git(repo, &["tag", "-a", "released", "-m", "retain annotation"]).unwrap();
    git(
        repo,
        &["commit", "--allow-empty", "-m", "unfinished later work"],
    )
    .unwrap();
    git(repo, &["tag", "partial"]).unwrap();
    let before = list(repo, git).unwrap();
    let selected = release_tags(repo, &base, &result, git).unwrap();
    assert_eq!(selected.len(), 1);
    assert_eq!(
        selected.get("refs/tags/released"),
        before.get("refs/tags/released")
    );
    assert_ne!(
        selected["refs/tags/released"], result,
        "Annotated objects must not be peeled during transport"
    );
    assert_eq!(list(repo, git).unwrap(), before);
    assert!(
        release_tags(repo, &base, &base, git)
            .unwrap()
            .contains_key("refs/tags/old-release"),
        "Tag-only releases at an unchanged commit still return their tags"
    );
}

#[test]
fn only_valid_tag_refs_are_accepted() {
    for name in [
        "refs/heads/main",
        "refs/tags/",
        "refs/tags/a..b",
        "refs/tags/.hidden",
        "refs/tags/a.lock",
        "refs/tags/a b",
        "refs/tags/a^{}",
        "refs/tags/a\nb",
    ] {
        assert!(
            parse(&format!("{} {name}", "a".repeat(40))).is_err(),
            "{name}"
        );
    }
    assert!(parse(&format!("{} refs/tags/release/v1", "a".repeat(40))).is_ok());
}
