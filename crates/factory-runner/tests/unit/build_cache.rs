use super::*;
use fs2::FileExt;
use std::{fs::File, fs::FileTimes};

struct Fixture {
    _tmp: tempfile::TempDir,
    registry: PathBuf,
    allowed: PathBuf,
    worktree: PathBuf,
    project: PathBuf,
    now: SystemTime,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let registry = root.join("registry");
        let allowed = root.join("cache");
        let worktree = root.join("workspace");
        let project = allowed.join("project");
        for directory in [&registry, &project, &worktree] {
            fs::create_dir_all(directory).unwrap();
        }
        fs::write(
            registry.join("entry.json"),
            serde_json::to_vec(&serde_json::json!({
                "cache": crate::workspace::git_path(&project).unwrap(),
                "worktree": crate::workspace::git_path(&worktree).unwrap()
            }))
            .unwrap(),
        )
        .unwrap();
        Self {
            _tmp: tmp,
            registry,
            allowed,
            worktree,
            project,
            now: SystemTime::now(),
        }
    }

    fn cache(&self, key: char, bytes: usize, age: Duration, owner: bool) -> PathBuf {
        let directory = self.project.join("c").join(key.to_string().repeat(32));
        fs::create_dir_all(directory.join("debug/deps")).unwrap();
        fs::write(directory.join(".rustc_info.json"), "{}").unwrap();
        fs::write(directory.join("debug/.cargo-lock"), "").unwrap();
        let output = directory.join("debug/deps/build.rlib");
        fs::write(&output, vec![0; bytes]).unwrap();
        let used = self.now - age;
        File::options()
            .write(true)
            .open(output)
            .unwrap()
            .set_times(FileTimes::new().set_modified(used))
            .unwrap();
        if owner {
            fs::write(
                directory.join(".worktree"),
                crate::workspace::git_path(&self.worktree).unwrap().as_ref(),
            )
            .unwrap();
        }
        directory
    }

    fn sweep(&self, budget: u64, free: u64, active: BTreeSet<PathBuf>) -> u64 {
        sweep(
            &self.registry,
            &self.allowed,
            &Policy {
                budget,
                reserve: 30,
                ..Policy::default()
            },
            self.now,
            || Ok(active.clone()),
            || Ok(free),
            storage::prune,
        )
        .unwrap()
    }
}

const HOUR: Duration = Duration::from_secs(3600);

#[test]
fn shared_temp_only_reclaims_idle_tagged_cargo_profiles() {
    let f = Fixture::new();
    let tmp = f.allowed.join("tmp/opencode");
    fs::create_dir_all(&tmp).unwrap();
    let old = tmp.join("old");
    fs::rename(f.cache('a', 100, HOUR, false), &old).unwrap();
    fs::remove_file(old.join(".rustc_info.json")).unwrap();
    fs::write(
        old.join("CACHEDIR.TAG"),
        "Signature: 8a477f597d28d172789f06886806bc55\n",
    )
    .unwrap();
    fs::write(old.join("notes"), "keep").unwrap();
    fs::rename(f.cache('b', 100, HOUR, false), tmp.join("unknown")).unwrap();
    assert_eq!(
        storage::cleanup_temp_builds(&f.allowed, f.now).unwrap(),
        100
    );
    assert!(old.join("notes").exists());
    assert!(tmp.join("unknown/debug/deps/build.rlib").exists());
    assert!(!old.join("debug/deps").exists());
}

#[test]
fn cache_budget_evicts_oldest_idle_outputs_and_preserves_checkout_and_locks() {
    let f = Fixture::new();
    fs::write(f.worktree.join("uncommitted.rs"), "my changes").unwrap();
    let old = f.cache('a', 100, HOUR * 2, true);
    let recent = f.cache('b', 100, HOUR, true);
    assert_eq!(f.sweep(150, 100, BTreeSet::new()), 100);
    assert!(!old.join("debug/deps").exists());
    assert!(old.join("debug/.cargo-lock").is_file());
    assert!(old.join("debug/.cargo-build-lock").is_file());
    assert!(old.join("debug/.cargo-artifact-lock").is_file());
    assert!(recent.join("debug/deps/build.rlib").is_file());
    assert_eq!(
        fs::read_to_string(f.worktree.join("uncommitted.rs")).unwrap(),
        "my changes"
    );
    assert_eq!(f.sweep(150, 100, BTreeSet::new()), 0);
}

