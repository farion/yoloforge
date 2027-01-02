//! Reconcile actual linked Intent worktrees, not just successful merge callbacks.
//! Disk discovery survives journal replacement; Factory lifecycle and the local
//! stream claim must both allow retirement. Results remain reachable in Git.
use crate::{
    journal::Journal,
    workspace::{git, git_bulk, git_env, git_path},
    Args,
};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_protocol::{client::FactoryClient, worktree_cleanup::Candidate};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::sync::oneshot;

// Retirement is housekeeping, never command admission or prompt delivery.
#[derive(Debug)]
enum CleanupStep {
    Empty,
    Completed,
    Busy(StreamId),
    Deferred(String),
}

mod retention;
pub(crate) use retention::cleanup_previous_outputs;

pub(crate) fn scratch_path(path: &Path) -> Result<PathBuf> {
    Ok(path
        .parent()
        .context("Missing Intent workspace parent")?
        .join(".intent-tmp")
        .join(path.file_name().context("Missing Intent workspace name")?))
}

fn retry_delay(result: &Result<CleanupStep>) -> Option<Duration> {
    (result.is_err() || matches!(result, Ok(CleanupStep::Deferred(..))))
        .then_some(Duration::from_secs(30))
}

#[derive(Clone, Debug)]
struct Worktree {
    candidate: Candidate,
    repository: PathBuf,
    path: PathBuf,
    key: String,
}

pub(crate) fn identity(branch: &str) -> Option<(StreamId, u64, String)> {
    let key = branch.strip_prefix("factory/")?;
    let (stream, epoch) = match key.split_once("-epoch-") {
        Some((stream, epoch)) => (stream, epoch.parse::<u64>().ok()?),
        None => (key, 1),
    };
    let stream: StreamId = stream.parse().ok()?;
    if epoch == 0
        || key
            != if epoch == 1 {
                stream.to_string()
            } else {
                format!("{stream}-epoch-{epoch}")
            }
    {
        return None;
    }
    Some((stream, epoch, key.to_owned()))
}

fn managed_path(root: &Path, path: &Path, key: &str) -> Result<bool> {
    Ok(path == crate::paths::intent(root, key)?
        || (!crate::paths::compact(root) && path == root.join(key)))
}

fn add_repository(
    repositories: &mut BTreeMap<PathBuf, ProjectId>,
    root: &Path,
    path: PathBuf,
    project: ProjectId,
) -> Result<()> {
    if path.starts_with(root) && path.join("HEAD").is_file() && path.join("objects").is_dir() {
        ensure!(
            path.canonicalize()? == path,
            "Intent repository path was replaced: {}",
            path.display()
        );
        repositories.insert(path, project);
    }
    Ok(())
}

