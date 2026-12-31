use super::*;
use clap::Parser;

#[test]
fn interrupted_snapshot_is_never_an_integration_source_even_after_restart() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("journal");
    let runner = RunnerId::new();
    let command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1,
        "agent_spec":{"role":"implementer","prompt":"Finish feature","profile":ExecutionProfile::default()}
    })).unwrap();
    let journal = Journal::open(&path, "http://factory.invalid", runner).unwrap();
    let mut source = journal.receive(command.clone()).unwrap();
    source.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: command.session_id(),
            message_id: agent_message_id(command.id),
            phase: AgentPhase::Succeeded,
            summary: format!(
                "{PUBLICATION_PREPARED_PREFIX}\n{SESSION_STOPPED_PREFIX}\nPartial work"
            ),
        },
    });
    journal.save(&source).unwrap();
    drop(journal);
    let journal = Journal::open(&path, "http://factory.invalid", runner).unwrap();
    let error = source_plan(&journal, &source, command.id).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Interrupted implementation must resume"),
        "Reject the intermediate execution before reading or publishing a snapshot: {error:#}"
    );
}

#[test]
fn intent_prefix_preserves_the_message_and_is_not_duplicated() {
    let body = "Bla blupp\n\nDetails";
    let prefixed = "YOLO-123: Bla blupp\n\nDetails";
    assert_eq!(intent_commit_message(body, Some("YOLO-123")), prefixed);
    assert_eq!(
        intent_commit_message("\n  \nBla blupp\n\nDetails", Some("YOLO-123")),
        prefixed
    );
    assert_eq!(intent_commit_message(prefixed, Some("YOLO-123")), prefixed);
    assert_eq!(intent_commit_message(body, None), body);
}
struct Fixture {
    _dir: tempfile::TempDir,
    journal: Journal,
    args: Args,
    record: Record,
    work: PathBuf,
    target: PathBuf,
}
async fn fixture() -> Fixture {
    fixture_with(|_| {}).await
}
async fn fixture_with(configure: impl FnOnce(&mut RunnerCommand)) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    let path = dir.path().join("journal");
    let target = dir.path().join("project");
    let runner = RunnerId::new();
    let project = ProjectId::new();
    let stream = StreamId::new();
    let args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--journal",
        path.to_str().unwrap(),
        "--workspace-root",
        root.to_str().unwrap(),
    ]);
    let mut command:RunnerCommand=serde_json::from_value(serde_json::json!({"id":CommandId::new(),"stream_id":stream,"runner_id":runner,"ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,"workspace_spec":{"project_id":project,"branch":format!("factory/{stream}"),"base_branch":"main","setup":{"runner_id":runner,"repository_source":target.to_str().unwrap(),"repository_path":"","service_registration":"","harness":null}}})).unwrap();
    configure(&mut command);
    let journal = Journal::open(&path, &args.server, runner).unwrap();
    let mut record = journal.receive(command).unwrap();
    crate::managed::ensure_repository(&journal, &mut record, &args)
        .await
        .unwrap();
    git(
        &target,
        &["config", "--local", "user.name", "Local Developer"],
    )
    .unwrap();
    git(
        &target,
        &[
            "config",
            "--local",
            "user.email",
            "developer@example.invalid",
        ],
    )
    .unwrap();
    let CommandOutput::Workspace { workspace } =
        workspace::prepare(&journal, &record.command, None, &root)
    else {
        panic!()
    };
    let work = PathBuf::from(workspace.path);
    fs::write(work.join(".gitignore"), "target/\n").unwrap();
    fs::create_dir(work.join("target")).unwrap();
    fs::write(work.join("target/build-artifact"), "exclude").unwrap();
    fs::write(work.join("result.txt"), "result").unwrap();
    Fixture {
        _dir: dir,
        journal,
        args,
        record,
        work,
        target,
    }
}

#[test]
fn approved_submission_transport_retries_preserve_identity_across_runner_restart() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("journal.sqlite3");
    let runner = RunnerId::new();
    let command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1,
        "agent_spec":{"role":"merger","prompt":format!("{DIRECT_MERGE_PREFIX}{}",CommandId::new()),
            "profile":ExecutionProfile::default()}
    }))
    .unwrap();
    let id = command.id;
    let journal = Journal::open(&path, "http://factory.invalid", runner).unwrap();
    let record = journal.receive(command).unwrap();
    let original = serde_json::to_value(&record).unwrap();
    drop(journal);
    for attempt in 0..12 {
        let journal = Journal::open(&path, "http://factory.invalid", runner).unwrap();
        let mut record = journal.record(id).unwrap().unwrap();
        let error: anyhow::Error = match attempt % 5 {
            0 => factory_protocol::client::ClientError::Transport("connection reset".into()).into(),
            1 => factory_protocol::client::ClientError::RequestTimeout.into(),
            2 => factory_protocol::client::ClientError::InvalidResponse.into(),
            3 => factory_protocol::client::ClientError::Http {
                status: "400".parse().unwrap(),
                code: Some(factory_protocol::ErrorCode::InvalidRequest),
                current_revision: None,
                detail: None,
            }
            .into(),
            _ => anyhow::anyhow!(
                "{PUBLICATION_CONFLICT_PREFIX}\nA diagnostic is not a typed Git conflict"
            ),
        };
        assert!(complete_approved_submission(&mut record, Err(error)).is_err());
        assert_eq!(serde_json::to_value(&record).unwrap(), original);
        assert!(
            record.agent.is_none(),
            "Technical delivery must never start a model"
        );
        journal.save(&record).unwrap();
    }
    let journal = Journal::open(&path, "http://factory.invalid", runner).unwrap();
    let mut record = journal.record(id).unwrap().unwrap();
    let receipt = serde_json::from_value(serde_json::json!({
        "sequence":1,"source":"intent/source","oid":"a".repeat(40),"status":"queued"
    }))
    .unwrap();
    complete_approved_submission(&mut record, Ok(Some(receipt))).unwrap();
    journal.save(&record).unwrap();
    let restored = journal.record(id).unwrap().unwrap();
    assert_eq!(restored.command.id, id);
    assert!(restored.agent.is_none());
    assert!(matches!(restored.result,Some(CommandOutput::Agent {agent})
        if agent.summary==INTEGRATION_WAITING_NOTE));
}