#[test]
fn removed_checkout_is_cleaned_even_below_budget() {
    let f = Fixture::new();
    let cache = f.cache('a', 100, Duration::ZERO, true);
    fs::remove_dir(&f.worktree).unwrap();
    assert_eq!(f.sweep(1000, 100, BTreeSet::new()), 100);
    assert!(!cache.join("debug/deps").exists());
}

#[test]
fn expiration_and_disk_reserve_apply_without_a_size_overrun() {
    let f = Fixture::new();
    f.cache('a', 100, HOUR * 24 * 8, false);
    let young = f.cache('b', 100, HOUR, true);
    assert_eq!(f.sweep(1000, 100, BTreeSet::new()), 100);
    assert!(young.join("debug/deps").is_dir());
    assert_eq!(f.sweep(1000, 0, BTreeSet::new()), 100);
}

#[test]
fn recent_shell_use_and_claimed_workspaces_are_not_evicted() {
    let f = Fixture::new();
    let recent = f.cache('a', 100, Duration::ZERO, true);
    let active = f.cache('b', 100, HOUR, true);
    let legacy = f.cache('c', 100, HOUR, false);
    let owner = PathBuf::from(crate::workspace::git_path(&f.worktree).unwrap().as_ref());
    assert_eq!(f.sweep(0, 0, BTreeSet::from([owner])), 0);
    assert!(active.join("debug/deps").is_dir());
    assert!(legacy.join("debug/deps").is_dir());
    assert_eq!(f.sweep(0, 0, BTreeSet::new()), 200);
    assert!(recent.join("debug/deps").is_dir());
}

#[test]
fn all_cargo_lock_variants_protect_a_build_without_blocking_maintenance() {
    for name in [".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock"] {
        let f = Fixture::new();
        let cache = f.cache('a', 100, HOUR, true);
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(cache.join("debug").join(name))
            .unwrap();
        FileExt::lock_shared(&lock).unwrap();
        assert_eq!(f.sweep(0, 0, BTreeSet::new()), 0, "{name}");
        assert!(cache.join("debug/deps/build.rlib").is_file());
        drop(lock);
        assert_eq!(f.sweep(0, 0, BTreeSet::new()), 100, "{name}");
    }
}

#[test]
fn use_after_discovery_cancels_eviction() {
    let f = Fixture::new();
    let cache = f.cache('a', 100, HOUR, true);
    let candidate = storage::inspect(&cache).unwrap().unwrap();
    fs::write(cache.join(".last-used"), "").unwrap();
    assert!(!storage::prune(&candidate).unwrap());
    assert!(cache.join("debug/deps").is_dir());
}

#[test]
fn journal_claims_protect_epoch_workspaces_and_are_released_after_cleanup() {
    let f = Fixture::new();
    let cache = f.cache('a', 100, HOUR, true);
    let journal = crate::Journal::open(
        &f._tmp.path().join("runner.sqlite3"),
        "http://factory.invalid",
        factory_core::RunnerId::new(),
    )
    .unwrap();
    let stream = factory_core::StreamId::new();
    for key in [stream.to_string(), format!("{stream}-epoch-2")] {
        journal
            .save_workspace_plan(
                &key,
                &crate::workspace::Plan {
                    spec: factory_core::WorkspaceSpec {
                        target_git: None,
                        setup: None,
                        checkpoint: None,
                        project_id: factory_core::ProjectId::new(),
                        branch: format!("factory/{key}"),
                        base_branch: "main".into(),
                    },
                    repository: f.project.clone(),
                    common_dir: f.project.clone(),
                    path: f.worktree.clone(),
                    commit: "a".repeat(40),
                    ready: true,
                },
            )
            .unwrap();
    }
    let candidate = storage::inspect(&cache).unwrap().unwrap();
    let claim = journal
        .claim(Some(stream), factory_core::CommandId::new())
        .unwrap();
    assert!(active_worktrees(&journal)
        .unwrap()
        .contains(candidate.owner.as_ref().unwrap()));
    assert!(!prune_claimed(&journal, &candidate).unwrap());
    assert!(cache.join("debug/deps").is_dir());
    drop(claim);
    assert!(prune_claimed(&journal, &candidate).unwrap());
    assert!(!cache.join("debug/deps").exists());
    assert!(journal
        .claim(Some(stream), factory_core::CommandId::new())
        .is_some());
}

