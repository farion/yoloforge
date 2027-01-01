use super::*;

#[path = "snapshots.rs"]
mod snapshots;

#[test]
fn terminal_workspace_cleanup_removes_all_owned_inputs_and_recovers_empty_container() {
    let directory = tempfile::tempdir().unwrap();
    let workspace = directory.path().canonicalize().unwrap();
    let root = workspace.join(ROOT);
    fs::create_dir(&root).unwrap();
    fs::write(root.join(".owner"), MARKER).unwrap();
    for _ in 0..2 {
        let owner = root.join(CommandId::new().to_string());
        fs::create_dir(&owner).unwrap();
        fs::write(owner.join("attachment"), "original").unwrap();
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
    let journal =
        crate::journal::Journal::open(&dir.path().join("journal"), "http://127.0.0.1:1", runner)
            .unwrap();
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
    let manifest = prompt
        .lines()
        .find_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .unwrap();
    let attachment = Path::new(manifest["path"].as_str().unwrap());
    let owner = attachment.parent().unwrap().parent().unwrap();
    let root = owner.parent().unwrap();
    let canonical = checkout.canonicalize().unwrap();
    // The execution journal and restoration both use the Workspace path,
    // while attachment I/O resolves that path to its filesystem identity.
    let workspace_path = crate::workspace::git_path(&canonical).unwrap();
    let workspace = Path::new(workspace_path.as_ref());
    record.agent = Some(
        serde_json::from_value(json!({
            "workspace":{"path":workspace_path,
                "branch":factory_protocol::directs::CHECKOUT_WORKSPACE,"base_commit":""},
            "endpoint":"http://127.0.0.1:1","session_attempted":true,"prompt_attempted":true
        }))
        .unwrap(),
    );
    journal.save(&record).unwrap();
    cleanup(&canonical, record.command.id).unwrap();
    assert!(!attachment.exists());
    restore_for_command(&journal, workspace, &record.command).unwrap();
    assert_eq!(fs::read(attachment).unwrap(), b"original attachment");
    let files = &record.command.agent_spec.as_ref().unwrap().files;
    assert_eq!(
        prepare_for_command(&checkout, &record.command, "Read notes", files).unwrap(),
        prompt
    );
    fs::remove_file(attachment).unwrap();
    restore_for_command(&journal, workspace, &record.command).unwrap();
    assert_eq!(fs::read(attachment).unwrap(), b"original attachment");
    fs::write(attachment, "edited").unwrap();
    restore_for_command(&journal, workspace, &record.command).unwrap();
    assert_eq!(fs::read(attachment).unwrap(), b"edited");
    assert!(prepare_for_command(&checkout, &record.command, "Read notes", files).is_err());

    // Synced short paths without the local runner's root marker.
    fs::remove_file(root.join(".owner")).unwrap();
    let prefix = &record.command.id.to_string()[..8];
    let foreign = root.join(if owner.ends_with(prefix) {
        format!("{prefix}-1")
    } else {
        prefix.to_owned()
    });
    fs::rename(owner, &foreign).unwrap();
    restore_for_command(&journal, workspace, &record.command).unwrap();
    assert_eq!(fs::read(attachment).unwrap(), b"original attachment");
    assert!(!root.join(".owner").exists());
    cleanup(&canonical, record.command.id).unwrap();
    let foreign_file = foreign.join(attachment.strip_prefix(owner).unwrap());
    assert_eq!(fs::read(foreign_file).unwrap(), b"edited");
    assert!(!attachment.exists());
    assert_eq!(
        fs::read_to_string(checkout.join(".git")).unwrap(),
        "No Git access allowed"
    );
}

#[test]
fn android_chat_log_is_readable_at_the_path_given_to_the_agent() {
    use factory_core::{ExecutionProfile, RunnerCommand, RunnerId, StreamId};
    use serde_json::{json, Value};
    let checkout = tempfile::tempdir().unwrap();
    let log = "[Android] Verbindung fehlgeschlagen\n";
    let mut command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1,
        "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"Bitte Logs prüfen",
            "profile":ExecutionProfile::default(),
            "files":[{"name":"yoloforge-android.log","mime":"text/plain","data":STANDARD.encode(log)}]}
    }))
    .unwrap();
    let spec = command.agent_spec.as_ref().unwrap();
    let input = prepare_for_command(checkout.path(), &command, &spec.prompt, &spec.files).unwrap();
    let manifest: Value = input
        .lines()
        .find_map(|line| serde_json::from_str(line).ok())
        .unwrap();
    assert_eq!(manifest["name"], "yoloforge-android.log");
    assert_eq!(manifest["mime"], "text/plain");
    assert_eq!(
        fs::read_to_string(manifest["path"].as_str().unwrap()).unwrap(),
        log
    );

    command.id = CommandId::new();
    command.agent_spec.as_mut().unwrap().files.clear();
    let spec = command.agent_spec.as_ref().unwrap();
    let input = prepare_for_command(checkout.path(), &command, &spec.prompt, &spec.files).unwrap();
    assert_eq!(input, "Bitte Logs prüfen");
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
        command.agent_spec.as_mut().unwrap().continuation =
            continuation.map(|root_command_id| SessionContinuation {
                root_command_id,
                previous_command_id: root_command_id,
            });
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
        assert_eq!(
            workspace
                .join(ROOT)
                .join(record.command.id.to_string())
                .exists(),
            restored
        );
        assert_eq!(
            journal
                .record(record.command.id)
                .unwrap()
                .unwrap()
                .agent
                .unwrap()
                .inputs_cleaned,
            !restored
        );
    }
}

