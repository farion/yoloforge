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
            .iter()
            .any(|needle| text.contains(needle))
        {
            Self::Access
        } else if text.contains("filename too long") || text.contains("file name too long") {
            Self::PathTooLong
        } else if text
            .lines()
            .any(|line| line.starts_with("fatal: not a git repository"))
        {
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
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/workspace/support/checkout_probe_reports_fixed_categories_without_git_stderr.rs"
));

pub(crate) fn git_env(repository: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<String> {
    git_with_timeout(repository, args, env, local_git_budget(args))
}

pub(crate) fn git_bytes_env(
    repository: &Path,
    args: &[&str],
    env: &[(&str, &str)],
) -> Result<Vec<u8>> {
    Ok(git_bytes_with_input(
        repository,
        args,
        env,
        local_git_budget(args),
        false,
        Stdio::null(),
        None,
    )?
    .1)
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
        fn drop(&mut self) {
            GIT_DEADLINE.set(self.0);
        }
    }
    let deadline = Instant::now() + Duration::from_secs(SNAPSHOT_GIT_BUDGET_SECS);
    let previous = GIT_DEADLINE.get();
    let _restore = Restore(previous);
    GIT_DEADLINE.set(Some(previous.map_or(deadline, |old| old.min(deadline))));
    run()
}

fn remaining_git_budget(
    timeout: Duration,
    deadline: Option<Instant>,
    now: Instant,
) -> Result<Duration> {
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
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/workspace/support/hanging_git_and_helpers_are_stopped_at_the_command_deadline.rs"
));
pub(crate) fn git_network(repository: &Path, args: &[&str]) -> Result<String> {
    git_with_timeout(repository, args, &[], Duration::from_secs(60))
}

pub(crate) fn git_bulk(repository: &Path, args: &[&str]) -> Result<String> {
    // Full packs and checkouts can be far slower than ordinary Git ref operations.
    git_with_timeout(repository, args, &[], Duration::from_secs(15 * 60))
}

pub(crate) fn git_input(repository: &Path, args: &[&str], input: &[u8]) -> Result<String> {
    git_input_env(repository, args, input, &[])
}

pub(crate) fn git_input_env(
    repository: &Path,
    args: &[&str],
    input: &[u8],
    env: &[(&str, &str)],
) -> Result<String> {
    use std::io::{Seek, Write};
    let mut file = tempfile::tempfile()?;
    file.write_all(input)?;
    file.rewind()?;
    Ok(git_status_with_input(
        repository,
        args,
        env,
        local_git_budget(args),
        false,
        file.into(),
    )?
    .1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GitNetworkFailure {
    Connection,
    Denied,
    Rejected,
    Unknown,
}

impl std::fmt::Display for GitNetworkFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Connection => "Git-Server nicht erreichbar oder Verbindung unterbrochen",
            Self::Denied => "Git-Server hat den Zugriff abgelehnt; Zugang und Schreibrechte prüfen",
            Self::Rejected => {
                "Git-Server hat den Push abgelehnt; Branch-Schutz und Remote-Stand prüfen"
            }
            Self::Unknown => {
                "Git-Aufruf fehlgeschlagen; Remote-Stand vor weiteren Änderungen prüfen"
            }
        })
    }
}
impl std::error::Error for GitNetworkFailure {}

