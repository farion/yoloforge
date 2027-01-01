//! Runner-local copies of user input. Originals remain in Factory's durable task payload.
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use factory_core::{files_digest, validate_files, CommandId, PromptFile};
use std::{fs, io::Write, path::Path};

pub(crate) const ROOT: &str = ".factory-inputs";
const MARKER: &str = "Factory runner input cache v1\n";

pub fn verify_untracked(workspace: &Path) -> Result<()> {
    ensure!(
        crate::workspace::git(workspace, &["ls-files", "--", ROOT])?.is_empty()
            && crate::workspace::git(workspace, &["ls-tree", "HEAD", "--", ROOT])
                .unwrap_or_default()
                .is_empty(),
        "Runner-Anhänge wurden in Git aufgenommen; vor dem Review aus dem Index/Commit entfernen"
    );
    Ok(())
}

/// Build only the publication index. Never alter the agent's index, commits
/// or attachment files, including when a previous run tracked the cache.
pub(crate) fn stage_snapshot(workspace: &Path, env: &[(&str, &str)]) -> Result<()> {
    use crate::workspace::{git, git_bytes_env, git_env, git_input_env};
    let snapshot_index = env
        .iter()
        .rev()
        .find_map(|(key, value)| (*key == "GIT_INDEX_FILE").then_some(*value))
        .filter(|value| !value.is_empty())
        .context("Snapshot benötigt einen eigenen Git-Index")?;
    let snapshot_index = workspace.join(snapshot_index);
    let original_index = std::path::PathBuf::from(git(
        workspace,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    )?);
    ensure!(
        snapshot_index != original_index,
        "Snapshot benötigt einen eigenen Git-Index"
    );
    if original_index.try_exists()? {
        ensure!(
            !snapshot_index.try_exists()?
                || snapshot_index.canonicalize()? != original_index.canonicalize()?,
            "Snapshot benötigt einen eigenen Git-Index"
        );
        // Keep Git's stat cache: a tree-only index rehashes every unchanged
        // asset and reruns clean filters (including LFS) on every retry.
        let modified = fs::metadata(&original_index)?.modified()?;
        fs::copy(&original_index, &snapshot_index)?;
        // Git uses the index timestamp to detect same-size edits in the same
        // filesystem clock tick. A newer copy timestamp would hide those edits.
        fs::File::options()
            .write(true)
            .open(&snapshot_index)?
            .set_times(fs::FileTimes::new().set_modified(modified))?;
        // Reset only the private index, not working files. A one-tree merge
        // would reject files with both staged and unstaged edits.
        git_env(workspace, &["read-tree", "--reset", "HEAD"], env)?;
        let files = git_bytes_env(workspace, &["ls-files", "-v", "-z"], env)?;
        let mut assumed = Vec::new();
        let mut skipped = Vec::new();
        for file in files
            .split(|byte| *byte == 0)
            .filter(|file| !file.is_empty())
        {
            if file[0].is_ascii_lowercase() {
                assumed.extend_from_slice(&file[2..]);
                assumed.push(0);
            }
            if file[0].to_ascii_uppercase() == b'S' {
                skipped.extend_from_slice(&file[2..]);
                skipped.push(0);
            }
        }
        for (flag, files) in [
            ("--no-assume-unchanged", &assumed),
            ("--no-skip-worktree", &skipped),
        ] {
            if files.is_empty() {
                continue;
            }
            // Agent-local flags must not hide working-file changes from review.
            // Git applies only one of these flags per update-index invocation.
            git_input_env(
                workspace,
                &["update-index", flag, "-z", "--stdin"],
                files,
                env,
            )?;
        }
    } else {
        git_env(workspace, &["read-tree", "HEAD"], env)?;
    }
    crate::workspace::git_env(workspace, &["add", "--all", "--", "."], env)?;
    crate::workspace::git_env(
        workspace,
        &[
            "rm",
            "--cached",
            "-r",
            "--force",
            "--ignore-unmatch",
            "--",
            ROOT,
        ],
        env,
    )?;
    Ok(())
}

fn directory(path: &Path) -> Result<()> {
    match fs::create_dir(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    ensure!(
        fs::symlink_metadata(path)?.is_dir() && path.canonicalize()? == path,
        "Anhangverzeichnis ist kein reguläres Runner-Verzeichnis"
    );
    Ok(())
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/input_files/support/prepare.rs"
));

