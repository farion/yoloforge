//! Local Git worktrees with a durable pre-operation plan. Preparation never resets, cleans or deletes.
use crate::journal::Journal;
use anyhow::{bail, ensure, Context, Result};
use factory_core::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Plan {
    pub(crate) spec: WorkspaceSpec,
    pub(crate) repository: PathBuf,
    pub(crate) common_dir: PathBuf,
    pub(crate) path: PathBuf,
    pub(crate) commit: String,
    pub(crate) ready: bool,
}

pub(crate) use factory_platform::git_path;

// Arguments are passed directly, never through a shell. Output goes to local
// temp files to avoid pipe deadlocks while enforcing a command timeout.
pub(crate) fn git(repository: &Path, args: &[&str]) -> Result<String> {
    git_env(repository, args, &[])
}

const CHECKOUT_ROOT_ARGS: &[&str] = &["rev-parse", "--show-toplevel"];

pub(crate) fn git_checkout_root(repository: &Path) -> Result<String> {
    git(repository, CHECKOUT_ROOT_ARGS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CheckoutProbeFailure {
    Ownership,
    Access,
    NotRepository,
    PathTooLong,
    Unknown,
}

impl CheckoutProbeFailure {
    fn classify(stderr: &[u8]) -> Self {
        // Only publish fixed categories; never forward raw Git diagnostics.
        let text = String::from_utf8_lossy(stderr).to_ascii_lowercase();
        if text.contains("dubious ownership") || text.contains("not owned by current user") {
            Self::Ownership
        } else if ["permission denied", "access is denied", "access denied"]
            .iter().any(|needle| text.contains(needle))
        {
            Self::Access
        } else if text.contains("filename too long") || text.contains("file name too long") {
            Self::PathTooLong
        } else if text.lines().any(|line| line.starts_with("fatal: not a git repository")) {
            Self::NotRepository
        } else {
            Self::Unknown
        }
    }
}

impl std::fmt::Display for CheckoutProbeFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Ownership => "Git lehnt den Besitzer des Projektordners ab. Den Runner unter dem Besitzerkonto starten oder den geprüften Ordner unter dem Runner-Konto gezielt als vertrauenswürdig konfigurieren (Git safe.directory)",
            Self::Access => "Git hat keinen Zugriff auf den Projektordner. Ordner- und Git-Berechtigungen für das Runner-Konto prüfen",
            Self::NotRepository => "Git erkennt keinen Checkout. In der Projektzuordnung den Ordner eines vorhandenen Checkouts wählen oder das Repository dort klonen",
            Self::PathTooLong => "Der Pfad ist für Git zu lang. Einen kürzeren Projektpfad wählen und die Projektzuordnung aktualisieren",
            Self::Unknown => "Git konnte den Checkout nicht prüfen. Unter dem Runner-Konto im Projektordner `git rev-parse --show-toplevel` ausführen und die Git-Ausgabe prüfen",
        })
    }
}
impl std::error::Error for CheckoutProbeFailure {}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/workspace/support/checkout_probe_reports_fixed_categories_without_git_stderr.rs"));