#[tokio::test(flavor = "multi_thread")]
async fn review_snapshot_preserves_a_blob_larger_than_one_mebibyte() {
    let f = fixture().await;
    let content = "original image details\n".repeat(60_000);
    assert!(content.len() > 1_048_576);
    fs::write(f.work.join("result.txt"), &content).unwrap();
    assert!(
        prepare_for_review(&f.journal, &f.record, &f.args, "Implemented")
            .unwrap()
            .is_some()
    );
    let plan = load(&f.journal, f.record.command.id).unwrap().unwrap();
    let snapshot = plan.snapshot.unwrap();
    assert_eq!(
        git(
            &plan.repository,
            &["show", &format!("{snapshot}:result.txt")]
        )
        .unwrap(),
        content.trim_end()
    );
    assert!(
        !f.target.join("result.txt").exists(),
        "Preparing a large snapshot must not integrate it before review"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn write_tree_timeouts_retry_only_snapshot_and_survive_journal_restart() {
    let mut f = fixture_with(|command| {
        command.agent_spec = Some(serde_json::from_value(serde_json::json!({
            "prompt":"Implement change", "profile":ExecutionProfile::default(), "defer_publication":true
        })).unwrap());
    }).await;
    let id = f.record.command.id;
    let before = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
    workspace::SIMULATE_WRITE_TREE_TIMEOUT.set(true);
    let error = prepare_for_review(&f.journal, &f.record, &f.args, "Implemented once").unwrap_err();
    assert!(format!("{error:#}").contains("Git write-tree timed out after 30s"));
    f.record.reported = true;
    f.record.recovery_required = false;
    f.record.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: f.record.command.session_id(),
            message_id: agent_message_id(id),
            phase: AgentPhase::Succeeded,
            summary: format!(
                "{PUBLICATION_BLOCKED_PREFIX}\n{error:#}\n\nAgentenergebnis:\nImplemented once"
            ),
        },
    });
    f.journal.save(&f.record).unwrap();
    drop(f.journal);
    let journal = Journal::open(
        f.args.journal.as_deref().unwrap(),
        &f.args.server,
        f.args.id,
    )
    .unwrap();
    assert_eq!(review_snapshot_candidate(&journal, 0).unwrap(), Some(id));
    let preserved = journal.record(id).unwrap().unwrap().result;
    for _ in 0..2 {
        workspace::SIMULATE_WRITE_TREE_TIMEOUT.set(true);
        assert!(recover_review_snapshot(&journal, id, RequestId::new(), &f.args).is_err());
        assert_eq!(journal.record(id).unwrap().unwrap().result, preserved);
        assert_eq!(review_snapshot_candidate(&journal, 0).unwrap(), Some(id));
        assert_eq!(recovery_candidate(&journal, 0).unwrap(), None);
    }
    let proof = recover_review_snapshot(&journal, id, RequestId::new(), &f.args).unwrap();
    let replay = recover_review_snapshot(&journal, id, RequestId::new(), &f.args).unwrap();
    assert_eq!(proof.snapshot_commit, replay.snapshot_commit);
    assert_eq!(
        git(
            &f.work,
            &["show", &format!("{}:result.txt", proof.snapshot_commit)]
        )
        .unwrap(),
        "result"
    );
    assert_eq!(journal.record(id).unwrap().unwrap().result, preserved);
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), before);
    assert!(published_commit(&journal, id).is_err());
    acknowledge_recovery(&journal, id).unwrap();
    acknowledge_recovery(&journal, id).unwrap();
    assert_eq!(review_snapshot_candidate(&journal, 0).unwrap(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn chat_cannot_prepare_or_publish_git_result() {
    let f = fixture_with(|command| {
        command.agent_spec = Some(
            serde_json::from_value(serde_json::json!({
                "role": factory_protocol::directs::ROLE,
                "prompt": "Factory instructions",
                "user_prompt": "Keep these edits",
                "profile": ExecutionProfile::default()
            }))
            .unwrap(),
        );
    })
    .await;
    let head = git(&f.work, &["rev-parse", "HEAD"]).unwrap();
    let status = git(&f.work, &["status", "--porcelain=v1"]).unwrap();
    assert!(prepare_for_review(&f.journal, &f.record, &f.args, "Direct").is_err());
    assert!(publish_with_summary(&f.journal, &f.record, &f.args, "Direct").is_err());
    assert!(!f.journal.has_publication(f.record.command.id).unwrap());
    assert!(f.record.checkpoint.is_none());
    assert_eq!(git(&f.work, &["rev-parse", "HEAD"]).unwrap(), head);
    assert_eq!(git(&f.work, &["status", "--porcelain=v1"]).unwrap(), status);
}

#[tokio::test(flavor = "multi_thread")]
async fn implementer_without_defer_flag_cannot_publish_and_can_only_prepare_snapshot() {
    let mut f = fixture().await;
    f.record.command.agent_spec = Some(
        serde_json::from_value(serde_json::json!({
            "prompt": "Implement change", "profile": ExecutionProfile::default()
        }))
        .unwrap(),
    );
    let before = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
    assert!(implementer_needs_review_snapshot(&f.record.command));
    assert!(publish_with_summary(&f.journal, &f.record, &f.args, "").is_err());
    assert!(prepare_for_review(&f.journal, &f.record, &f.args, "")
        .unwrap()
        .is_some());
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), before);
    assert!(!f.target.join("result.txt").exists());
    assert!(published_commit(&f.journal, f.record.command.id).is_err());
    assert!(publication_sync_source(&f.journal, f.record.command.id).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn publication_sync_proof_accepts_confirmed_noop_without_granting_a_tag_or_push() {
    let f = fixture().await;
    publish(&f.journal, &f.record, &f.args).unwrap();
    let (repository, commit) = publication_sync_source(&f.journal, f.record.command.id).unwrap();
    let mut plan = load(&f.journal, f.record.command.id).unwrap().unwrap();
    assert_eq!(repository, plan.repository);
    assert_eq!(commit, plan.commit);
    let noop = CommandId::new();
    plan.commit = plan.parent.clone();
    save(&f.journal, noop, &plan).unwrap();
    assert_eq!(
        publication_sync_source(&f.journal, noop).unwrap().1,
        plan.parent
    );
    assert!(
        published_commit(&f.journal, noop).is_err(),
        "Sync proof must not relax the existing no-op tag/push guard"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn confirmed_direct_merge_leaves_worktree_retirement_to_the_lifecycle_worker() {
    let mut f = fixture().await;
    f.record.command.intent_key = Some("YOLO-123".into());
    fs::remove_dir_all(f.work.join("target")).unwrap();
    f.record.command.agent_spec = Some(
        serde_json::from_value(serde_json::json!({
            "prompt": "Implement change", "profile": ExecutionProfile::default()
        }))
        .unwrap(),
    );
    prepare_for_review(&f.journal, &f.record, &f.args, "").unwrap();
    let mut command = f.record.command.clone();
    command.id = CommandId::new();
    let spec = command.agent_spec.as_mut().unwrap();
    spec.role = MERGER_ROLE.into();
    spec.prompt = format!("{DIRECT_MERGE_PREFIX}{}", f.record.command.id);
    let merger = f.journal.receive(command).unwrap();
    publish_approved(&f.journal, &merger, &f.args).unwrap();
    assert_eq!(
        git(&f.target, &["log", "-1", "--format=%s"]).unwrap(),
        "YOLO-123: Update project files"
    );
    fs::write(f.work.join("later.txt"), "not merged").unwrap();
    assert!(f.work.join("later.txt").is_file());
    assert!(
        f.work.exists(),
        "Publishing is not permission to remove a live stream"
    );
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "result"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn checkout_preview_keeps_staged_and_unstaged_edits_out_of_the_reviewed_commit() {
    let f = fixture().await;
    let path = f.target.join("layers.txt");
    let content = (0..30)
        .map(|i| format!("line {i:02}\n"))
        .collect::<String>();
    fs::write(&path, &content).unwrap();
    git(&f.target, &["add", "layers.txt"]).unwrap();
    let base = managed_commit(
        &f.target,
        &[
            "commit-tree",
            &git(&f.target, &["write-tree"]).unwrap(),
            "-p",
            &git(&f.target, &["rev-parse", "HEAD"]).unwrap(),
            "-m",
            "Base layers",
        ],
    )
    .unwrap();
    git(&f.target, &["merge", "--ff-only", &base]).unwrap();
    let intent = content.replace("line 02", "intent result");
    fs::write(&path, &intent).unwrap();
    git(&f.target, &["add", "layers.txt"]).unwrap();
    let reviewed = managed_commit(
        &f.target,
        &[
            "commit-tree",
            &git(&f.target, &["write-tree"]).unwrap(),
            "-p",
            &base,
            "-m",
            "Reviewed intent",
        ],
    )
    .unwrap();
    let staged = content.replace("line 12", "private staged edit");
    let working = staged.replace("line 25", "private unstaged edit");
    // A large ignored build directory must not consume the Git output
    // budget when inspecting an unrelated tracked file.
    fs::create_dir(f.target.join("build-cache")).unwrap();
    fs::write(f.target.join(".git/info/exclude"), "/build-cache/\n").unwrap();
    for i in 0..4500 {
        fs::write(
            f.target
                .join("build-cache")
                .join(format!("{i:04}-{}", "x".repeat(230))),
            "",
        )
        .unwrap();
    }
    let all_paths = git(&f.target, &["ls-files", "--others", "-z"]).unwrap();
    assert!(all_paths.len() > 1_048_576);
    assert_eq!(all_paths.split_terminator('\0').count(), 4500);
    fs::write(&path, &staged).unwrap();
    git(&f.target, &["add", "layers.txt"]).unwrap();
    fs::write(&path, &working).unwrap();
    let layers = preview_local_layers(&f.target, &base, &reviewed).unwrap();
    let (new_index, new_work) = (&layers.staged, &layers.unstaged);
    let restored: LocalLayers =
        serde_json::from_str(&serde_json::to_string(&layers).unwrap()).unwrap();
    let indexes = restored.prepare_indexes(&f.target).unwrap();
    restored
        .rehearse_worktree_update(&f.target, indexes.path(), |_| Ok(()))
        .unwrap();
    assert_eq!(
        fs::read_to_string(indexes.path().join("checkout/layers.txt")).unwrap(),
        working.replace("line 02", "intent result")
    );
    let raced = tempfile::tempdir().unwrap();
    let later_edit = working.replace("line 02", "edit after preview");
    let error = restored
        .rehearse_worktree_update(&f.target, raced.path(), |work| {
            fs::write(work.join("layers.txt"), &later_edit)?;
            Ok(())
        })
        .unwrap_err();
    assert!(error.to_string().contains("not uptodate"), "{error:#}");
    assert_eq!(
        fs::read_to_string(raced.path().join("checkout/layers.txt")).unwrap(),
        later_edit
    );
    for (name, expected) in [
        ("staged", staged.replace("line 02", "intent result")),
        ("working", working.replace("line 02", "intent result")),
    ] {
        let index = indexes.path().join(name);
        assert_eq!(
            git_env(
                &f.target,
                &["show", ":layers.txt"],
                &[("GIT_INDEX_FILE", git_path(&index).unwrap().as_ref())]
            )
            .unwrap(),
            expected.trim_end()
        );
    }
    for (head, index, work, expected) in [
        (
            &base,
            &layers.original_index,
            &layers.original_work,
            CheckoutBoundary::Original,
        ),
        (
            &base,
            &layers.original_index,
            new_work,
            CheckoutBoundary::WorkApplied,
        ),
        (&base, new_index, new_work, CheckoutBoundary::IndexApplied),
        (&reviewed, new_index, new_work, CheckoutBoundary::Published),
        (
            &reviewed,
            new_index,
            &layers.original_work,
            CheckoutBoundary::Diverged,
        ),
    ] {
        assert_eq!(
            restored.boundary(&base, &reviewed, head, index, work),
            expected
        );
    }
    assert_eq!(
        git(&f.target, &["show", &format!("{new_index}:layers.txt")]).unwrap(),
        staged.replace("line 02", "intent result").trim_end()
    );
    assert_eq!(
        git(&f.target, &["show", &format!("{new_work}:layers.txt")]).unwrap(),
        working.replace("line 02", "intent result").trim_end()
    );
    assert_eq!(
        git(&f.target, &["show", &format!("{reviewed}:layers.txt")]).unwrap(),
        intent.trim_end()
    );
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), base);
    assert_eq!(
        git(&f.target, &["show", ":layers.txt"]).unwrap(),
        staged.trim_end()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), working);
    let reference = "refs/yoloforge/test-reviewed";
    git(&f.target, &["update-ref", reference, &reviewed]).unwrap();
    let mut plan = Plan {
        snapshot: Some(reviewed.clone()),
        merger_target: None,
        recovery_failed_at: None,
        recovery_reported: false,
        checkout_preview: None,
        stream: f.record.command.stream_id,
        epoch: f.record.command.ownership_epoch,
        target: f.target.clone(),
        repository: f.target.clone(),
        branch: "main".into(),
        parent: base.clone(),
        commit: reviewed.clone(),
        published: false,
    };
    let id = f.record.command.id;
    let foreign_lock = f.target.join(".git/index.lock");
    fs::write(&foreign_lock, "other git process").unwrap();
    let error =
        promote_reviewed_checkout(&f.journal, id, &mut plan, reference, false, true).unwrap_err();
    assert!(!error.to_string().is_empty());
    assert_eq!(
        fs::read_to_string(&foreign_lock).unwrap(),
        "other git process"
    );
    fs::remove_file(&foreign_lock).unwrap();
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), base);
    assert_eq!(
        git(&f.target, &["show", ":layers.txt"]).unwrap(),
        staged.trim_end()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), working);
    fs::write(
        &path,
        working.replace("line 02", "overlapping private edit"),
    )
    .unwrap();
    assert!(layers.recheck(&f.target, &base, &reviewed).is_err());
    let error = preview_local_layers(&f.target, &base, &reviewed)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("Konflikt in ungestagten Änderungen") && error.contains("layers.txt"),
        "{error}"
    );
    git(&f.target, &["add", "layers.txt"]).unwrap();
    let error = preview_local_layers(&f.target, &base, &reviewed)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("Konflikt in gestagten Änderungen") && error.contains("layers.txt"),
        "{error}"
    );

    fs::write(&path, &staged).unwrap();
    git(&f.target, &["add", "layers.txt"]).unwrap();
    fs::write(&path, &working).unwrap();
    promote_reviewed_checkout(&f.journal, id, &mut plan, reference, false, true).unwrap();
    let saved = load(&f.journal, id).unwrap().unwrap();
    assert_eq!(saved.checkout_preview.as_ref(), Some(&layers));
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), reviewed);
    assert_eq!(
        git(&f.target, &["show", "HEAD:layers.txt"]).unwrap(),
        intent.trim_end()
    );
    assert_eq!(
        git(&f.target, &["show", ":layers.txt"]).unwrap(),
        staged.replace("line 02", "intent result").trim_end()
    );
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        working.replace("line 02", "intent result")
    );
    git(
        &f.target,
        &["update-ref", "refs/heads/main", &base, &reviewed],
    )
    .unwrap();
    git(&f.target, &["read-tree", &layers.original_index]).unwrap();
    let mut reopened = load(&f.journal, id).unwrap().unwrap();
    promote_reviewed_checkout(&f.journal, id, &mut reopened, reference, false, true).unwrap();
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), reviewed);
    assert_eq!(
        git(&f.target, &["show", ":layers.txt"]).unwrap(),
        staged.replace("line 02", "intent result").trim_end()
    );
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        working.replace("line 02", "intent result")
    );
    assert_eq!(
        git(&f.target, &["diff", "--cached", "--name-only"]).unwrap(),
        "layers.txt"
    );
    assert_eq!(
        git(&f.target, &["diff", "--name-only"]).unwrap(),
        "layers.txt"
    );
    // Simulate a stop after the index and files were installed, just
    // before the final compare-and-swap of the branch.
    git(
        &f.target,
        &["update-ref", "refs/heads/main", &base, &reviewed],
    )
    .unwrap();
    let mut reopened = load(&f.journal, id).unwrap().unwrap();
    promote_reviewed_checkout(&f.journal, id, &mut reopened, reference, false, true).unwrap();
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), reviewed);
    assert_eq!(
        git(&f.target, &["show", ":layers.txt"]).unwrap(),
        staged.replace("line 02", "intent result").trim_end()
    );
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        working.replace("line 02", "intent result")
    );
}

include!("reviewed_merge.rs");