#[test]
fn cross_target_profiles_and_legacy_generations_are_bounded_together() {
    let f = Fixture::new();
    let original = f.cache('a', 100, HOUR, false);
    fs::create_dir_all(f.project.join("cargo")).unwrap();
    let legacy = f.project.join("cargo").join("b".repeat(64));
    fs::rename(original, &legacy).unwrap();
    fs::create_dir(legacy.join("aarch64-unknown-linux-gnu")).unwrap();
    fs::rename(
        legacy.join("debug"),
        legacy.join("aarch64-unknown-linux-gnu/debug"),
    )
    .unwrap();
    assert_eq!(f.sweep(0, 100, BTreeSet::new()), 100);
    assert!(legacy
        .join("aarch64-unknown-linux-gnu/debug/.cargo-lock")
        .is_file());
    assert!(!legacy.join("aarch64-unknown-linux-gnu/debug/deps").exists());
}

#[test]
fn registrations_cannot_authorize_deletion_outside_owned_cache_storage() {
    let f = Fixture::new();
    let cache = f.cache('a', 100, HOUR, false);
    fs::write(
        f.registry.join("external.json"),
        serde_json::to_vec(&serde_json::json!({
            "cache": f.worktree,
            "worktree": f.worktree,
        }))
        .unwrap(),
    )
    .unwrap();
    let source = f.worktree.join("c").join("a".repeat(32));
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::rename(&cache, &source).unwrap();
    assert_eq!(f.sweep(0, 0, BTreeSet::new()), 0);
    assert!(source.join("debug/deps/build.rlib").is_file());
}

#[test]
fn one_failed_cache_does_not_starve_other_caches_and_is_retried() {
    let f = Fixture::new();
    let blocked = f.cache('a', 100, HOUR * 2, true);
    let other = f.cache('b', 100, HOUR, true);
    let result = sweep(
        &f.registry,
        &f.allowed,
        &Policy {
            budget: 0,
            ..Policy::default()
        },
        f.now,
        || Ok(BTreeSet::new()),
        || Ok(u64::MAX),
        |candidate| {
            if candidate.directory == blocked {
                anyhow::bail!("file is temporarily in use");
            }
            storage::prune(candidate)
        },
    );
    assert!(result
        .unwrap_err()
        .to_string()
        .contains("file is temporarily in use"));
    assert!(blocked.join("debug/deps").is_dir());
    assert!(!other.join("debug/deps").exists());
    assert_eq!(f.sweep(0, 100, BTreeSet::new()), 100);
}

#[cfg(unix)]
#[test]
fn links_in_cache_outputs_are_unlinked_without_following_them() {
    let f = Fixture::new();
    let cache = f.cache('a', 100, HOUR, true);
    fs::write(f.worktree.join("source"), "keep").unwrap();
    std::os::unix::fs::symlink(&f.worktree, cache.join("debug/external")).unwrap();
    assert_eq!(f.sweep(0, 0, BTreeSet::new()), 100);
    assert_eq!(
        fs::read_to_string(f.worktree.join("source")).unwrap(),
        "keep"
    );
}

#[cfg(windows)]
#[test]
fn directory_junction_cannot_redirect_a_registered_project_cache() {
    let f = Fixture::new();
    let output = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(f.allowed.join("redirect"))
        .arg(&f.worktree)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        storage::owned_directory(&f.allowed, &f.allowed.join("redirect"))
            .unwrap()
            .is_none()
    );
    fs::remove_dir(f.allowed.join("redirect")).unwrap();
}

#[cfg(windows)]
#[test]
fn output_junction_is_unlinked_without_deleting_its_target() {
    let f = Fixture::new();
    let cache = f.cache('a', 100, HOUR, true);
    fs::write(f.worktree.join("source"), "keep").unwrap();
    let output = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(cache.join("debug/external"))
        .arg(&f.worktree)
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(f.sweep(0, 0, BTreeSet::new()), 100);
    assert_eq!(
        fs::read_to_string(f.worktree.join("source")).unwrap(),
        "keep"
    );
    assert!(!cache.join("debug/external").exists());
}

#[path = "build_cache_cargo.rs"]
mod cargo;