pub(crate) fn git_env(repository: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<String> {
    git_with_timeout(repository, args, env, local_git_budget(args))
}

fn local_git_budget(args: &[&str]) -> Duration {
    // Index construction hashes the complete worktree; tree/object writes can
    // wait on a busy disk. Ref/config probes should still fail promptly.
    let operation = git_operation(args);
    Duration::from_secs(match operation {
        "add" | "read-tree" | "update-index" => 120,
        // These inspect file contents/metadata across the checkout, not just
        // refs. A cold or I/O-throttled worktree is not a five-second probe.
        "status" | "diff" | "ls-files" | "write-tree" | "commit-tree" => 30,
        _ if cfg!(test) => 30,
        _ => 5,
    })
}

thread_local! {
    static GIT_DEADLINE: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    #[cfg(test)]
    pub(crate) static SIMULATE_WRITE_TREE_TIMEOUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Bound the complete synchronous snapshot, not only each individual command.
/// A Tokio timeout alone cannot cancel block_in_place or terminate its Git child.
pub(crate) fn with_snapshot_git_budget<T>(run: impl FnOnce() -> Result<T>) -> Result<T> {
    struct Restore(Option<Instant>);
    impl Drop for Restore {
        fn drop(&mut self) { GIT_DEADLINE.set(self.0); }
    }
    let deadline = Instant::now() + Duration::from_secs(SNAPSHOT_GIT_BUDGET_SECS);
    let previous = GIT_DEADLINE.get();
    let _restore = Restore(previous);
    GIT_DEADLINE.set(Some(previous.map_or(deadline, |old| old.min(deadline))));
    run()
}

fn remaining_git_budget(timeout: Duration, deadline: Option<Instant>, now: Instant) -> Result<Duration> {
    match deadline {
        Some(deadline) => {
            let remaining = deadline.saturating_duration_since(now);
            ensure!(!remaining.is_zero(), "Review-Snapshot: Git-Gesamtzeitbudget erreicht; automatischer Wiederholungsversuch folgt");
            Ok(timeout.min(remaining))
        }
        None => Ok(timeout),
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/workspace/support/snapshot_git_budgets_allow_slow_disks_but_bound_the_entire_attempt.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/workspace/support/hanging_git_and_helpers_are_stopped_at_the_command_deadline.rs"));
pub(crate) fn git_network(repository: &Path, args: &[&str]) -> Result<String> {
    git_with_timeout(repository, args, &[], Duration::from_secs(60))
}

pub(crate) fn git_bulk(repository: &Path, args: &[&str]) -> Result<String> {
    // Full packs and checkouts can be far slower than ordinary Git ref operations.
    git_with_timeout(repository, args, &[], Duration::from_secs(15 * 60))
}

pub(crate) fn git_input(repository: &Path, args: &[&str], input: &[u8]) -> Result<String> {
    use std::io::{Seek, Write};
    let mut file = tempfile::tempfile()?;
    file.write_all(input)?;
    file.rewind()?;
    Ok(git_status_with_input(repository, args, &[], Duration::from_secs(5), false, file.into())?.1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GitNetworkFailure { Connection, Denied, Rejected, Unknown }

impl std::fmt::Display for GitNetworkFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Connection => "Git-Server nicht erreichbar oder Verbindung unterbrochen",
            Self::Denied => "Git-Server hat den Zugriff abgelehnt; Zugang und Schreibrechte prüfen",
            Self::Rejected => "Git-Server hat den Push abgelehnt; Branch-Schutz und Remote-Stand prüfen",
            Self::Unknown => "Git-Aufruf fehlgeschlagen; Remote-Stand vor weiteren Änderungen prüfen",
        })
    }
}
impl std::error::Error for GitNetworkFailure {}

fn classify_git_failure(stderr: &str) -> GitNetworkFailure {
    let text = stderr.to_ascii_lowercase();
    let has = |patterns: &[&str]| patterns.iter().any(|p| text.contains(p));
    if has(&["authentication failed", "permission denied", "returned error: 401", "returned error: 403", "could not read username"]) {
        GitNetworkFailure::Denied
    } else if has(&["[remote rejected]", "[rejected]", "non-fast-forward", "stale info", "pre-receive hook declined"]){
        GitNetworkFailure::Rejected
    } else if text.lines().map(str::trim_start).filter(|line| !line.starts_with("remote:")).any(|line|
        ["could not resolve host", "could not resolve hostname", "failed to connect to", "connection refused",
            "connection reset by peer", "connection timed out", "operation timed out", "broken pipe", "network is unreachable"]
            .iter().any(|p| line.contains(p))) {
        GitNetworkFailure::Connection
    } else {
        GitNetworkFailure::Unknown
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/workspace/support/git_push_rejection_and_auth_errors_never_grant_a_retry.rs"));
pub(crate) fn git_blob(repository: &Path, object: &str) -> Result<String> {
    // `cat-file blob` preserves the committed bytes including final newlines.
    git(repository, &["cat-file", "blob", object])
}
pub(crate) fn git_with_timeout(
    repository: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    timeout: Duration,
) -> Result<String> {
    let (_, output) = git_status(repository, args, env, timeout, false)?;
    Ok(output)
}

/// An ordinary merge-tree conflict exits 1 and carries useful file diagnostics.
pub(crate) fn merge_tree(
    repository: &Path,
    base: &str,
    target: &str,
    source: &str,
) -> Result<(bool, String)> {
    // A repository's custom merge drivers are arbitrary programs. Automatic
    // publication must never execute them; report those merges as conflicts.
    let config = git(repository, &["config", "--list", "--name-only"])?;
    let mut args = vec![
        "-c".to_string(),
        "merge.renames=false".to_string(),
        "-c".to_string(),
        "merge.renormalize=false".to_string(),
    ];
    for key in config
        .lines()
        .filter(|k| k.starts_with("merge.") && k.ends_with(".driver"))
    {
        args.extend(["-c".into(), format!("{key}=false")]);
    }
    args.extend(
        [
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--merge-base",
            base,
            target,
            source,
        ]
        .into_iter()
        .map(str::to_owned),
    );
    git_status(
        repository,
        &args.iter().map(String::as_str).collect::<Vec<_>>(),
        &[],
        Duration::from_secs(30),
        true,
    )
}
fn git_status(
    repository: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    timeout: Duration,
    allow_conflict: bool,
) -> Result<(bool, String)> {
    git_status_with_input(repository, args, env, timeout, allow_conflict, Stdio::null())
}

fn git_timeout_message(repository: &Path, args: &[&str], timeout: Duration) -> String {
    // Include the operation and local path, never arguments such as remote
    // URLs, credentials, configuration values or commit messages.
    let operation = git_operation(args);
    format!("Git {operation} timed out after {}s in {}; automatic retry follows",
        timeout.as_secs(), repository.display())
}

fn git_operation<'a>(args: &[&'a str]) -> &'a str {
    let mut args = args.iter().copied();
    loop {
        match args.next() {
            Some("-c") => { args.next(); }
            Some(arg) if arg.starts_with('-') => {}
            Some(arg) if arg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') => break arg,
            _ => break "operation",
        }
    }
}

fn local_git_failure_message(repository: &Path, args: &[&str], code: Option<i32>, stderr: &[u8]) -> String {
    // Keep diagnostics actionable without exposing Git's arbitrary stderr
    // (which may contain credentials, remote URLs, file contents or messages).
    let text = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    let reason = if text.contains("filename too long") || text.contains("file name too long")
        || text.contains("'$git_dir' too big")
    {
        "Windows/Git path length limit"
    } else if text.contains("dubious ownership") {
        "repository ownership rejected"
    } else if text.contains("permission denied") || text.contains("access is denied") {
        "repository access denied"
    } else if text.contains("bad object") || text.contains("unknown revision")
        || text.contains("not a valid object") || text.contains("unable to read tree")
        || text.contains("refusing to create empty bundle")
    {
        "required Git object or revision could not be read"
    } else if text.contains("outside repository") {
        "requested path is outside the repository"
    } else if text.contains(".lock") && text.contains("file exists") {
        "repository is locked by another Git operation"
    } else {
        "local Git command failed"
    };
    format!("Git {} failed (exit {}): {reason} in {}",
        git_operation(args), code.map(|c| c.to_string()).unwrap_or_else(|| "signal".into()),
        repository.display())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/workspace/support/local_git_errors_identify_operation_and_cause_without_exposing_stderr.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/workspace/support/git_timeout_identifies_operation_without_exposing_arguments.rs"));

fn git_status_with_input(
    repository: &Path, args: &[&str], env: &[(&str, &str)], timeout: Duration,
    allow_conflict: bool, input: Stdio,
) -> Result<(bool, String)> {
    // Repository data must be complete: path lists and blobs have no fixed size.
    // Keep file-backed output and command deadlines, not a blanket byte cutoff.
    let (success,bytes)=git_bytes_with_input(repository,args,env,timeout,allow_conflict,input,None)?;
    let text=String::from_utf8(bytes)?;
    Ok((success, if args.contains(&"-z") || args.starts_with(&["cat-file", "blob"]) { text } else { text.trim().to_string() }))
}

pub(crate) fn statistics_blob(repository:&Path,object:&str)->Result<Vec<u8>> {
    Ok(git_bytes_with_input(repository,&["cat-file","blob",object],&[],Duration::from_secs(10),
        false,Stdio::null(),Some(8*1024*1024))?.1)
}

fn git_bytes_with_input(
    repository: &Path, args: &[&str], env: &[(&str, &str)], timeout: Duration,
    allow_conflict: bool, input: Stdio,limit:Option<usize>,
) -> Result<(bool, Vec<u8>)> {
    let network = timeout == Duration::from_secs(60);
    let timeout = remaining_git_budget(timeout, GIT_DEADLINE.get(), Instant::now())?;
    #[cfg(test)]
    if git_operation(args) == "write-tree" && SIMULATE_WRITE_TREE_TIMEOUT.replace(false) {
        bail!("{}", git_timeout_message(repository, args, timeout));
    }
    let out = tempfile::tempfile()?;
    let err = tempfile::tempfile()?;
    let mut command = factory_platform::background_command("git");
    // Git for Windows rejects a long explicit GIT_DIR before core.longpaths
    // applies, and passes that value to helpers such as pack-objects. Address
    // bare repositories by their short name relative to the direct parent.
    // This also avoids using the repository itself as CreateProcess.current_dir.
    // Do not modify the user's Git config.
    #[cfg(windows)]
    let bare_init = args.first() == Some(&"init") && args.contains(&"--bare");
    #[cfg(windows)]
    {
        command.args(["-c", "core.longpaths=true"]);
        if !bare_init
            && !repository.join(".git").exists()
            && repository.join("HEAD").is_file()
            && repository.join("objects").is_dir()
        {
            let parent = repository
                .parent()
                .context("Bare repository parent missing")?;
            let name = repository
                .file_name()
                .context("Bare repository name missing")?;
            command
                .current_dir(parent)
                .arg("--git-dir")
                .arg(name);
        } else if !bare_init {
            command.arg("-C").arg(git_path(repository)?.as_ref());
        }
    }
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    // Hosted CI images install global filters such as Git LFS. Test fixtures
    // must not inherit machine-specific Git behavior, especially when testing
    // that checkpoint returns reject configured checkout filters.
    #[cfg(test)]
    command
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env(
            "GIT_CONFIG_SYSTEM",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        );
    #[cfg(not(windows))]
    command.current_dir(repository);
    command
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .envs(env.iter().copied())
        .stdin(input)
        .stdout(out.try_clone()?);
    command.stderr(err.try_clone()?).env("LC_ALL", "C");
    // `git init <path>` loads command configuration before creating the target,
    // unlike both CreateProcess.current_dir and Git's startup-level -C option.
    #[cfg(windows)]
    if bare_init {
        command.arg(git_path(repository)?.as_ref());
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn()?;
    let deadline = Instant::now() + timeout;
    let success = loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() && !(allow_conflict && status.code() == Some(1)) {
                use std::io::{Read, Seek, SeekFrom};
                let mut err = err;
                err.seek(SeekFrom::Start(0))?;
                let mut diagnostic = Vec::new();
                err.take(8_193).read_to_end(&mut diagnostic)?;
                if network {
                    return Err(if diagnostic.len() > 8192 { GitNetworkFailure::Unknown }
                        else { classify_git_failure(&String::from_utf8_lossy(&diagnostic)) }.into());
                }
                if args == CHECKOUT_ROOT_ARGS {
                    return Err(if diagnostic.len() > 8192 { CheckoutProbeFailure::Unknown }
                        else { CheckoutProbeFailure::classify(&diagnostic) }.into());
                }
                let diagnostic_text = String::from_utf8_lossy(&diagnostic);
                for (text, kind) in [
                    ("Disk quota exceeded", std::io::ErrorKind::QuotaExceeded),
                    ("No space left on device", std::io::ErrorKind::StorageFull),
                ] {
                    if diagnostic_text.contains(text) {
                        return Err(std::io::Error::new(kind, text).into());
                    }
                }
                #[cfg(test)]
                {
                    ensure!(
                        diagnostic.len() <= 8_192,
                        "Git test diagnostic exceeds inspection limit"
                    );
                    bail!("Git fixture operation failed: {}", String::from_utf8_lossy(&diagnostic).trim());
                }
                #[cfg(not(test))]
                bail!("{}", local_git_failure_message(repository, args, status.code(), &diagnostic));
            }
            break status.success();
        }
        if Instant::now() >= deadline {
            // Stop filters/helpers as well as Git itself, then reap the child.
            #[cfg(unix)]
            unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL); }
            #[cfg(windows)]
            let _ = factory_platform::background_command("taskkill")
                .args(["/PID", &child.id().to_string(), "/T", "/F"]).status();
            let _ = child.kill();
            let _ = child.wait();
            bail!("{}", git_timeout_message(repository, args, timeout));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    use std::io::{Read, Seek, SeekFrom};
    let mut out = out;
    out.seek(SeekFrom::Start(0))?;
    let mut text = Vec::new();
    if let Some(limit) = limit {
        out.take(limit as u64 + 1).read_to_end(&mut text)?;
        ensure!(text.len() <= limit,
            "Git {} output exceeds inspection limit of {limit} bytes in {}",
            git_operation(args), repository.display());
    } else {
        out.read_to_end(&mut text)?;
    }
    Ok((success,text))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/workspace/support/git_large_output.rs"));

pub(crate) fn common_dir(repository: &Path) -> Result<PathBuf> {
    Ok(fs::canonicalize(git(
        repository,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?)?)
}
fn save(journal: &Journal, stream: impl ToString, plan: &Plan) -> Result<()> {
    journal.save_workspace_plan(&stream.to_string(), plan)
}
pub(crate) fn key(command: &RunnerCommand) -> String {
    if command.ownership_epoch == 1 {
        command.stream_id.to_string()
    } else {
        format!("{}-epoch-{}", command.stream_id, command.ownership_epoch)
    }
}
fn path_key(command: &RunnerCommand) -> String {
    let stream = command.stream_id.to_string().replace('-', "");
    if command.ownership_epoch == 1 {
        stream
    } else {
        format!("{stream}e{}", command.ownership_epoch)
    }
}

pub(crate) fn expected_paths(command: &RunnerCommand, root: &Path) -> [PathBuf; 2] {
    [root.join(path_key(command)), root.join(key(command))]
}

pub(crate) fn has_plan(journal: &Journal, command: &RunnerCommand) -> Result<bool> {
    journal.has_workspace_plan(&key(command))
}

/// Only an explicit draft reset reaches here. Bind the removal to the recorded
/// linked worktree, never the user's checkout, a reused path or a symlink.
pub(crate) fn discard(
    journal: &Journal, command: &RunnerCommand, workspace: &Workspace,
    root: &Path, verified: bool, remove: bool,
) -> Result<()> {
    let plan: Plan = journal.workspace_plan(&key(command))?.context("No journaled worktree")?;
    let root = fs::canonicalize(root)?;
    ensure!(plan.ready && plan.path.parent() == Some(root.as_path())
        && (plan.path == root.join(path_key(command)) || plan.path == root.join(key(command)))
        && git_path(&plan.path)? == git_path(Path::new(&workspace.path))?
        && plan.spec.branch == workspace.branch && plan.path != plan.repository,
        "Draft reset worktree binding changed");
    ensure!(fs::canonicalize(&plan.repository)? == plan.repository
        && common_dir(&plan.repository)? == plan.common_dir, "Draft reset repository changed");
    let path = git_path(&plan.path)?;
    let listed = || -> Result<bool> {
        let output = git(&plan.repository, &["worktree", "list", "--porcelain", "-z"])?;
        Ok(output.split('\0').any(|line| line.strip_prefix("worktree ") == Some(path.as_ref())))
    };
    match fs::symlink_metadata(&plan.path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            ensure!(verified && !listed()?, "No verified removal of the worktree");
            return Ok(());
        }
        Err(error) => return Err(error.into()),
        Ok(meta) => ensure!(meta.file_type().is_dir(), "Draft reset path is not an ordinary directory"),
    }
    ensure!(fs::canonicalize(&plan.path)? == plan.path
        && fs::symlink_metadata(plan.path.join(".git"))?.file_type().is_file()
        && common_dir(&plan.path)? == plan.common_dir
        && git(&plan.path, &["symbolic-ref", "HEAD"])? == format!("refs/heads/{}", workspace.branch)
        && listed()?, "Draft reset worktree identity changed");
    if remove {
        ensure!(verified, "Missing local draft reset confirmation");
        git(&plan.repository, &["worktree", "remove", "--force", "--", &path])?;
        ensure!(!listed()? && matches!(fs::symlink_metadata(&plan.path), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
            "Worktree removal not confirmed");
    }
    Ok(())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/workspace/support/prepare.rs"));

pub fn prepare_with_startup(journal: &Journal, command: &RunnerCommand,
    mapping: Option<&Path>, root: &Path, creating: impl FnOnce()) -> CommandOutput {
    match prepare_inner(journal, command, mapping, root, false, creating) {
        Ok(workspace) => CommandOutput::Workspace { workspace },
        // Errors here are ours, never Git stderr (which could contain credentials).
        Err(error) => {
            let message = format!("{error:#}");
            CommandOutput::WorkspaceError {
                workspace_error: message.chars().take(240).collect(),
            }
        }
    }
}

fn prepare_inner(
    journal: &Journal,
    command: &RunnerCommand,
    mapping: Option<&Path>,
    root: &Path,
    snapshot_only: bool,
    creating: impl FnOnce(),
) -> Result<Workspace> {
    let mut spec = command
        .workspace_spec
        .clone()
        .context("Workspace specification missing")?;
    // Post-publication Git belongs to this command, not the workspace binding.
    spec.target_git = None;
    let spec = &spec;
    ensure!(
        spec.branch
            == if command.ownership_epoch == 1 {
                format!("factory/{}", command.stream_id)
            } else {
                format!(
                    "factory/{}-epoch-{}",
                    command.stream_id, command.ownership_epoch
                )
            },
        "Unexpected stream branch"
    );
    let previous: Option<Plan> = journal.workspace_plan(&key(command))?;
    let active_root = previous.as_ref().and_then(|plan| plan.path.parent()).unwrap_or(root);
    fs::create_dir_all(active_root).context("Cannot create workspace root")?;
    let root = fs::canonicalize(active_root)?;
    let repository = if let Some(plan) = &previous {
        ensure!(fs::canonicalize(&plan.repository)? == plan.repository, "Planned repository path changed");
        plan.repository.clone()
    } else { repository(journal, spec, mapping, &root)? };
    let common = common_dir(&repository).context("Mapped path is not a Git repository")?;
    if snapshot_only {
        ensure!(previous.as_ref().is_some_and(|plan| plan.ready), "Workspace preparation is not confirmed");
    }
    let new_path = root.join(path_key(command));
    let legacy_path = root.join(key(command));
    let path = previous
        .as_ref()
        .map(|plan| plan.path.clone())
        .unwrap_or_else(|| new_path.clone());
    let reference = format!("refs/heads/{}", spec.branch);
    let mut plan: Plan = if let Some(previous) = previous {
        ensure!(
            previous.spec == *spec
                && previous.repository == repository
                && previous.common_dir == common
                && (previous.path == new_path || previous.path == legacy_path),
            "Workspace mapping changed; restore original configuration before retrying"
        );
        previous
    } else {
        ensure!(
            !path.try_exists()? && fs::symlink_metadata(&path).is_err(),
            "Workspace path already exists; refusing to overwrite"
        );
        git(
            &repository,
            &[
                "check-ref-format",
                &format!("refs/heads/{}", spec.base_branch),
            ],
        )
        .context("Invalid base branch")?;
        let commit = if let Some(import) = &spec.checkpoint {
            crate::checkpoint::import_objects(&repository, &root, import)
                .context("Cannot import checkpoint into the workspace repository")?
        } else if let Some(oid) = spec.setup.as_ref().and_then(|setup| sync_commit(&setup.repository_source)) {
            oid.to_owned()
        } else {
            git(
                &repository,
                &[
                    "rev-parse",
                    "--verify",
                    &format!("refs/heads/{}^{{commit}}", spec.base_branch),
                ],
            )
            .context("Base branch does not exist locally")?
        };
        let refs = git(
            &repository,
            &["for-each-ref", "--format=%(refname)", &reference],
        )?;
        ensure!(
            refs.is_empty(),
            "Stream branch already exists without a journal plan"
        );
        let plan = Plan {
            spec: spec.clone(),
            repository: repository.clone(),
            common_dir: common,
            path: path.clone(),
            commit,
            ready: false,
        };
        save(journal, key(command), &plan)?;
        plan
    };
    if fs::symlink_metadata(&path).is_ok() {
        ensure!(
            !fs::symlink_metadata(&path)?.file_type().is_symlink(),
            "Workspace path is a symlink"
        );
        ensure!(
            fs::symlink_metadata(path.join(".git")).is_ok_and(|meta| meta.file_type().is_file()),
            "Existing path is not the planned worktree; inspect manually"
        );
        ensure!(
            fs::canonicalize(git(&path, &["rev-parse", "--show-toplevel"])?)? == path
                && common_dir(&path)? == plan.common_dir,
            "Existing worktree identity differs from plan"
        );
        let head = git(&path, &["rev-parse", "--symbolic-full-name", "HEAD"])?;
        if snapshot_only && head == "HEAD" {
            let registered = git(&repository, &["worktree", "list", "--porcelain", "-z"])?;
            let path = git_path(&path)?;
            ensure!(registered.split('\0').any(|line| line.strip_prefix("worktree ") == Some(path.as_ref())),
                "Detached snapshot worktree is not registered in the planned repository");
            git(&plan.path, &["merge-base", "--is-ancestor", &plan.commit, "HEAD"])
                .context("Detached snapshot HEAD does not descend from the prepared commit")?;
        } else {
            ensure!(head == reference, "Existing worktree branch differs from plan");
        }
        if !plan.ready {
            ensure!(
                git(&path, &["rev-parse", "HEAD"])? == plan.commit
                    && git(&path, &["status", "--porcelain", "--untracked-files=all"])?.is_empty(),
                "Interrupted workspace creation has changes; inspect manually before retrying"
            );
        }
    } else {
        ensure!(
            !plan.ready,
            "Previously prepared workspace is missing; restore it before retrying"
        );
        creating();
        let refs = git(
            &repository,
            &["for-each-ref", "--format=%(objectname)", &reference],
        )?;
        if refs.is_empty() {
            git(
                &repository,
                &[
                    "update-ref",
                    &reference,
                    &plan.commit,
                    &"0".repeat(plan.commit.len()),
                ],
            )
            .context("Cannot create the planned workspace branch")?;
        } else {
            ensure!(
                refs == plan.commit,
                "Planned branch changed; refusing to reset it"
            );
        }
        let checkout = if spec.setup.as_ref().is_some_and(|s| sync_commit(&s.repository_source).is_some()) {
            git_bulk
        } else {
            git
        };
        checkout(
            &repository,
            &[
                "worktree",
                "add",
                "--",
                &git_path(&path)?,
                &spec.branch,
            ],
        )
        .context("Cannot create the linked Git worktree")?;
    }
    if !snapshot_only {
        plan.ready = true;
        save(journal, key(command), &plan)?;
    }
    Ok(Workspace {
        path: path.to_str().context("Non-UTF8 workspace path")?.into(),
        branch: spec.branch.clone(),
        base_commit: plan.commit,
    })
}

pub(crate) fn repository(
    journal: &Journal,
    spec: &WorkspaceSpec,
    mapping: Option<&Path>,
    root: &Path,
) -> Result<PathBuf> {
    if let Some(setup) = &spec.setup {
        if setup.repository_path.is_empty() {
            return crate::managed::resolve(&journal.db, spec, root);
        }
        return fs::canonicalize(&setup.repository_path)
            .context("Project repository path does not exist on this runner");
    }
    let mapping =
        mapping.context("Configure project setup in YoloForge or provide --repositories")?;
    let repositories: BTreeMap<ProjectId, PathBuf> =
        serde_json::from_slice(&fs::read(mapping).context("Cannot read repository mapping")?)?;
    fs::canonicalize(
        repositories
            .get(&spec.project_id)
            .context("Project has no local repository mapping")?,
    )
    .context("Mapped repository does not exist")
}

/// One durable main working directory per Runner project, not per Chat/turn.
/// Existing files, index and HEAD are never updated by Chat startup.
pub(crate) fn chat_workspace(journal: &Journal, command: &RunnerCommand, root: &Path) -> Result<Workspace> {
    let spec = command.workspace_spec.as_ref().context("Chat project identity missing")?;
    ensure!(factory_protocol::directs::uses_checkout(command), "Chat requires Runner main");
    fs::create_dir_all(root)?;
    let root = root.canonicalize()?;
    let cache = crate::project_sync::repo(&root, spec.project_id);
    let parent = root.join(".project-main");
    let path = parent.join(spec.project_id.to_string());
    if fs::symlink_metadata(&path).is_ok() {
        ensure!(parent.canonicalize()? == parent, "Runner main directory replaced");
        ensure!(path.canonicalize()? == path && path.is_dir(), "Runner main path replaced");
        ensure!(fs::symlink_metadata(path.join(".git")).is_ok_and(|meta|
            meta.file_type().is_file() || meta.is_dir()), "Runner main is not a checkout");
        ensure!(fs::canonicalize(git_checkout_root(&path)?)? == path,
            "Runner main is not a checkout root");
        // The project-scoped on-disk layout is authoritative for existing main
        // work. A cache or journal binding may have been replaced since creation;
        // neither is a prerequisite for reopening this unchanged checkout.
        let common = common_dir(&path)?;
        let legacy = root.join(".repositories").join(spec.project_id.to_string());
        ensure!(common == path.join(".git") || common == cache
            || (common.parent() == Some(legacy.as_path())
                && legacy.canonicalize()? == legacy),
            "Runner main belongs to another repository");
        return Ok(Workspace {
            path: git_path(&path)?.into_owned(),
            branch: spec.branch.clone(),
            base_commit: String::new(),
        });
    }
    let reference = format!("refs/heads/{}", spec.base_branch);
    let repository = if cache.try_exists()? && crate::project_sync::tip(&cache, &reference).is_some() {
        ensure!(cache.canonicalize()? == cache, "Runner repository path replaced");
        cache
    } else {
        // Reuse journaled pre-sync repositories, never the personal setup or
        // --repositories mapping. Migration must not discard their worktrees.
        let directory = root.join(".repositories").join(spec.project_id.to_string());
        let plan = Journal::repository_binding(&journal.db, &directory)?
            .context("Runner-Projektrepository fehlt; Projektsynchronisierung prüfen")?;
        ensure!(plan.ready && plan.path.starts_with(&directory)
            && plan.path.canonicalize()? == plan.path, "Runner repository binding changed");
        plan.path
    };
    ensure!(git(&repository, &["rev-parse", "--is-bare-repository"])? == "true",
        "Runner project repository is not bare");
    fs::create_dir_all(&parent)?;
    ensure!(parent.canonicalize()? == parent, "Runner main directory replaced");
    git(&repository, &["check-ref-format", &reference])?;
    // Detached at main on initial creation: background sync may advance the
    // bare main ref without silently invalidating this directory's index.
    // Later Chat starts never switch a branch or refresh this working tree.
    git_bulk(&repository, &["worktree", "add", "--detach", "--", &git_path(&path)?, &reference])
        .context("Runner-Main-Arbeitsverzeichnis konnte nicht bereitgestellt werden")?;
    Ok(Workspace {
        path: git_path(&path)?.into_owned(),
        branch: spec.branch.clone(),
        base_commit: String::new(),
    })
}

pub fn existing(
    journal: &Journal,
    command: &RunnerCommand,
    mapping: Option<&Path>,
    root: &Path,
) -> Result<Workspace> {
    let plan: Plan = journal
        .workspace_plan(&key(command))?
        .context("Prepare workspace on this runner first")?;
    ensure!(plan.ready, "Workspace preparation is not confirmed");
    prepare_inner(journal, command, mapping, root, false, || {})
}

pub(crate) fn existing_for_snapshot(
    journal: &Journal, command: &RunnerCommand, mapping: Option<&Path>, root: &Path,
) -> Result<Workspace> {
    prepare_inner(journal, command, mapping, root, true, || {})
}

#[cfg(test)]
#[path = "../tests/unit/workspace/tests.rs"]
mod tests;