fn directories(path: &Path) -> Result<Vec<PathBuf>> {
    match fs::read_dir(path) {
        Ok(entries) => entries
            .map(|entry| {
                let entry = entry?;
                Ok(entry.file_type()?.is_dir().then(|| entry.path()))
            })
            .filter_map(|entry| entry.transpose())
            .collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

fn discover(journal: &Journal, root: &Path) -> Result<VecDeque<Worktree>> {
    let mut repositories = BTreeMap::new();
    for path in directories(&crate::paths::group(root, ".project-sync"))? {
        if let Some(project) = crate::paths::project(root, &path)? {
            add_repository(&mut repositories, root, path, project)?;
        }
    }
    // Historical managed repositories, without recursively scanning work files.
    for directory in directories(&crate::paths::group(root, ".repositories"))? {
        let Some(project) = crate::paths::project(root, &directory)? else {
            continue;
        };
        for path in directories(&directory)? {
            add_repository(&mut repositories, root, path, project)?;
        }
    }
    let mut worktrees = BTreeMap::new();
    let mut statement = journal.db.prepare(
        "SELECT w.common_dir,w.path,w.stream_id,s.project_id,s.branch
         FROM workspaces w JOIN workspace_specs s ON s.spec_id=w.spec_id WHERE w.ready=1",
    )?;
    let plans = statement.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;
    for plan in plans {
        let (repository, path, key, project, branch) = plan?;
        let Some((stream, epoch, parsed)) = identity(&branch) else {
            continue;
        };
        let path = PathBuf::from(path);
        let Some(recorded_root) = path.parent() else {
            continue;
        };
        if key != parsed || !managed_path(recorded_root, &path, &key)? {
            continue;
        }
        let project = project.parse()?;
        let repository = PathBuf::from(repository);
        // A journaled Intent can use a linked worktree of a user-mapped
        // repository or an earlier workspace root. Only its exact owned path
        // is retired; the external repository and its other checkouts stay put.
        if repository.join("HEAD").is_file() && repository.join("objects").is_dir() {
            ensure!(
                repository.canonicalize()? == repository,
                "Journaled repository path was replaced"
            );
            repositories.insert(repository.clone(), project);
            worktrees.insert(
                path.clone(),
                Worktree {
                    candidate: Candidate {
                        project,
                        stream,
                        epoch,
                    },
                    repository,
                    path,
                    key,
                },
            );
        }
    }
    for (repository, project) in repositories {
        for metadata in directories(&repository.join("worktrees"))? {
            ensure!(
                metadata.canonicalize()? == metadata,
                "Worktree metadata path was replaced"
            );
            let head = fs::read_to_string(metadata.join("HEAD"))?;
            let Some(branch) = head.trim().strip_prefix("ref: refs/heads/") else {
                continue;
            };
            let Some((stream, epoch, key)) = identity(branch) else {
                continue;
            };
            let gitdir = fs::read_to_string(metadata.join("gitdir"))?;
            let gitdir = Path::new(gitdir.trim());
            let Some(recorded) = gitdir.parent() else {
                continue;
            };
            let Some(name) = recorded.file_name() else {
                continue;
            };
            let path = root.join(name);
            if gitdir.file_name() != Some(std::ffi::OsStr::new(".git"))
                || git_path(recorded)? != git_path(&path)?
                || !managed_path(root, &path, &key)?
            {
                continue;
            }
            worktrees.insert(
                path.clone(),
                Worktree {
                    candidate: Candidate {
                        project,
                        stream,
                        epoch,
                    },
                    repository: repository.clone(),
                    path,
                    key,
                },
            );
        }
    }
    Ok(worktrees.into_values().collect())
}

fn snapshot(path: &Path, tree: &str, head: &str) -> Result<String> {
    // Deterministic identity makes retries idempotent, including after a crash
    // between pinning the result and unregistering the worktree.
    git_env(
        path,
        &[
            "commit-tree",
            tree,
            "-p",
            head,
            "-m",
            "Retain terminal Intent workspace result",
        ],
        &[
            ("GIT_AUTHOR_NAME", "YoloForge"),
            ("GIT_AUTHOR_EMAIL", "factory@yoloforge.invalid"),
            ("GIT_COMMITTER_NAME", "YoloForge"),
            ("GIT_COMMITTER_EMAIL", "factory@yoloforge.invalid"),
            ("GIT_AUTHOR_DATE", "2000-01-01T00:00:00Z"),
            ("GIT_COMMITTER_DATE", "2000-01-01T00:00:00Z"),
        ],
    )
}

fn working_tree(path: &Path, root: &Path, lfs: &[String]) -> Result<String> {
    let directory = tempfile::tempdir_in(root)?;
    let index = directory.path().join("index");
    let index = git_path(&index)?;
    let env = [("GIT_INDEX_FILE", index.as_ref())];
    crate::input_files::stage_snapshot(path, &env)?;
    retention::verify_lfs(path, directory.path(), &env, lfs)?;
    ensure!(
        !git_env(path, &["ls-files", "--stage", "-z"], &env)?
            .split('\0')
            .any(|entry| entry.starts_with("160000 ")),
        "Nested repositories or submodules prevent lossless Intent worktree removal"
    );
    git_env(path, &["write-tree"], &env)
}

fn ignored_directories(path: &Path) -> Result<String> {
    git(
        path,
        &[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "-z",
        ],
    )
}

fn generated_cache(path: &Path) -> Result<bool> {
    let Some(parent) = path.parent() else {
        return Ok(false);
    };
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let gradle = |directory: &Path| {
        [
            "settings.gradle",
            "settings.gradle.kts",
            "build.gradle",
            "build.gradle.kts",
        ]
        .iter()
        .any(|name| directory.join(name).is_file())
    };
    Ok(match name {
        "target" => parent.join("Cargo.toml").is_file() || path.join(".rustc_info.json").is_file(),
        ".build-cache" => {
            parent.join("scripts/preflight.py").is_file()
                && parent.join("crates/factory-runner/Cargo.toml").is_file()
        }
        ".ruff_cache" => fs::read(path.join("CACHEDIR.TAG"))
            .is_ok_and(|tag| tag.starts_with(b"Signature: 8a477f597d28d172789f06886806bc55")),
        // Repository-local SDK/compiler/test fixtures, explicitly ignored by
        // the build harness. Not an arbitrary ignored user folder.
        ".test-toolchain" => {
            parent.join("Cargo.toml").is_file()
                || parent.join("settings.gradle").is_file()
                || parent.join("settings.gradle.kts").is_file()
                || parent.join("android/settings.gradle").is_file()
                || parent.join("android/settings.gradle.kts").is_file()
        }
        ".gradle" | ".kotlin" | "build" => gradle(parent),
        // Git may report only this ignored child, not the enclosing .kotlin directory.
        "sessions" => {
            parent.file_name() == Some(std::ffi::OsStr::new(".kotlin"))
                && parent.parent().is_some_and(gradle)
        }
        "node_modules" => parent.join("package.json").is_file(),
        "__pycache__" => fs::read_dir(path)?.all(|entry| {
            entry.is_ok_and(|entry| {
                entry.file_type().is_ok_and(|kind| kind.is_file())
                    && entry.path().extension() == Some(std::ffi::OsStr::new("pyc"))
            })
        }),
        _ => false,
    })
}

fn asset_outputs(rules: &str) -> bool {
    rules.lines().any(|rule| rule.trim() == "/.moebel/")
}

fn cleanup_generated(path: &Path) -> Result<()> {
    // Let Git select only ignored outputs, including individual generated
    // files in build folders containing tracked sources and local edits.
    if fs::read_to_string(path.join(".gitignore")).is_ok_and(|rules| asset_outputs(&rules)) {
        git_bulk(
            path,
            &[
                "clean",
                "-fdX",
                "--",
                ".moebel",
                ":(glob)sources/*/build/**",
            ],
        )?;
    }
    // Enumerate ignored directories without walking millions of build-output
    // files. Only tool-defined output/cache locations are disposable; arbitrary
    // ignored content (e.g. .env) is neither deleted nor committed into Git.
    for raw in ignored_directories(path)?
        .split('\0')
        .filter(|raw| raw.ends_with('/'))
    {
        let relative = Path::new(raw);
        ensure!(
            relative.is_relative()
                && !relative
                    .components()
                    .any(|part| matches!(part, std::path::Component::ParentDir)),
            "Invalid ignored build directory"
        );
        let cache = path.join(relative);
        if !cache.is_dir() {
            continue;
        }
        ensure!(
            cache.canonicalize()? == cache,
            "Ignored build directory was replaced by a link"
        );
        if generated_cache(&cache)? && exclusively_ignored(path, raw)? {
            fs::remove_dir_all(&cache).with_context(|| {
                format!(
                    "Generated build cache could not be removed: {}",
                    cache.display()
                )
            })?;
        }
    }
    Ok(())
}

fn exclusively_ignored(path: &Path, raw: &str) -> Result<bool> {
    Ok(git(
        path,
        &[
            "--literal-pathspecs",
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            raw,
        ],
    )?
    .is_empty())
}

fn tracked_inputs(path: &Path) -> Result<bool> {
    let inputs = crate::input_files::ROOT;
    Ok(!git(path, &["ls-files", "-z", "--", inputs])?.is_empty()
        || !git(path, &["ls-tree", "-z", "HEAD", "--", inputs])?.is_empty())
}

fn clean(path: &Path) -> Result<bool> {
    Ok(git(path, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty())
}

// Unlike publication, retirement never checks out an incoming tree. Only
// filters applicable to the paths we would actually stage can lose data.
fn check_retirement_filters(path: &Path) -> Result<Vec<String>> {
    let mut lfs = Vec::new();
    let drivers = crate::publication::configured_filters(path)?;
    if drivers.is_empty() {
        return Ok(lfs);
    }
    // Include both layers, even if an unstaged edit cancels a staged one.
    // Unchanged assets already belong to HEAD and require no new snapshot.
    let mut paths = git(path, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    for cached in [false, true] {
        let mut args = vec!["diff", "--no-renames", "--name-only", "-z"];
        if cached {
            args.push("--cached");
        }
        paths.push_str(&git_bulk(path, &args)?);
    }
    if paths.is_empty() {
        return Ok(lfs);
    }
    let attrs = crate::workspace::git_input(
        path,
        &["check-attr", "-z", "--stdin", "filter"],
        paths.as_bytes(),
    )?;
    let mut fields = attrs.split_terminator('\0');
    for file in paths.split_terminator('\0') {
        ensure!(
            fields.next() == Some(file) && fields.next() == Some("filter"),
            "Git-Attribute konnten nicht vollständig geprüft werden"
        );
        let driver = fields.next().context("Git-Filterattribut fehlt")?;
        if driver == "lfs" {
            if path.join(file).try_exists()?
                && !Path::new(file).starts_with(crate::input_files::ROOT)
            {
                lfs.push(file.to_owned());
            }
            continue;
        }
        ensure!(!drivers.iter().any(|name|name==driver),
            "Git-Filter „{driver}“ betrifft „{file}“. Lokale Änderungen außerhalb des Arbeitsverzeichnisses sichern und die Filterregel in .gitattributes prüfen.");
    }
    lfs.sort();
    lfs.dedup();
    Ok(lfs)
}

fn registered_worktree(worktree: &Worktree) -> Result<bool> {
    let registered = git(
        &worktree.repository,
        &["worktree", "list", "--porcelain", "-z"],
    )?;
    let name = git_path(&worktree.path)?;
    Ok(registered
        .split('\0')
        .any(|field| field.strip_prefix("worktree ") == Some(name.as_ref())))
}

fn retire(journal: &Journal, root: &Path, worktree: &Worktree) -> Result<()> {
    let path = &worktree.path;
    ensure!(
        worktree.repository.canonicalize()? == worktree.repository,
        "Intent repository path was replaced"
    );
    if path.try_exists()? {
        ensure!(
            path.canonicalize()? == *path,
            "Intent worktree path was replaced: {}",
            path.display()
        );
        // An already removed checkout can leave an empty directory behind.
        // Never discard a registered index or recurse into a replacement folder.
        if fs::read_dir(path)?.next().transpose()?.is_none() && !registered_worktree(worktree)? {
            fs::remove_dir(path)?;
            return journal.retire_workspace_plan(&worktree.key, path);
        }
        ensure!(
            crate::workspace::common_dir(path)? == worktree.repository,
            "Intent worktree belongs to another repository"
        );
        let branch = format!("refs/heads/factory/{}", worktree.key);
        ensure!(
            git(path, &["symbolic-ref", "HEAD"])? == branch,
            "Intent worktree branch changed"
        );
        // Git refuses to remove locked worktrees. Check before moving inputs,
        // clearing caches or scanning the full checkout, even on retries.
        let metadata = PathBuf::from(git(path, &["rev-parse", "--absolute-git-dir"])?);
        ensure!(
            !metadata.join("locked").try_exists()?,
            "Git-Worktree gesperrt: {}",
            metadata.join("locked").display()
        );
        ensure!(
            !metadata.join("index.lock").try_exists()?,
            "Git-Index gesperrt: {}",
            metadata.join("index.lock").display()
        );
        ensure!(!git(path,&["ls-files","-v","-z"])?.split('\0').any(|entry|
            entry.starts_with('S') || entry.as_bytes().first().is_some_and(u8::is_ascii_lowercase)),
            "Skip-worktree or assume-unchanged index entries prevent lossless Intent worktree removal");
        ensure!(
            !git(path, &["ls-files", "--stage", "-z"])?
                .split('\0')
                .any(|entry| entry.starts_with("160000 ")),
            "Submodules prevent lossless Intent worktree removal"
        );
        let lfs = check_retirement_filters(path)?;
        // A historical commit can already own .factory-inputs. A clean
        // checkout can be removed normally: the branch retains the originals.
        // Never delete those files as cache or copy them into new snapshots.
        let tracked = tracked_inputs(path)?;
        retention::inputs(path, tracked)?;
        cleanup_generated(path)?;
        retention::ignored(path)?;
        if clean(path)? {
            retention::verify(path)?;
            // The common case requires no indexing, hashing, snapshot or forced
            // deletion. Git itself rechecks cleanliness before removing it.
            git_bulk(
                &worktree.repository,
                &["worktree", "remove", "--", &git_path(path)?],
            )?;
            return journal.retire_workspace_plan(&worktree.key, path);
        }
        let head = git(path, &["rev-parse", "HEAD"])?;
        let head_tree = git(path, &["rev-parse", "HEAD^{tree}"])?;
        let staged = git(path, &["write-tree"])
            .context("Intent index has unresolved conflicts or cannot be read")?;
        let work = working_tree(path, root, &lfs)?;
        let sanitized = |tree: String| {
            if tracked {
                retention::without_inputs(path, root, &tree)
            } else {
                Ok(tree)
            }
        };
        let head_tree = sanitized(head_tree)?;
        let staged_result = sanitized(staged.clone())?;
        for tree in [&staged_result, &work] {
            if *tree == head_tree {
                continue;
            }
            let oid = snapshot(path, tree, &head)?;
            let reference = format!("refs/yoloforge/workspace-results/{}/{oid}", worktree.key);
            git(&worktree.repository, &["update-ref", &reference, &oid])?;
        }
        // The existing factory/<stream> branch retains all original commits.
        // Never publish cancelled/draft contents into main just to delete a folder.
        ensure!(
            git(path, &["rev-parse", "HEAD"])? == head
                && git(path, &["symbolic-ref", "HEAD"])? == branch,
            "Intent branch changed during cleanup: {}",
            path.display()
        );
        ensure!(
            git(path, &["write-tree"])? == staged,
            "Intent index changed during cleanup: {}",
            path.display()
        );
        let current = working_tree(path, root, &lfs)?;
        ensure!(
            current == work,
            "Intent worktree changed during cleanup: {}: {}",
            path.display(),
            git(path, &["diff", "--name-only", &work, &current])?
        );
        retention::verify(path)?;
        git_bulk(
            &worktree.repository,
            &["worktree", "remove", "--force", "--", &git_path(path)?],
        )?;
    } else {
        // `prune` would affect unrelated registrations. Let Git remove just this
        // missing checkout, including a retry after the directory was removed.
        if registered_worktree(worktree)? {
            git_bulk(
                &worktree.repository,
                &["worktree", "remove", "--force", "--", &git_path(path)?],
            )?;
        }
    }
    journal.retire_workspace_plan(&worktree.key, path)?;
    Ok(())
}

async fn step(
    client: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
    queue: &mut VecDeque<Worktree>,
    health: &crate::health::Health,
    deferred: &BTreeMap<String, tokio::time::Instant>,
) -> Result<CleanupStep> {
    use CleanupStep as Step;
    let Some(configured) = args.workspace_root.as_deref() else {
        return Ok(Step::Empty);
    };
    if !configured.try_exists()? {
        return Ok(Step::Empty);
    }
    let root = configured.canonicalize()?;
    if queue.is_empty() {
        let mut discovered = discover(journal, &root)?;
        health.retain_worktree_cleanups(
            &discovered
                .iter()
                .map(|worktree| worktree.key.clone())
                .collect::<Vec<_>>(),
        );
        discovered.retain(|worktree| !deferred.contains_key(&worktree.key));
        let candidates = discovered
            .iter()
            .filter(|worktree| !journal.stream_is_claimed(worktree.candidate.stream))
            .map(|worktree| worktree.candidate.clone())
            .collect::<Vec<_>>();
        let mut decisions = BTreeMap::new();
        for batch in candidates.chunks(256) {
            let result = client
                .worktree_cleanups_allowed(args.id, registration, batch)
                .await
                .map_err(anyhow::Error::from);
            health.deferred(
                "Intent worktree discovery",
                result
                    .as_ref()
                    .map(|_| ())
                    .map_err(|error| anyhow::anyhow!("{error:#}")),
            )?;
            let allowed = result?;
            ensure!(
                allowed.len() == batch.len(),
                "Factory worktree cleanup response has the wrong number of candidates"
            );
            for (candidate, allowed) in batch.iter().zip(allowed) {
                decisions.insert(
                    (candidate.project, candidate.stream, candidate.epoch),
                    allowed,
                );
            }
        }
        let mut eligible = VecDeque::new();
        for worktree in discovered.drain(..) {
            if decisions.get(&(
                worktree.candidate.project,
                worktree.candidate.stream,
                worktree.candidate.epoch,
            )) != Some(&false)
            {
                eligible.push_back(worktree);
            } else {
                health.deferred(&format!("Intent worktree cleanup {}", worktree.key), Ok(()))?;
            }
        }
        *queue = eligible;
    }
    if let Some(worktree) = queue.pop_front() {
        let Some(_claim) = journal.claim(Some(worktree.candidate.stream), CommandId::new()) else {
            return Ok(Step::Busy(worktree.candidate.stream));
        };
        let allowed = client
            .worktree_cleanup_allowed(args.id, registration, &worktree.candidate)
            .await;
        let unavailable = allowed.is_err();
        let result: Result<()> = allowed.map_err(anyhow::Error::from).and_then(|allowed| {
            if allowed {
                retention::remove_scratch(&worktree.path)?;
                retire(journal, &root, &worktree)?;
            }
            Ok(())
        });
        let operation = format!("Intent worktree cleanup {}", worktree.key);
        if let Err(error) = &result {
            health.cleanup_failure(&operation, &worktree.path, error);
        } else {
            health.deferred(&operation, Ok(()))?;
        }
        if unavailable {
            return result.map(|_| Step::Completed);
        }
        return Ok(match result {
            Ok(()) => Step::Completed,
            Err(_) => Step::Deferred(worktree.key),
        });
    }
    Ok(Step::Empty)
}

async fn run(
    client: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
    health: &crate::health::Health,
    mut changes: tokio::sync::watch::Receiver<Option<u64>>,
) -> Result<()> {
    let mut queue = VecDeque::new();
    let mut reconcile = true;
    let mut retry: Option<tokio::time::Instant> = None;
    let mut deferred = BTreeMap::new();
    let mut blocked = std::collections::BTreeSet::new();
    loop {
        if retry.is_none() && (reconcile || !queue.is_empty()) {
            reconcile = false;
            let result = step(
                client,
                journal,
                args,
                registration,
                &mut queue,
                health,
                &deferred,
            )
            .await;
            if let Ok(CleanupStep::Busy(stream)) = &result {
                blocked.insert(*stream);
            }
            if let Some(delay) = retry_delay(&result) {
                let due = tokio::time::Instant::now() + delay;
                if let Ok(CleanupStep::Deferred(key)) = &result {
                    deferred.insert(key.clone(), due);
                } else {
                    // A failed batch must not fall through to per-worktree
                    // requests, and notifications must not bypass its cooldown.
                    retry = Some(due);
                    queue.clear();
                }
            }
            health.deferred("Intent worktree discovery", result.map(|_| ()))?;
            if !queue.is_empty() {
                tokio::task::yield_now().await;
                continue;
            }
        }
        let due = retry.into_iter().chain(deferred.values().copied()).min();
        tokio::select! {
            result=changes.changed()=>{
                if result.is_err() {return Ok(());}
                queue.clear();
                blocked.clear();
                reconcile=true;
            },
            _=journal.wait_for_stream_release(&blocked),if !blocked.is_empty()=>{
                queue.clear();
                blocked.clear();
                reconcile=true;
            },
            _=async {
                if let Some(due)=due {tokio::time::sleep_until(due).await;}
                else {std::future::pending::<()>().await;}
            }=>{
                let now=tokio::time::Instant::now();
                let retry_batch=retry.is_some_and(|due|due<=now);
                if retry_batch {retry=None;}
                let previous=deferred.len();
                deferred.retain(|_,due|*due>now);
                if previous==deferred.len() && !retry_batch {continue;}
                queue.clear();
                blocked.clear();
                reconcile=true;
            },
        }
    }
}

pub(crate) fn start(
    client: FactoryClient,
    journal: Journal,
    args: Args,
    registration: RegistrationId,
    health: crate::health::Health,
) -> oneshot::Sender<()> {
    let (stop, mut stopped) = oneshot::channel();
    crate::spawn_maintenance(move || {
        tokio::runtime::Handle::current().block_on(async {
            let changes=client.command_changes(args.id,registration);
            tokio::select! {
                biased;
                _=&mut stopped=>{},
                result=run(&client,&journal,&args,registration,&health,changes)=>{
                    if let Err(error)=result {eprintln!("Intent worktree cleanup deferred: {error:#}");}
                },
            }
        });
    });
    stop
}

#[cfg(test)]
#[path = "../tests/unit/worktree_cleanup_tests.rs"]
mod tests;