pub(crate) fn prepare_for_command(
    workspace: &Path,
    command: &factory_core::RunnerCommand,
    text: &str,
    files: &[PromptFile],
) -> Result<String> {
    prepare_inner(
        workspace,
        command.id,
        text,
        files,
        !factory_protocol::directs::is_chat(command),
    )
}

fn prepare_inner(
    workspace: &Path,
    command: CommandId,
    text: &str,
    files: &[PromptFile],
    factory: bool,
) -> Result<String> {
    if files.is_empty() {
        return Ok(text.into());
    }
    validate_files(files).map_err(anyhow::Error::msg)?;
    let workspace = workspace.canonicalize()?;
    let root = workspace.join(ROOT);
    match fs::symlink_metadata(&root) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            directory(&root)?;
            let mut marker = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(root.join(".owner"))?;
            marker.write_all(MARKER.as_bytes())?;
            marker.sync_all()?;
        }
        Err(error) => return Err(error.into()),
        Ok(_) => directory(&root)?,
    }
    // A synchronized checkout may contain another runner's attachment paths.
    // Never claim that tree. A chat may own an independently marked child.
    let scoped = !factory && missing(&root.join(".owner"))?;
    if !scoped {
        verify_owner(&root)?;
    }
    // Only Factory publication needs Git exclusion rules. Chats never inspect
    // the index or modify Git metadata to materialize a user's attachment.
    if factory {
        let common = crate::workspace::common_dir(&workspace)?;
        let info = common.join("info");
        directory(&info)?;
        let exclude = info.join("exclude");
        match fs::symlink_metadata(&exclude) {
            Ok(meta) => ensure!(
                meta.is_file() && exclude.canonicalize()? == exclude,
                "Git-Ausschlussdatei ist nicht regulär"
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let rule = format!("/{ROOT}/");
        if !fs::read_to_string(&exclude)
            .unwrap_or_default()
            .lines()
            .any(|line| line == rule)
        {
            let mut exclusions = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(exclude)?;
            writeln!(exclusions, "\n{rule}")?;
            exclusions.sync_all()?;
        }
    }
    let owner = root.join(owner_name(&workspace, command)?);
    if scoped {
        match fs::create_dir(&owner) {
            Ok(()) => {
                let mut marker = fs::File::create_new(owner.join(".owner"))?;
                marker.write_all(MARKER.as_bytes())?;
                marker.sync_all()?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        directory(&owner)?;
        verify_owner(&owner)?;
    } else {
        directory(&owner)?;
    }
    let dest = owner.join(files_digest(files));
    if !dest.exists() {
        let stage = tempfile::Builder::new()
            .prefix(".stage-")
            .tempdir_in(&owner)?;
        for (index, file) in files.iter().enumerate() {
            let path = stage.path().join(local_name(index, file));
            let mut output = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(path)?;
            output.write_all(&STANDARD.decode(&file.data)?)?;
            output.sync_all()?;
        }
        fs::rename(stage.path(), &dest)?;
        #[cfg(unix)]
        for path in [&dest, &owner, &root, &workspace] {
            fs::File::open(path)?.sync_all()?;
        }
    }
    ensure!(
        fs::symlink_metadata(&dest)?.is_dir() && dest.canonicalize()? == dest,
        "Anhangablage wurde ersetzt"
    );
    let mut manifest = String::new();
    for (index, file) in files.iter().enumerate() {
        let path = dest.join(local_name(index, file));
        let bytes = STANDARD.decode(&file.data)?;
        if missing(&path)? {
            // A surviving batch directory does not guarantee every copy survived.
            let mut copy = tempfile::NamedTempFile::new_in(&dest)?;
            copy.write_all(&bytes)?;
            copy.as_file().sync_all()?;
            if let Err(error) = copy.persist_noclobber(&path) {
                if error.error.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(error.error)
                        .with_context(|| format!("Anhang wiederherstellen: {}", path.display()));
                }
            }
        }
        ensure!(
            fs::symlink_metadata(&path)?.is_file()
                && path.canonicalize()? == path
                && fs::metadata(&path)?.len() == bytes.len() as u64
                && fs::read(&path)? == bytes,
            "Runner-Anhang stimmt nicht mit dem Original überein: {}",
            path.display()
        );
        manifest.push_str(&format!(
            "{}\n",
            serde_json::json!({
                "name": file.name, "mime": file.mime, "bytes": bytes.len(), "path": path
            })
        ));
    }
    Ok(factory_core::embedded_prompt!(
        "shared/runner-input-files.md",
        prompt = text,
        files = manifest
    ))
}

fn missing(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e).with_context(|| format!("Anhang prüfen: {}", path.display())),
    }
}

