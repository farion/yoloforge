//! Runner-local copies of user input. Originals remain in Factory's durable task payload.
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use factory_core::{files_digest, validate_files, CommandId, PromptFile};
use std::{fs, io::Write, path::Path};

pub(crate) const ROOT: &str = ".factory-inputs";
const MARKER: &str = "Factory runner input cache v1\n";

pub fn verify_untracked(workspace: &Path) -> Result<()> {
    ensure!(crate::workspace::git(workspace, &["ls-files", "--", ROOT])?.is_empty()
        && crate::workspace::git(workspace, &["ls-tree", "HEAD", "--", ROOT]).unwrap_or_default().is_empty(),
        "Runner-Anhänge wurden in Git aufgenommen; vor dem Review aus dem Index/Commit entfernen");
    Ok(())
}

fn directory(path: &Path) -> Result<()> {
    match fs::create_dir(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    ensure!(fs::symlink_metadata(path)?.is_dir() && path.canonicalize()? == path,
        "Anhangverzeichnis ist kein reguläres Runner-Verzeichnis");
    Ok(())
}

/// Deterministic paths and atomic admission make lost prompt receipts retry-safe.
#[cfg(test)]
pub fn prepare(workspace: &Path, command: CommandId, text: &str, files: &[PromptFile]) -> Result<String> {
    prepare_inner(workspace, command, text, files, true)
}

pub(crate) fn prepare_for_command(workspace: &Path, command: &factory_core::RunnerCommand,
    text: &str, files: &[PromptFile]) -> Result<String> {
    prepare_inner(workspace, command.id, text, files, !factory_protocol::directs::is_chat(command))
}

fn prepare_inner(workspace: &Path, command: CommandId, text: &str, files: &[PromptFile], factory: bool) -> Result<String> {
    if files.is_empty() { return Ok(text.into()); }
    validate_files(files).map_err(anyhow::Error::msg)?;
    let workspace = workspace.canonicalize()?;
    if factory { verify_untracked(&workspace)?; }
    let root = workspace.join(ROOT);
    match fs::symlink_metadata(&root) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            directory(&root)?;
            let mut marker = fs::OpenOptions::new().create_new(true).write(true).open(root.join(".owner"))?;
            marker.write_all(MARKER.as_bytes())?;
            marker.sync_all()?;
        }
        Err(error) => return Err(error.into()),
        Ok(_) => directory(&root)?,
    }
    verify_owner(&root)?;
    // Only Factory publication needs Git exclusion rules. Chats never inspect
    // the index or modify Git metadata to materialize a user's attachment.
    if factory {
        let common = crate::workspace::common_dir(&workspace)?;
        let info = common.join("info");
        directory(&info)?;
        let exclude = info.join("exclude");
        match fs::symlink_metadata(&exclude) {
            Ok(meta) => ensure!(meta.is_file() && exclude.canonicalize()? == exclude,
                "Git-Ausschlussdatei ist nicht regulär"),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let rule = format!("/{ROOT}/");
        if !fs::read_to_string(&exclude).unwrap_or_default().lines().any(|line| line == rule) {
            let mut exclusions = fs::OpenOptions::new().create(true).append(true).open(exclude)?;
            writeln!(exclusions, "\n{rule}")?;
            exclusions.sync_all()?;
        }
    }
    let owner = root.join(command.to_string());
    directory(&owner)?;
    let dest = owner.join(files_digest(files));
    if !dest.exists() {
        let stage = tempfile::Builder::new().prefix(".stage-").tempdir_in(&owner)?;
        for (index, file) in files.iter().enumerate() {
            let path = stage.path().join(local_name(index, file));
            let mut output = fs::OpenOptions::new().create_new(true).write(true).open(path)?;
            output.write_all(&STANDARD.decode(&file.data)?)?;
            output.sync_all()?;
        }
        fs::rename(stage.path(), &dest)?;
        #[cfg(unix)]
        for path in [&dest, &owner, &root, &workspace] {
            fs::File::open(path)?.sync_all()?;
        }
    }
    ensure!(fs::symlink_metadata(&dest)?.is_dir() && dest.canonicalize()? == dest,
        "Anhangablage wurde ersetzt");
    let mut manifest = String::new();
    for (index, file) in files.iter().enumerate() {
        let path = dest.join(local_name(index, file));
        let bytes = STANDARD.decode(&file.data)?;
        ensure!(fs::symlink_metadata(&path)?.is_file() && path.canonicalize()? == path
            && fs::metadata(&path)?.len() == bytes.len() as u64 && fs::read(&path)? == bytes,
            "Runner-Anhang stimmt nicht mit dem Original überein");
        manifest.push_str(&format!("{}\n", serde_json::json!({
            "name": file.name, "mime": file.mime, "bytes": bytes.len(), "path": path
        })));
    }
    Ok(factory_core::embedded_prompt!("shared/runner-input-files.md", prompt = text, files = manifest))
}