fn classify_git_failure(stderr: &str) -> GitNetworkFailure {
    let text = stderr.to_ascii_lowercase();
    let has = |patterns: &[&str]| patterns.iter().any(|p| text.contains(p));
    if has(&[
        "authentication failed",
        "permission denied",
        "returned error: 401",
        "returned error: 403",
        "could not read username",
    ]) {
        GitNetworkFailure::Denied
    } else if has(&[
        "[remote rejected]",
        "[rejected]",
        "non-fast-forward",
        "stale info",
        "pre-receive hook declined",
    ]) {
        GitNetworkFailure::Rejected
    } else if text
        .lines()
        .map(str::trim_start)
        .filter(|line| !line.starts_with("remote:"))
        .any(|line| {
            [
                "could not resolve host",
                "could not resolve hostname",
                "failed to connect to",
                "connection refused",
                "connection reset by peer",
                "connection timed out",
                "operation timed out",
                "broken pipe",
                "network is unreachable",
                "cannot decrypt peer's message",
                "tls connection was non-properly terminated",
            ]
            .iter()
            .any(|p| line.contains(p))
        })
    {
        GitNetworkFailure::Connection
    } else {
        GitNetworkFailure::Unknown
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/workspace/support/git_push_rejection_and_auth_errors_never_grant_a_retry.rs"
));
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
    git_status_with_input(
        repository,
        args,
        env,
        timeout,
        allow_conflict,
        Stdio::null(),
    )
}

fn git_timeout_message(repository: &Path, args: &[&str], timeout: Duration) -> String {
    // Include the operation and local path, never arguments such as remote
    // URLs, credentials, configuration values or commit messages.
    let operation = git_operation(args);
    format!(
        "Git {operation} timed out after {}s in {}; automatic retry follows",
        timeout.as_secs(),
        repository.display()
    )
}

fn git_operation<'a>(args: &[&'a str]) -> &'a str {
    let mut args = args.iter().copied();
    loop {
        match args.next() {
            Some("-c") => {
                args.next();
            }
            Some(arg) if arg.starts_with('-') => {}
            Some(arg) if arg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') => break arg,
            _ => break "operation",
        }
    }
}

fn local_git_failure_message(
    repository: &Path,
    args: &[&str],
    code: Option<i32>,
    stderr: &[u8],
) -> String {
    // Keep diagnostics actionable without exposing Git's arbitrary stderr
    // (which may contain credentials, remote URLs, file contents or messages).
    let text = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    let reason = if text.contains("filename too long")
        || text.contains("file name too long")
        || text.contains("'$git_dir' too big")
    {
        "Windows/Git path length limit"
    } else if text.contains("dubious ownership") {
        "repository ownership rejected"
    } else if text.contains("permission denied") || text.contains("access is denied") {
        "repository access denied"
    } else if text.contains("not a git repository") {
        "not a Git repository"
    } else if text.contains("needed a single revision") {
        "required Git revision missing or ambiguous"
    } else if text.contains("no space left on device") {
        "no space left on device"
    } else if text.contains("bad object")
        || text.contains("unknown revision")
        || text.contains("not a valid object")
        || text.contains("unable to read tree")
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
    format!(
        "Git {} failed (exit {}): {reason} in {}",
        git_operation(args),
        code.map(|c| c.to_string())
            .unwrap_or_else(|| "signal".into()),
        repository.display()
    )
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/workspace/support/local_git_errors_identify_operation_and_cause_without_exposing_stderr.rs"));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/workspace/support/git_timeout_identifies_operation_without_exposing_arguments.rs"
));

fn git_status_with_input(
    repository: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    timeout: Duration,
    allow_conflict: bool,
    input: Stdio,
) -> Result<(bool, String)> {
    // Repository data must be complete: path lists and blobs have no fixed size.
    // Keep file-backed output and command deadlines, not a blanket byte cutoff.
    let (success, bytes) =
        git_bytes_with_input(repository, args, env, timeout, allow_conflict, input, None)?;
    let text = String::from_utf8(bytes)?;
    Ok((
        success,
        if args.contains(&"-z") || args.starts_with(&["cat-file", "blob"]) {
            text
        } else {
            text.trim().to_string()
        },
    ))
}

pub(crate) fn statistics_blob(repository: &Path, object: &str) -> Result<Vec<u8>> {
    Ok(git_bytes_with_input(
        repository,
        &["cat-file", "blob", object],
        &[],
        Duration::from_secs(10),
        false,
        Stdio::null(),
        Some(8 * 1024 * 1024),
    )?
    .1)
}