fn local_name(index: usize, file: &PromptFile) -> String {
    // Never use a user-controlled basename as a filesystem component (Windows included).
    let extension = file
        .name
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .filter(|ext| {
            !ext.is_empty() && ext.len() <= 16 && ext.bytes().all(|c| c.is_ascii_alphanumeric())
        });
    format!(
        "{index:02}{}",
        extension.map(|ext| format!(".{ext}")).unwrap_or_default()
    )
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/input_files/support/restore.rs"
));

pub(crate) fn restore_for_command(
    journal: &crate::journal::Journal,
    workspace: &Path,
    command: &factory_core::RunnerCommand,
) -> Result<()> {
    let session = factory_protocol::directs::is_chat(command).then(|| command.session_root());
    restore_inner(journal, workspace, session)
}

fn restore_inner(
    journal: &crate::journal::Journal,
    workspace: &Path,
    session: Option<CommandId>,
) -> Result<()> {
    let mut after = None;
    while let Some(mut record) = match session {
        Some(root) => journal.session_input_source(workspace, root, after)?,
        None => journal.input_source(workspace, after)?,
    } {
        after = Some(record.command.id);
        let Some(execution) = &record.agent else {
            continue;
        };
        let originals = record.command.agent_spec.iter().map(|spec| &spec.files);
        for files in originals.chain(execution.input_batches.values()) {
            if let Err(error) =
                prepare_inner(workspace, record.command.id, "", files, session.is_none())
            {
                if session.is_none() {
                    return Err(error);
                }
                eprintln!(
                    "Frühere Chat-Anhänge {}/{} in {}: {error:#}",
                    record.command.id,
                    files_digest(files),
                    workspace.display()
                );
            }
        }
        if execution.inputs_cleaned {
            record.agent.as_mut().unwrap().inputs_cleaned = false;
            journal.save(&record)?;
        }
    }
    Ok(())
}

/// One bounded candidate per poll. Never infer task completion from a local result alone.
pub async fn collect(
    factory: &factory_protocol::client::FactoryClient,
    journal: &crate::journal::Journal,
    args: &crate::Args,
    registration: factory_core::RegistrationId,
) -> Result<()> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as u64;
    let Some(mut record) = journal.input_cleanup_candidate(now)? else {
        return Ok(());
    };
    let Some(_claim) = journal.claim_command(&record.command) else {
        return Ok(());
    };
    let effective = crate::setup::effective(args, &record.command)?;
    let args = &effective;
    record.agent.as_mut().unwrap().input_cleanup_after_ms = now.saturating_add(60_000);
    journal.save(&record)?;
    if !factory
        .input_cleanup_allowed(
            record.command.runner_id,
            registration,
            record.command.id,
            record.command.ownership_epoch,
        )
        .await?
    {
        return Ok(());
    }
    let execution = record.agent.as_ref().unwrap();
    if journal.has_live_input_neighbor(Path::new(&execution.workspace.path), record.command.id)? {
        return Ok(());
    }
    let client = factory_opencode::OpenCodeClient::from_registration(
        args.opencode_registration
            .as_ref()
            .context("OpenCode registration missing for input cleanup")?,
    )?;
    ensure!(
        execution.endpoint == client.endpoint(),
        "Input cleanup endpoint changed"
    );
    let id = record.command.session_id();
    if let Some(session) = client.session(&id).await? {
        ensure!(
            session["metadata"]["factory_command"] == record.command.session_root().to_string()
                && execution.matches_session_directory(&record.command, &session),
            "Input cleanup session identity changed"
        );
        if client.active(&id).await? {
            return Ok(());
        }
        for kind in ["inbox", "form", "permission"] {
            if !client
                .session_items(&id, kind)
                .await?
                .as_array()
                .is_some_and(|items| items.is_empty())
            {
                return Ok(());
            }
        }
    }
    tokio::task::block_in_place(|| {
        cleanup(Path::new(&execution.workspace.path), record.command.id)
    })?;
    record.agent.as_mut().unwrap().inputs_cleaned = true;
    journal.save(&record)
}