fn local_name(index: usize, file: &PromptFile) -> String {
    // Never use a user-controlled basename as a filesystem component (Windows included).
    let extension = file.name.rsplit_once('.').map(|(_, ext)| ext)
        .filter(|ext| !ext.is_empty() && ext.len() <= 16 && ext.bytes().all(|c| c.is_ascii_alphanumeric()));
    format!("{index:02}{}", extension.map(|ext| format!(".{ext}")).unwrap_or_default())
}

/// Reopening a completed session restores earlier paths, including queued attachments.
#[cfg(test)]
pub fn restore(journal: &crate::journal::Journal, workspace: &Path) -> Result<()> {
    restore_inner(journal, workspace, None)
}

pub(crate) fn restore_for_command(journal: &crate::journal::Journal, workspace: &Path,
    command: &factory_core::RunnerCommand) -> Result<()> {
    let session = factory_protocol::directs::is_chat(command).then(||command.session_root());
    restore_inner(journal, workspace, session)
}

fn restore_inner(journal: &crate::journal::Journal, workspace: &Path, session: Option<CommandId>) -> Result<()> {
    let mut after=None;
    while let Some(mut record)=match session {
        Some(root)=>journal.session_input_source(workspace,root,after)?,
        None=>journal.input_source(workspace,after)?,
    } {
        after=Some(record.command.id);
        let Some(execution) = &record.agent else { continue; };
        if let Some(spec) = &record.command.agent_spec {
            prepare_inner(workspace, record.command.id, "", &spec.files, session.is_none())?;
        }
        for files in execution.input_batches.values() {
            prepare_inner(workspace, record.command.id, "", files, session.is_none())?;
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
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as u64;
    let Some(mut record) = journal.input_cleanup_candidate(now)? else { return Ok(()); };
    let Some(_claim) = journal.claim_command(&record.command) else { return Ok(()); };
    let effective = crate::setup::effective(args, &record.command)?;
    let args = &effective;
    record.agent.as_mut().unwrap().input_cleanup_after_ms = now.saturating_add(60_000);
    journal.save(&record)?;
    if !factory.input_cleanup_allowed(record.command.runner_id, registration, record.command.id,
        record.command.ownership_epoch).await? { return Ok(()); }
    let execution = record.agent.as_ref().unwrap();
    if journal.has_live_input_neighbor(Path::new(&execution.workspace.path),record.command.id)? {
        return Ok(());
    }
    let client = factory_opencode::OpenCodeClient::from_registration(
        args.opencode_registration.as_ref().context("OpenCode registration missing for input cleanup")?,
    )?;
    ensure!(execution.endpoint == client.endpoint(), "Input cleanup endpoint changed");
    let id = record.command.session_id();
    if let Some(session) = client.session(&id).await? {
        ensure!(session["metadata"]["factory_command"] == record.command.session_root().to_string()
            && execution.matches_session_directory(&record.command, &session),
            "Input cleanup session identity changed");
        if client.active(&id).await? { return Ok(()); }
        for kind in ["inbox", "form", "permission"] {
            if !client.session_items(&id, kind).await?.as_array().is_some_and(|items| items.is_empty()) {
                return Ok(());
            }
        }
    }
    tokio::task::block_in_place(|| cleanup(Path::new(&execution.workspace.path), record.command.id))?;
    record.agent.as_mut().unwrap().inputs_cleaned = true;
    journal.save(&record)
}

/// Called only after confirmed runtime termination or an idle, terminal intent.
pub fn cleanup(workspace: &Path, command: CommandId) -> Result<()> {
    if !workspace.exists() { return Ok(()); }
    let resolved = workspace.canonicalize()?;
    ensure!(crate::workspace::git_path(&resolved)? == crate::workspace::git_path(workspace)?,
        "Worktree-Pfad wurde ersetzt; keine Bereinigung");
    let workspace = resolved;
    let root = workspace.join(ROOT);
    if !root.try_exists()? { return Ok(()); }
    ensure!(fs::symlink_metadata(&root)?.is_dir() && root.canonicalize()? == root,
        "Anhangverzeichnis wurde ersetzt; keine Bereinigung");
    verify_owner(&root)?;
    let owner = root.join(command.to_string());
    if !owner.try_exists()? { return Ok(()); }
    ensure!(fs::symlink_metadata(&owner)?.is_dir() && owner.canonicalize()? == owner,
        "Anhangbesitzer wurde ersetzt; keine Bereinigung");
    fs::remove_dir_all(&owner).context("Runner-Anhänge konnten nicht bereinigt werden")
}

fn verify_owner(root: &Path) -> Result<()> {
    let marker = root.join(".owner");
    ensure!(fs::symlink_metadata(&marker)?.is_file() && marker.canonicalize()? == marker
        && fs::read(&marker)? == MARKER.as_bytes(),
        "Anhangverzeichnis gehört nicht diesem Runner; keine Übernahme oder Bereinigung");
    Ok(())
}

/// The Factory has confirmed the whole Intent stream terminal, and the caller
/// owns its stream claim. Unlike per-command cleanup, this also removes the
/// empty ownership container, including originals from a replaced journal.
pub(crate) fn cleanup_terminal_workspace(workspace: &Path) -> Result<()> {
    let root=workspace.join(ROOT);
    if !root.try_exists()? {return Ok(());}
    ensure!(fs::symlink_metadata(&root)?.is_dir() && root.canonicalize()?==root,
        "Anhangverzeichnis wurde ersetzt; keine Bereinigung");
    // Recover a crash after the ownership marker was removed but before rmdir.
    // An empty directory contains no user data, even without the marker.
    if fs::read_dir(&root)?.next().is_none() {
        fs::remove_dir(root)?;
        return Ok(());
    }
    verify_owner(&root)?;
    let mut owners=Vec::new();
    for entry in fs::read_dir(&root)? {
        let entry=entry?;
        if entry.file_name()==".owner" {continue;}
        let command=entry.file_name().to_str().and_then(|name|name.parse::<CommandId>().ok())
            .context("Fremde Datei im Runner-Anhangverzeichnis; keine Bereinigung")?;
        ensure!(entry.file_type()?.is_dir() && entry.path().canonicalize()?==entry.path(),
            "Anhangbesitzer wurde ersetzt; keine Bereinigung");
        owners.push(command);
    }
    for owner in owners {cleanup(workspace,owner)?;}
    fs::remove_file(root.join(".owner"))?;
    fs::remove_dir(root)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_workspace_cleanup_removes_all_owned_inputs_and_recovers_empty_container() {
        let directory=tempfile::tempdir().unwrap();
        let workspace=directory.path().canonicalize().unwrap();
        let root=workspace.join(ROOT);
        fs::create_dir(&root).unwrap();
        fs::write(root.join(".owner"),MARKER).unwrap();
        for _ in 0..2 {
            let owner=root.join(CommandId::new().to_string());
            fs::create_dir(&owner).unwrap();
            fs::write(owner.join("attachment"),"original").unwrap();
        }
        cleanup_terminal_workspace(&workspace).unwrap();
        assert!(!root.exists());
        fs::create_dir(&root).unwrap();
        cleanup_terminal_workspace(&workspace).unwrap();
        cleanup_terminal_workspace(&workspace).unwrap();
        assert!(!root.exists());
    }

    #[test]
    fn chat_attachments_and_restoration_never_probe_or_modify_git() {
        use factory_core::{ProjectId, RunnerId, StreamId};
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let checkout = dir.path().join("checkout");
        fs::create_dir(&checkout).unwrap();
        fs::write(checkout.join(".git"), "No Git access allowed").unwrap();
        let runner = RunnerId::new();
        let journal = crate::journal::Journal::open(&dir.path().join("journal"), "http://127.0.0.1:1", runner).unwrap();
        let file = PromptFile::from_bytes("notes.txt".into(), b"original attachment").unwrap();
        let mut record = journal.receive(serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1,
            "workspace_spec":{"project_id":ProjectId::new(),"branch":factory_protocol::directs::CHECKOUT_WORKSPACE,"base_branch":"main"},
            "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"Read notes","files":[file],
                "profile":factory_core::ExecutionProfile::default()}
        })).unwrap()).unwrap();
        let files = &record.command.agent_spec.as_ref().unwrap().files;
        let prompt = prepare_for_command(&checkout, &record.command, "Read notes", files).unwrap();
        let canonical = checkout.canonicalize().unwrap();
        record.agent = Some(serde_json::from_value(json!({
            "workspace":{"path":crate::workspace::git_path(&canonical).unwrap(),
                "branch":factory_protocol::directs::CHECKOUT_WORKSPACE,"base_commit":""},
            "endpoint":"http://127.0.0.1:1","session_attempted":true,"prompt_attempted":true
        })).unwrap());
        journal.save(&record).unwrap();
        cleanup(&canonical, record.command.id).unwrap();
        restore_for_command(&journal, &canonical, &record.command).unwrap();
        let files = &record.command.agent_spec.as_ref().unwrap().files;
        assert_eq!(prepare_for_command(&checkout, &record.command, "Read notes", files).unwrap(), prompt);
        let attachment = canonical.join(ROOT).join(record.command.id.to_string()).join(files_digest(files)).join("00.txt");
        assert_eq!(fs::read(attachment).unwrap(), b"original attachment");
        assert_eq!(fs::read_to_string(checkout.join(".git")).unwrap(), "No Git access allowed");
    }

    fn workspace() -> tempfile::TempDir {
        // Match production's canonical workspace paths: macOS temp roots can
        // traverse /var symlinks, and Windows temp roots can use short names.
        let dir = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        crate::workspace::git(dir.path(), &["init"]).unwrap();
        dir
    }

    #[test]
    fn new_chat_skips_checkout_history_and_continuation_restores_only_its_session_files() {
        use crate::journal::Journal;
        use factory_core::*;
        use serde_json::json;
        let state = tempfile::tempdir().unwrap();
        let checkout = tempfile::tempdir().unwrap();
        let workspace = checkout.path().canonicalize().unwrap();
        let runner = RunnerId::new();
        let path = state.path().join("journal.db");
        let journal = Journal::open(&path, "http://test", runner).unwrap();
        let files = vec![PromptFile::from_bytes("note.txt".into(), b"original").unwrap()];
        let root = CommandId::new();
        let stream = StreamId::new();
        let old_root = CommandId::new();
        let mut records = Vec::new();
        // Include another native session in the SAME stream as well as a
        // separate chat in the same checkout. Neither belongs to this history.
        for (id, owner, continuation, has_files) in [
            (old_root, stream, None, true),
            (CommandId::new(), StreamId::new(), None, true),
            (root, stream, None, false),
            (CommandId::new(), stream, Some(root), true),
            (CommandId::new(), stream, Some(root), false),
        ] {
            let mut command: RunnerCommand = serde_json::from_value(json!({
                "id":id,"stream_id":owner,"runner_id":runner,"ownership_epoch":1,
                "kind":"run_agent","state":"pending","created_unix_ms":1,
                "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"hello",
                    "profile":ExecutionProfile::default(),"files":if has_files {files.clone()} else {vec![]}}
            })).unwrap();
            command.agent_spec.as_mut().unwrap().continuation = continuation.map(|root_command_id|
                SessionContinuation {root_command_id,previous_command_id:root_command_id});
            let mut record = journal.receive(command).unwrap();
            record.agent = Some(serde_json::from_value(json!({
                "workspace":{"path":workspace,"branch":"chat-checkout","base_commit":""},
                "endpoint":"http://test","session_attempted":true,"prompt_attempted":true,"inputs_cleaned":true,
                "input_batches":if id==root {json!({files_digest(&files):files})} else {json!({})}
            })).unwrap());
            journal.save(&record).unwrap();
            records.push(record);
        }
        // The text-only initial prompt has no inherited files. It must not
        // restore older sessions even when they use the same stream/checkout.
        let mut fresh = records[0].command.clone();
        fresh.id = CommandId::new();
        fresh.agent_spec.as_mut().unwrap().files.clear();
        journal.receive(fresh.clone()).unwrap();
        restore_for_command(&journal, &workspace, &fresh).unwrap();
        assert!(!workspace.join(ROOT).exists());
        drop(journal);
        let journal = Journal::open(&path, "http://test", runner).unwrap();
        restore_for_command(&journal, &workspace, &records[3].command).unwrap();
        for (index, record) in records.iter().enumerate() {
            let restored = matches!(index, 2 | 3);
            assert_eq!(workspace.join(ROOT).join(record.command.id.to_string()).exists(), restored);
            assert_eq!(journal.record(record.command.id).unwrap().unwrap().agent.unwrap().inputs_cleaned, !restored);
        }
    }

    #[test]
    fn exact_bytes_stable_paths_duplicate_names_and_no_git_changes() {
        let dir = workspace();
        let command = CommandId::new();
        let files = vec![PromptFile::from_bytes("clip.mkv".into(), b"video").unwrap(),
            PromptFile::from_bytes("clip.mkv".into(), b"other").unwrap()];
        let prompt = prepare(dir.path(), command, "Inspect", &files).unwrap();
        assert_eq!(prompt, prepare(dir.path(), command, "Inspect", &files).unwrap());
        assert!(prompt.contains("00.mkv") && prompt.contains("01.mkv"));
        assert!(crate::workspace::git(dir.path(), &["status", "--porcelain"]).unwrap().is_empty());
        crate::workspace::git(dir.path(), &["add", "--all"]).unwrap();
        assert!(crate::workspace::git(dir.path(), &["ls-files"]).unwrap().is_empty());
        let other = CommandId::new();
        prepare(dir.path(), other, "", &files).unwrap();
        cleanup(dir.path(), command).unwrap();
        assert!(dir.path().join(ROOT).join(other.to_string()).exists());
        assert_eq!(prompt, prepare(dir.path(), command, "Inspect", &files).unwrap());
    }

    #[test]
    fn modified_copy_blocks_delivery_instead_of_overwriting() {
        let dir = workspace();
        let command = CommandId::new();
        let files = vec![PromptFile::from_bytes("clip.mkv".into(), b"video").unwrap()];
        prepare(dir.path(), command, "", &files).unwrap();
        let path = dir.path().join(ROOT).join(command.to_string()).join(files_digest(&files)).join("00.mkv");
        fs::write(&path, "changed").unwrap();
        assert!(prepare(dir.path(), command, "", &files).is_err());
        assert_eq!(fs::read(path).unwrap(), b"changed");
    }

    #[test]
    fn queued_originals_survive_restart_cleanup_and_reopening() {
        use crate::journal::Journal;
        use factory_core::*;
        let dir = workspace();
        let state = tempfile::tempdir().unwrap();
        let path = state.path().join("journal.db");
        let runner = RunnerId::new();
        let command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id": CommandId::new(), "stream_id": StreamId::new(), "runner_id": runner,
            "ownership_epoch": 1, "kind": "run_agent", "state": "pending", "created_unix_ms": 1
        })).unwrap();
        let files = vec![PromptFile::from_bytes("clip.mkv".into(), b"queued video").unwrap()];
        let journal = Journal::open(&path, "http://localhost", runner).unwrap();
        let mut record = journal.receive(command.clone()).unwrap();
        record.agent = Some(serde_json::from_value(serde_json::json!({
            "workspace": {"path":dir.path(), "branch":"factory/test", "base_commit":"a".repeat(40)},
            "endpoint":"http://localhost", "session_attempted":true, "prompt_attempted":true,
            "input_prompt":"Original prompt", "input_batches":{files_digest(&files):files}
        })).unwrap());
        record.result = Some(OpenCodeStatus::NotConfigured.into());
        record.reported = true;
        record.archive.finished = true;
        journal.save(&record).unwrap();
        restore(&journal, dir.path()).unwrap();
        let copy = dir.path().join(ROOT).join(command.id.to_string()).join(files_digest(&files)).join("00.mkv");
        assert_eq!(fs::read(&copy).unwrap(), b"queued video");
        assert!(journal.input_cleanup_candidate(0).unwrap().is_some());
        assert_eq!(journal.input_cleanup_deadline().unwrap(),Some(0));
        record.agent.as_mut().unwrap().input_cleanup_after_ms=1_798_150_000_123;
        journal.save(&record).unwrap();
        assert_eq!(journal.input_cleanup_deadline().unwrap(),Some(1_798_150_000_123));
        assert!(journal.input_cleanup_candidate(1_798_150_000_122).unwrap().is_none());
        assert!(journal.input_cleanup_candidate(1_798_150_000_123).unwrap().is_some());
        cleanup(dir.path(), command.id).unwrap();
        record.agent.as_mut().unwrap().inputs_cleaned = true;
        journal.save(&record).unwrap();
        assert!(journal.input_cleanup_candidate(0).unwrap().is_none());
        assert_eq!(journal.input_cleanup_deadline().unwrap(),None);
        drop(journal);
        assert!(!copy.exists());
        let journal = Journal::open(&path, "http://localhost", runner).unwrap();
        restore(&journal, dir.path()).unwrap();
        assert_eq!(fs::read(copy).unwrap(), b"queued video");
        assert!(!journal.record(command.id).unwrap().unwrap().agent.unwrap().inputs_cleaned);
    }

    #[test]
    fn preexisting_unowned_directory_is_not_adopted_or_deleted() {
        let dir = workspace();
        fs::create_dir(dir.path().join(ROOT)).unwrap();
        fs::write(dir.path().join(ROOT).join("user.txt"), "keep").unwrap();
        let command = CommandId::new();
        let files = vec![PromptFile::from_bytes("clip.mkv".into(), b"video").unwrap()];
        assert!(prepare(dir.path(), command, "", &files).is_err());
        assert!(cleanup(dir.path(), command).is_err());
        assert_eq!(fs::read(dir.path().join(ROOT).join("user.txt")).unwrap(), b"keep");
    }

    #[test]
    fn forced_input_staging_is_rejected_before_publication() {
        let dir = workspace();
        let command = CommandId::new();
        let files = vec![PromptFile::from_bytes("clip.mkv".into(), b"video").unwrap()];
        prepare(dir.path(), command, "", &files).unwrap();
        crate::workspace::git(dir.path(), &["add", "--force", "--", ROOT]).unwrap();
        assert!(verify_untracked(dir.path()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_workspace_is_rejected_without_deleting_inputs() {
        let dir = workspace();
        let alias = tempfile::tempdir().unwrap();
        let path = alias.path().join("workspace");
        std::os::unix::fs::symlink(dir.path(), &path).unwrap();
        let command = CommandId::new();
        let files = vec![PromptFile::from_bytes("clip.mkv".into(), b"video").unwrap()];
        prepare(dir.path(), command, "", &files).unwrap();
        assert!(cleanup(&path, command).is_err());
        let copy = dir.path().join(ROOT).join(command.to_string()).join(files_digest(&files)).join("00.mkv");
        assert_eq!(fs::read(copy).unwrap(), b"video");
        cleanup(dir.path(), command).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn dangling_git_exclude_symlink_never_creates_its_target() {
        let dir = workspace();
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("not-created");
        let exclude = dir.path().join(".git/info/exclude");
        fs::remove_file(&exclude).unwrap();
        std::os::unix::fs::symlink(&target, exclude).unwrap();
        let files = vec![PromptFile::from_bytes("clip.mkv".into(), b"video").unwrap()];
        assert!(prepare(dir.path(), CommandId::new(), "", &files).is_err());
        assert!(!target.exists());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_root_is_rejected_without_writing_or_deleting_outside() {
        let dir = workspace();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join(ROOT)).unwrap();
        let command = CommandId::new();
        let files = vec![PromptFile::from_bytes("clip.mkv".into(), b"video").unwrap()];
        assert!(prepare(dir.path(), command, "", &files).is_err());
        assert!(cleanup(dir.path(), command).is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }
}