#[test]
fn exact_bytes_stable_paths_duplicate_names_and_no_git_changes() {
    let dir = workspace();
    let command = CommandId::new();
    let files = vec![
        PromptFile::from_bytes("clip.mkv".into(), b"video").unwrap(),
        PromptFile::from_bytes("clip.mkv".into(), b"other").unwrap(),
    ];
    let prompt = prepare(dir.path(), command, "Inspect", &files).unwrap();
    assert_eq!(
        prompt,
        prepare(dir.path(), command, "Inspect", &files).unwrap()
    );
    assert!(prompt.contains("00.mkv") && prompt.contains("01.mkv"));
    assert!(
        crate::workspace::git(dir.path(), &["status", "--porcelain"])
            .unwrap()
            .is_empty()
    );
    crate::workspace::git(dir.path(), &["add", "--all"]).unwrap();
    assert!(crate::workspace::git(dir.path(), &["ls-files"])
        .unwrap()
        .is_empty());
    let other = CommandId::new();
    prepare(dir.path(), other, "", &files).unwrap();
    cleanup(dir.path(), command).unwrap();
    assert!(dir.path().join(ROOT).join(other.to_string()).exists());
    assert_eq!(
        prompt,
        prepare(dir.path(), command, "Inspect", &files).unwrap()
    );
}

#[test]
fn modified_copy_blocks_delivery_instead_of_overwriting() {
    let dir = workspace();
    let command = CommandId::new();
    let files = vec![PromptFile::from_bytes("clip.mkv".into(), b"video").unwrap()];
    prepare(dir.path(), command, "", &files).unwrap();
    let path = dir
        .path()
        .join(ROOT)
        .join(command.to_string())
        .join(files_digest(&files))
        .join("00.mkv");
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
    let command = crate::dispatch_tests::agent_command(runner, CommandState::Pending);
    let files = vec![PromptFile::from_bytes("clip.mkv".into(), b"queued video").unwrap()];
    let journal = Journal::open(&path, "http://localhost", runner).unwrap();
    let mut record = journal.receive(command.clone()).unwrap();
    record.agent = Some(
        serde_json::from_value(serde_json::json!({
            "workspace": {"path":dir.path(), "branch":"factory/test", "base_commit":"a".repeat(40)},
            "endpoint":"http://localhost", "session_attempted":true, "prompt_attempted":true,
            "input_prompt":"Original prompt", "input_batches":{files_digest(&files):files}
        }))
        .unwrap(),
    );
    record.result = Some(OpenCodeStatus::NotConfigured.into());
    record.reported = true;
    record.archive.finished = true;
    journal.save(&record).unwrap();
    restore(&journal, dir.path()).unwrap();
    let copy = dir
        .path()
        .join(ROOT)
        .join(command.id.to_string())
        .join(files_digest(&files))
        .join("00.mkv");
    assert_eq!(fs::read(&copy).unwrap(), b"queued video");
    assert!(journal.input_cleanup_candidate(0).unwrap().is_some());
    assert_eq!(journal.input_cleanup_deadline().unwrap(), Some(0));
    record.agent.as_mut().unwrap().input_cleanup_after_ms = 1_798_150_000_123;
    journal.save(&record).unwrap();
    assert_eq!(
        journal.input_cleanup_deadline().unwrap(),
        Some(1_798_150_000_123)
    );
    assert!(journal
        .input_cleanup_candidate(1_798_150_000_122)
        .unwrap()
        .is_none());
    assert!(journal
        .input_cleanup_candidate(1_798_150_000_123)
        .unwrap()
        .is_some());
    cleanup(dir.path(), command.id).unwrap();
    record.agent.as_mut().unwrap().inputs_cleaned = true;
    journal.save(&record).unwrap();
    assert!(journal.input_cleanup_candidate(0).unwrap().is_none());
    assert_eq!(journal.input_cleanup_deadline().unwrap(), None);
    drop(journal);
    assert!(!copy.exists());
    let journal = Journal::open(&path, "http://localhost", runner).unwrap();
    restore(&journal, dir.path()).unwrap();
    assert_eq!(fs::read(copy).unwrap(), b"queued video");
    assert!(
        !journal
            .record(command.id)
            .unwrap()
            .unwrap()
            .agent
            .unwrap()
            .inputs_cleaned
    );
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
    assert_eq!(
        fs::read(dir.path().join(ROOT).join("user.txt")).unwrap(),
        b"keep"
    );
}