/// Called only after confirmed runtime termination or an idle, terminal intent.
pub fn cleanup(workspace: &Path, command: CommandId) -> Result<()> {
    if !workspace.exists() {
        return Ok(());
    }
    let resolved = workspace.canonicalize()?;
    ensure!(
        crate::workspace::git_path(&resolved)? == crate::workspace::git_path(workspace)?,
        "Worktree-Pfad wurde ersetzt; keine Bereinigung"
    );
    let workspace = resolved;
    let root = workspace.join(ROOT);
    if !root.try_exists()? {
        return Ok(());
    }
    ensure!(
        fs::symlink_metadata(&root)?.is_dir() && root.canonicalize()? == root,
        "Anhangverzeichnis wurde ersetzt; keine Bereinigung"
    );
    let owner = root.join(owner_name(&workspace, command)?);
    let scoped = missing(&root.join(".owner"))?;
    if !scoped {
        verify_owner(&root)?;
    }
    if !scoped && !owner.try_exists()? {
        return Ok(());
    }
    ensure!(
        fs::symlink_metadata(&owner)?.is_dir() && owner.canonicalize()? == owner,
        "Anhangbesitzer wurde ersetzt; keine Bereinigung"
    );
    if scoped {
        verify_owner(&owner)?;
    }
    fs::remove_dir_all(&owner).context("Runner-Anhänge konnten nicht bereinigt werden")
}

fn owner_name(workspace: &Path, command: CommandId) -> Result<String> {
    let base = workspace
        .ancestors()
        .find(|p| crate::paths::compact(p))
        .unwrap_or(workspace);
    crate::paths::name(base, command)
}

#[cfg(windows)]
pub(crate) fn owned(root: &Path) -> Result<bool> {
    if !root.try_exists()?
        || !fs::symlink_metadata(root)?.is_dir()
        || !root.join(".owner").try_exists()?
    {
        return Ok(false);
    }
    verify_owner(root)?;
    Ok(true)
}

fn verify_owner(root: &Path) -> Result<()> {
    let marker = root.join(".owner");
    ensure!(
        fs::symlink_metadata(&marker)
            .with_context(|| format!("Anhangmarkierung prüfen: {}", marker.display()))?
            .is_file()
            && marker.canonicalize()? == marker
            && fs::read(&marker)? == MARKER.as_bytes(),
        "Anhangverzeichnis gehört nicht diesem Runner; keine Übernahme oder Bereinigung"
    );
    Ok(())
}

/// The Factory has confirmed the whole Intent stream terminal, and the caller
/// owns its stream claim. Unlike per-command cleanup, this also removes the
/// empty ownership container, including originals from a replaced journal.
pub(crate) fn cleanup_terminal_workspace(workspace: &Path) -> Result<()> {
    let root = workspace.join(ROOT);
    if !root.try_exists()? {
        return Ok(());
    }
    ensure!(
        fs::symlink_metadata(&root)?.is_dir() && root.canonicalize()? == root,
        "Anhangverzeichnis wurde ersetzt; keine Bereinigung"
    );
    // Recover a crash after the ownership marker was removed but before rmdir.
    // An empty directory contains no user data, even without the marker.
    if fs::read_dir(&root)?.next().is_none() {
        fs::remove_dir(root)?;
        return Ok(());
    }
    verify_owner(&root)?;
    let mut owners = Vec::new();
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        if entry.file_name() == ".owner" {
            continue;
        }
        let name = entry.file_name();
        let command = if let Some(base) = workspace.ancestors().find(|p| crate::paths::compact(p)) {
            fs::read_to_string(base.join(".ids").join(&name))?.parse::<CommandId>()?
        } else {
            name.to_str()
                .and_then(|name| name.parse::<CommandId>().ok())
                .context("Fremde Datei im Runner-Anhangverzeichnis; keine Bereinigung")?
        };
        ensure!(
            owner_name(workspace, command)? == name.to_string_lossy(),
            "Invalid input owner"
        );
        ensure!(
            entry.file_type()?.is_dir() && entry.path().canonicalize()? == entry.path(),
            "Anhangbesitzer wurde ersetzt; keine Bereinigung"
        );
        owners.push(command);
    }
    for owner in owners {
        cleanup(workspace, owner)?;
    }
    fs::remove_file(root.join(".owner"))?;
    fs::remove_dir(root)?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/input_files/tests.rs"]
mod tests;