fn git_bytes_with_input(
    repository: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    timeout: Duration,
    allow_conflict: bool,
    input: Stdio,
    limit: Option<usize>,
) -> Result<(bool, Vec<u8>)> {
    let network = timeout == Duration::from_secs(60);
    let timeout = remaining_git_budget(timeout, GIT_DEADLINE.get(), Instant::now())?;
    #[cfg(test)]
    if git_operation(args) == "write-tree" && SIMULATE_WRITE_TREE_TIMEOUT.replace(false) {
        bail!("{}", git_timeout_message(repository, args, timeout));
    }
    let mut command = factory_platform::background_command("git");
    let (out, err) = factory_platform::process::capture(&mut command)?;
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
            command.current_dir(parent).arg("--git-dir").arg(name);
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
    // Git LFS resolves /dev/null as a checkout-relative directory on Windows
    // and installs hooks into the files that we are about to snapshot.
    command
        .args([
            "-c",
            if cfg!(windows) {
                "core.hooksPath=NUL"
            } else {
                "core.hooksPath=/dev/null"
            },
        ])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .envs(env.iter().copied())
        .stdin(input)
        .env("LC_ALL", "C");
    // `git init <path>` loads command configuration before creating the target,
    // unlike both CreateProcess.current_dir and Git's startup-level -C option.
    #[cfg(windows)]
    if bare_init {
        command.arg(git_path(repository)?.as_ref());
    }
    factory_platform::process::isolate(&mut command);
    factory_platform::process::parent_lifetime(&mut command);
    let mut log = factory_platform::sync_cli::current_project()
        .map(|project| factory_platform::sync_cli::CommandLog::new(&project, &command));
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            if let Some(log) = &mut log {
                log.finish(&Err(std::io::Error::from(error.kind())), &out, &err);
            }
            return Err(error.into());
        }
    };
    let deadline = Instant::now() + timeout;
    let success = loop {
        if let Some(log) = &mut log {
            log.poll(&out, &err);
        }
        if let Some(status) = child.try_wait()? {
            if let Some(log) = &mut log {
                log.finish(&Ok(status), &out, &err);
            }
            if !status.success() && !(allow_conflict && status.code() == Some(1)) {
                use std::io::{Read, Seek, SeekFrom};
                let mut err = err;
                err.seek(SeekFrom::Start(0))?;
                let mut diagnostic = Vec::new();
                err.take(8_193).read_to_end(&mut diagnostic)?;
                if network {
                    return Err(if diagnostic.len() > 8192 {
                        GitNetworkFailure::Unknown
                    } else {
                        classify_git_failure(&String::from_utf8_lossy(&diagnostic))
                    }
                    .into());
                }
                if args == CHECKOUT_ROOT_ARGS {
                    return Err(if diagnostic.len() > 8192 {
                        CheckoutProbeFailure::Unknown
                    } else {
                        CheckoutProbeFailure::classify(&diagnostic)
                    }
                    .into());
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
                    bail!(
                        "Git fixture operation failed: {}",
                        String::from_utf8_lossy(&diagnostic).trim()
                    );
                }
                #[cfg(not(test))]
                bail!(
                    "{}",
                    local_git_failure_message(repository, args, status.code(), &diagnostic)
                );
            }
            break status.success();
        }
        if Instant::now() >= deadline {
            // Stop filters/helpers as well as Git itself, then reap the child.
            factory_platform::process::kill_tree(&mut child);
            if let Some(log) = &mut log {
                log.finish(
                    &Err(std::io::Error::from(std::io::ErrorKind::TimedOut)),
                    &out,
                    &err,
                );
            }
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
        ensure!(
            text.len() <= limit,
            "Git {} output exceeds inspection limit of {limit} bytes in {}",
            git_operation(args),
            repository.display()
        );
    } else {
        out.read_to_end(&mut text)?;
    }
    Ok((success, text))
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/workspace/support/git_large_output.rs"
));
