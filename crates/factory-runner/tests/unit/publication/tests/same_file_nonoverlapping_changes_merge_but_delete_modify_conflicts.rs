#[tokio::test(flavor = "multi_thread")]
async fn same_file_nonoverlapping_changes_merge_but_delete_modify_conflicts() {
    for deletion in [false, true] {
        let mut f = fixture().await;
        let original = "first\nsecond\nthird\nfourth\nfifth\nsixth\nlast\n";
        fs::write(f.work.join("result.txt"), original).unwrap();
        publish(&f.journal, &f.record, &f.args).unwrap();
        let (second, work) = parallel(&f);
        fs::write(
            work.join("result.txt"),
            original.replace("last", "last changed"),
        )
        .unwrap();
        f.record.command.id = CommandId::new();
        if deletion {
            fs::remove_file(f.work.join("result.txt")).unwrap();
        } else {
            fs::write(
                f.work.join("result.txt"),
                original.replace("first", "first changed"),
            )
            .unwrap();
        }
        publish(&f.journal, &f.record, &f.args).unwrap();
        if deletion {
            let error = publish(&f.journal, &second, &f.args).unwrap_err();
            assert!(error.downcast_ref::<PublicationConflict>().is_some());
            assert!(error.to_string().contains("result.txt"));
            assert!(!f.target.join("result.txt").exists());
        } else {
            publish(&f.journal, &second, &f.args).unwrap();
            assert_eq!(
                fs::read_to_string(f.target.join("result.txt")).unwrap(),
                original
                    .replace("first", "first changed")
                    .replace("last", "last changed")
            );
        }
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn merger_publishes_both_parents_from_the_implementer_worktree() {
    let f = fixture().await;
    let (source, original_work) = parallel(&f);
    fs::write(original_work.join("result.txt"), "competing result").unwrap();
    publish(&f.journal, &f.record, &f.args).unwrap();
    let target = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
    fs::write(
        f.target.join(".gitignore"),
        "target/\n# local staged edit\n",
    )
    .unwrap();
    git(&f.target, &["add", "--", ".gitignore"]).unwrap();
    fs::write(
        f.target.join(".gitignore"),
        "target/\n# local unstaged edit\n",
    )
    .unwrap();
    fs::write(f.target.join(" local notes"), "untracked user file").unwrap();
    fs::write(f.target.join("result.txt"), "unpublished user changes").unwrap();
    let staged = git(&f.target, &["diff", "--cached", "--", ".gitignore"]).unwrap();
    assert!(publish(&f.journal, &source, &f.args)
        .unwrap_err()
        .is::<PublicationConflict>());
    let mut merger = f.journal.receive(merger_command(&source.command)).unwrap();
    let workspace = execution_workspace(&f.journal, &merger, &f.args, true).unwrap();
    let work = Path::new(&workspace.path);
    assert_eq!(
        fs::canonicalize(work).unwrap(),
        fs::canonicalize(&original_work).unwrap()
    );
    assert!(publish(&f.journal, &merger, &f.args).is_err());
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), target);
    git(work, &["add", "--all"]).unwrap();
    managed_commit(work, &["commit", "-m", "Save worktree changes"]).unwrap();
    managed_commit(
        work,
        &["merge", "-s", "ours", "--no-edit", &workspace.base_commit],
    )
    .unwrap();
    assert!(managed_commit(work, &["merge", "--no-edit", &target]).is_err());
    fs::write(work.join("result.txt"), "combined result").unwrap();
    git(work, &["add", "--", "result.txt"]).unwrap();
    managed_commit(work, &["commit", "-m", "resolve conflict"]).unwrap();
    let error = publish(&f.journal, &merger, &f.args).unwrap_err();
    assert!(error.to_string().contains("überschneiden"), "{error}");
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), target);
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "unpublished user changes"
    );
    assert_eq!(
        git(&f.target, &["diff", "--cached", "--", ".gitignore"]).unwrap(),
        staged
    );
    assert!(published_commit(&f.journal, merger.command.id).is_err());
    merger.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: merger.command.session_id(),
            message_id: agent_message_id(merger.command.id),
            phase: AgentPhase::Succeeded,
            summary: format!("{PUBLICATION_BLOCKED_PREFIX}\n{error}"),
        },
    });
    merger.reported = true;
    f.journal.save(&merger).unwrap();
    assert_eq!(
        recovery_candidate(&f.journal, 0).unwrap(),
        Some(merger.command.id)
    );
    assert!(recover_prepared(&f.journal, merger.command.id, RequestId::new()).is_err());
    assert!(
        recover_prepared(&f.journal, merger.command.id, RequestId::new())
            .unwrap()
            .is_none()
    );
    let journal_path = f.args.journal.as_ref().unwrap().clone();
    drop(f.journal);
    let journal = Journal::open(&journal_path, &f.args.server, f.args.id).unwrap();
    assert_eq!(
        recovery_candidate(&journal, 0).unwrap(),
        Some(merger.command.id)
    );
    assert!(
        recover_prepared(&journal, merger.command.id, RequestId::new())
            .unwrap()
            .is_none()
    );
    fs::write(work.join("result.txt"), "later edit in merger worktree").unwrap();
    // Simulate the user moving the overlapping edit out of the checkout.
    git(&f.target, &["restore", "--", "result.txt"]).unwrap();
    let proof = recover_prepared(&journal, merger.command.id, RequestId::new())
        .unwrap()
        .unwrap();
    let replay = recover_prepared(&journal, merger.command.id, RequestId::new())
        .unwrap()
        .unwrap();
    assert_eq!(proof.target_commit, replay.target_commit);
    assert_eq!(proof.snapshot_commit, replay.snapshot_commit);
    acknowledge_recovery(&journal, merger.command.id).unwrap();
    assert!(recovery_candidate(&journal, 0).unwrap().is_none());
    let head = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
    assert_eq!(proof.target_commit, head);
    for commit in [&target, &workspace.base_commit] {
        git(&f.target, &["merge-base", "--is-ancestor", commit, &head]).unwrap();
    }
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "combined result"
    );
    assert_eq!(
        fs::read_to_string(original_work.join("result.txt")).unwrap(),
        "later edit in merger worktree"
    );
    assert_eq!(
        fs::read_to_string(work.join("result.txt")).unwrap(),
        "later edit in merger worktree"
    );
    assert_eq!(
        git(&f.target, &["diff", "--cached", "--", ".gitignore"]).unwrap(),
        staged
    );
    assert_eq!(
        fs::read_to_string(f.target.join(".gitignore")).unwrap(),
        "target/\n# local unstaged edit\n"
    );
    assert_eq!(
        fs::read_to_string(f.target.join(" local notes")).unwrap(),
        "untracked user file"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn parallel_conflict_retains_snapshot_and_explicit_followup_can_resolve_it() {
    let f = fixture().await;
    let (mut second, work) = parallel(&f);
    fs::write(work.join("result.txt"), "competing result").unwrap();
    publish(&f.journal, &f.record, &f.args).unwrap();
    let target = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
    let error = publish(&f.journal, &second, &f.args)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("Paralleler Ergebniskonflikt") && error.contains("result.txt"),
        "{error}"
    );
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), target);
    assert_eq!(
        fs::read_to_string(work.join("result.txt")).unwrap(),
        "competing result"
    );
    // Restart cannot silently replace the original candidate with later edits.
    fs::write(work.join("result.txt"), "later edits").unwrap();
    let args = f.args.clone();
    let journal_path = args.journal.as_ref().unwrap().clone();
    drop(f.journal);
    let journal = Journal::open(&journal_path, &args.server, args.id).unwrap();
    assert!(publish(&journal, &second, &args)
        .unwrap_err()
        .to_string()
        .contains("Paralleler Ergebniskonflikt"));
    // Targeted follow-up combines both histories in its own execution branch.
    git(&work, &["add", "--all"]).unwrap();
    git(
        &work,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "retain second result",
        ],
    )
    .unwrap();
    assert!(git(
        &work,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "merge",
            "--no-edit",
            &target
        ]
    )
    .is_err());
    fs::write(work.join("result.txt"), "result plus competing result").unwrap();
    git(&work, &["add", "--all"]).unwrap();
    git(
        &work,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "resolve both results",
        ],
    )
    .unwrap();
    second.command.id = CommandId::new();
    publish(&journal, &second, &args).unwrap();
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "result plus competing result"
    );
}
#[tokio::test(flavor = "multi_thread")]
async fn publishes_ignored_aware_snapshot_and_next_task_sees_result_without_mutating_execution_index(
) {
    let f = fixture().await;
    let head = git(&f.work, &["rev-parse", "HEAD"]).unwrap();
    let index = git(&f.work, &["ls-files", "--stage"]).unwrap();
    assert_eq!(
        publish(&f.journal, &f.record, &f.args).unwrap(),
        Some(f.target.canonicalize().unwrap())
    );
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "result"
    );
    assert!(!f.target.join("target").exists());
    assert_eq!(git(&f.work, &["rev-parse", "HEAD"]).unwrap(), head);
    assert_eq!(git(&f.work, &["ls-files", "--stage"]).unwrap(), index);
    let target_head = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
    publish(&f.journal, &f.record, &f.args).unwrap();
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), target_head);
    let mut next = f.record.command.clone();
    next.id = CommandId::new();
    next.stream_id = StreamId::new();
    next.workspace_spec.as_mut().unwrap().branch = format!("factory/{}", next.stream_id);
    let CommandOutput::Workspace { workspace } = workspace::prepare(
        &f.journal,
        &next,
        None,
        f.args.workspace_root.as_deref().unwrap(),
    ) else {
        panic!()
    };
    assert_eq!(
        fs::read_to_string(Path::new(&workspace.path).join("result.txt")).unwrap(),
        "result"
    );
}
#[tokio::test(flavor = "multi_thread")]
async fn target_edits_block_publication_and_completed_replay_preserves_later_user_edits() {
    let f = fixture().await;
    fs::write(f.target.join("result.txt"), "user").unwrap();
    assert!(publish(&f.journal, &f.record, &f.args).is_err());
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "user"
    );
    fs::remove_file(f.target.join("result.txt")).unwrap();
    publish(&f.journal, &f.record, &f.args).unwrap();
    fs::write(f.target.join("result.txt"), "later user edit").unwrap();
    publish(&f.journal, &f.record, &f.args).unwrap();
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "later user edit"
    );
}
#[tokio::test(flavor = "multi_thread")]
async fn refuses_to_overwrite_ignored_target_files_when_result_starts_tracking_them() {
    let mut f = fixture().await;
    fs::write(f.work.join(".gitignore"), "target/\nprivate.txt\n").unwrap();
    publish(&f.journal, &f.record, &f.args).unwrap();
    fs::write(f.target.join("private.txt"), "user data").unwrap();
    fs::write(f.work.join(".gitignore"), "target/\n").unwrap();
    fs::write(f.work.join("private.txt"), "agent output").unwrap();
    f.record.command.id = CommandId::new();
    assert!(publish(&f.journal, &f.record, &f.args).is_err());
    assert_eq!(
        fs::read_to_string(f.target.join("private.txt")).unwrap(),
        "user data"
    );
}
#[tokio::test(flavor = "multi_thread")]
async fn resumes_pinned_snapshot_after_target_fast_forward_without_resnapshotting_new_edits() {
    let f = fixture().await;
    publish(&f.journal, &f.record, &f.args).unwrap();
    let mut plan: Plan = load(&f.journal, f.record.command.id).unwrap().unwrap();
    plan.published = false;
    save(&f.journal, f.record.command.id, &plan).unwrap();
    git(
        &plan.repository,
        &["update-ref", "refs/heads/main", &plan.parent, &plan.commit],
    )
    .unwrap();
    fs::write(f.work.join("result.txt"), "later agent edit").unwrap();
    let args = f.args.clone();
    let record = f.record.clone();
    let target = f.target.clone();
    let path = args.journal.as_ref().unwrap().clone();
    drop(f.journal);
    let journal = Journal::open(&path, &args.server, args.id).unwrap();
    publish(&journal, &record, &args).unwrap();
    assert_eq!(
        fs::read_to_string(target.join("result.txt")).unwrap(),
        "result"
    );
    assert_eq!(
        git(&plan.repository, &["rev-parse", "main"]).unwrap(),
        plan.commit
    );
    let mut continuation = record;
    continuation.command.id = CommandId::new();
    publish(&journal, &continuation, &args).unwrap();
    assert_eq!(
        fs::read_to_string(target.join("result.txt")).unwrap(),
        "later agent edit"
    );
}