#[test]
fn forced_input_staging_is_detected_for_cleanup() {
    let dir = workspace();
    let command = CommandId::new();
    let files = vec![PromptFile::from_bytes("clip.mkv".into(), b"video").unwrap()];
    prepare(dir.path(), command, "", &files).unwrap();
    crate::workspace::git(dir.path(), &["add", "--force", "--", ROOT]).unwrap();
    assert!(verify_untracked(dir.path()).is_err());
}

#[test]
fn snapshot_excludes_untracked_staged_and_committed_inputs_without_changing_workspace() {
    use crate::workspace::{git, git_env};
    for tracked in 0..3 {
        let dir = workspace();
        let path = dir.path();
        fs::write(path.join("source.txt"), "base").unwrap();
        git(path, &["add", "."]).unwrap();
        git(
            path,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-m",
                "base",
            ],
        )
        .unwrap();
        let command = CommandId::new();
        let files = vec![PromptFile::from_bytes("clip.mkv".into(), b"video").unwrap()];
        prepare(path, command, "", &files).unwrap();
        if tracked > 0 {
            git(path, &["add", "--force", "--", ROOT]).unwrap();
        }
        if tracked == 2 {
            git(
                path,
                &[
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.com",
                    "commit",
                    "-m",
                    "accidentally tracked inputs",
                ],
            )
            .unwrap();
        }
        fs::write(path.join("source.txt"), "implementation").unwrap();
        let status = git(path, &["status", "--porcelain"]).unwrap();
        let head = git(path, &["rev-parse", "HEAD"]).unwrap();
        let index = git(path, &["ls-files", "--stage"]).unwrap();
        let temporary = tempfile::tempdir().unwrap();
        let index_path = temporary.path().join("snapshot-index");
        let index_path = crate::workspace::git_path(&index_path).unwrap();
        let env = [("GIT_INDEX_FILE", index_path.as_ref())];
        for _ in 0..2 {
            stage_snapshot(path, &env).unwrap();
            let tree = git_env(path, &["write-tree"], &env).unwrap();
            assert!(git(path, &["ls-tree", "-r", &tree, "--", ROOT])
                .unwrap()
                .is_empty());
            assert_eq!(
                git(path, &["show", &format!("{tree}:source.txt")]).unwrap(),
                "implementation"
            );
        }
        assert_eq!(git(path, &["status", "--porcelain"]).unwrap(), status);
        assert_eq!(git(path, &["rev-parse", "HEAD"]).unwrap(), head);
        assert_eq!(git(path, &["ls-files", "--stage"]).unwrap(), index);
        // Restoring attachments after a restart must not reintroduce a Git gate.
        prepare(path, command, "", &files).unwrap();
        let copy = path
            .join(ROOT)
            .join(command.to_string())
            .join(files_digest(&files))
            .join("00.mkv");
        assert_eq!(fs::read(copy).unwrap(), b"video");
    }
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
    let copy = dir
        .path()
        .join(ROOT)
        .join(command.to_string())
        .join(files_digest(&files))
        .join("00.mkv");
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
