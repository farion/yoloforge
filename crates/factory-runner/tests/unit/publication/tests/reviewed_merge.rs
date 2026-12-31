#[tokio::test(flavor = "multi_thread")]
async fn dirty_target_does_not_prevent_review_and_merge_uses_only_the_reviewed_snapshot() {
    let mut f = fixture_with(|command|{
        command.agent_spec=Some(serde_json::from_value(serde_json::json!({
            "prompt":"Implement change","profile":ExecutionProfile::default(),"defer_publication":true
        })).unwrap());
    }).await;
    let before = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
    fs::write(f.target.join("result.txt"), "local edit").unwrap();
    git(&f.work, &["switch", "--detach"]).unwrap();
    git(&f.work, &["add", "--", "result.txt"]).unwrap();
    git(
        &f.work,
        &[
            "-c",
            "user.name=Test Runner",
            "-c",
            "user.email=runner@example.invalid",
            "commit",
            "-m",
            "Detached implementation result",
        ],
    )
    .unwrap();
    let detached_head = git(&f.work, &["rev-parse", "HEAD"]).unwrap();
    f.record.reported = true;
    f.record.recovery_required = false;
    f.record.result = Some(CommandOutput::Agent { agent: AgentProgress {
        session_id: f.record.command.session_id(),
        message_id: agent_message_id(f.record.command.id),
        phase: AgentPhase::Succeeded,
        summary: format!("{PUBLICATION_BLOCKED_PREFIX}\nSnapshot failed\n\nAgentenergebnis:\nReviewed result"),
    }});
    f.journal.save(&f.record).unwrap();
    assert!(execution_workspace(&f.journal, &f.record, &f.args, false).is_err());
    assert_eq!(
        review_snapshot_candidate(&f.journal, 0).unwrap(),
        Some(f.record.command.id)
    );
    assert_eq!(recovery_candidate(&f.journal, 0).unwrap(), None);
    let proof = recover_review_snapshot(&f.journal, f.record.command.id, RequestId::new(), &f.args)
        .unwrap();
    assert!(!proof.unchanged_tree);
    let diff = review_diff(&f.journal, f.record.command.id).unwrap();
    assert!(
        diff.contains("+++ b/result.txt") && diff.contains("+result"),
        "{diff}"
    );
    assert!(
        !diff.contains("local edit"),
        "Review the immutable candidate, not the target checkout"
    );
    assert_eq!(git(&f.work, &["rev-parse", "HEAD"]).unwrap(), detached_head);
    assert_eq!(
        git(&f.work, &["rev-parse", "--symbolic-full-name", "HEAD"]).unwrap(),
        "HEAD"
    );
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), before);
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "local edit"
    );
    assert!(published_commit(&f.journal, f.record.command.id).is_err());

    let mut command = f.record.command.clone();
    command.id = CommandId::new();
    command.agent_spec = Some(
        serde_json::from_value(serde_json::json!({
            "role": MERGER_ROLE,
            "prompt": format!("{DIRECT_MERGE_PREFIX}{}", f.record.command.id),
            "profile": ExecutionProfile::default()
        }))
        .unwrap(),
    );
    let merge = f.journal.receive(command).unwrap();
    let failure = publish_approved(&f.journal, &merge, &f.args)
        .unwrap_err()
        .to_string();
    assert!(
        failure.contains(LOCAL_PUBLICATION_OVERLAP) && failure.contains("result.txt"),
        "{failure}"
    );
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "local edit"
    );
    git(&f.target, &["switch", "-c", "personal-work"]).unwrap();
    fs::write(f.work.join("result.txt"), "post-review edit").unwrap();
    publish_approved(&f.journal, &merge, &f.args).unwrap();
    publish_approved(&f.journal, &merge, &f.args).unwrap();
    assert_eq!(
        git(&f.target, &["show", "main:result.txt"]).unwrap(),
        "result"
    );
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "local edit"
    );
    assert_eq!(
        fs::read_to_string(f.work.join("result.txt")).unwrap(),
        "post-review edit"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn reviewed_merge_retries_against_a_new_target_in_the_same_worktree() {
    let f = fixture().await;
    let (source, source_work) = parallel(&f);
    fs::write(source_work.join("result.txt"), "reviewed change").unwrap();
    prepare_for_review(&f.journal, &source, &f.args, "Implemented").unwrap();
    publish(&f.journal, &f.record, &f.args).unwrap();
    let mut approved = source.command.clone();
    approved.id = CommandId::new();
    approved.agent_spec = Some(serde_json::from_value(serde_json::json!({
        "role":MERGER_ROLE,"prompt":format!("{DIRECT_MERGE_PREFIX}{}", source.command.id),"profile":ExecutionProfile::default()
    })).unwrap());
    let approved = f.journal.receive(approved).unwrap();
    assert!(publish_approved(&f.journal, &approved, &f.args)
        .unwrap_err()
        .is::<PublicationConflict>());
    let attempt = || {
        let mut command = merger_command(&approved.command);
        command
            .agent_spec
            .as_mut()
            .unwrap()
            .prompt
            .push_str(&format!(
                "\n{MERGER_RECOVERY_PROMPT_MARKER}\n{REVIEWED_MERGER_POLICY}"
            ));
        f.journal.receive(command).unwrap()
    };
    let first = attempt();
    let first_work = execution_workspace(&f.journal, &first, &f.args, true).unwrap();
    git(&source_work, &["add", "--all"]).unwrap();
    managed_commit(&source_work, &["commit", "-m", "Save worktree changes"]).unwrap();
    managed_commit(
        &source_work,
        &["merge", "-s", "ours", "--no-edit", &first_work.base_commit],
    )
    .unwrap();
    let first_pin = merger_pin(&f.journal, &first, approved.command.id).unwrap();
    let resolve = |workspace: &Workspace, pin: &str| {
        let work = Path::new(&workspace.path);
        assert!(managed_commit(work, &["merge", "--no-edit", pin]).is_err());
        fs::write(work.join("result.txt"), "combined change").unwrap();
        git(work, &["add", "--", "result.txt"]).unwrap();
        managed_commit(work, &["commit", "-m", "resolve reviewed change"]).unwrap();
    };
    resolve(&first_work, &first_pin);
    fs::write(f.target.join("parallel.txt"), "new target change").unwrap();
    git(&f.target, &["add", "--", "parallel.txt"]).unwrap();
    managed_commit(&f.target, &["commit", "-m", "advance target"]).unwrap();
    let new_target = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
    assert!(publish(&f.journal, &first, &f.args).is_err());
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), new_target);

    let second = attempt();
    let second_work = execution_workspace(&f.journal, &second, &f.args, true).unwrap();
    let second_pin = merger_pin(&f.journal, &second, approved.command.id).unwrap();
    assert_eq!(second_pin, new_target);
    assert_eq!(first_work.path, second_work.path);
    assert_eq!(
        merger_pin(&f.journal, &first, approved.command.id).unwrap(),
        first_pin
    );
    managed_commit(&source_work, &["merge", "--no-edit", &second_pin]).unwrap();
    publish(&f.journal, &second, &f.args).unwrap();
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "combined change"
    );
    assert_eq!(
        fs::read_to_string(f.target.join("parallel.txt")).unwrap(),
        "new target change"
    );
    assert_eq!(
        fs::read_to_string(source_work.join("result.txt")).unwrap(),
        "combined change"
    );
    for ancestor in [new_target.as_str(), &second_work.base_commit] {
        git(
            &f.target,
            &["merge-base", "--is-ancestor", ancestor, "HEAD"],
        )
        .unwrap();
    }

    let mut continuation = source.command.clone();
    continuation.id = CommandId::new();
    let continuation = f.journal.receive(continuation).unwrap();
    fs::write(source_work.join("followup.txt"), "follow-up").unwrap();
    prepare_for_review(&f.journal, &continuation, &f.args, "Follow-up").unwrap();
    let next = load(&f.journal, continuation.command.id).unwrap().unwrap();
    assert_eq!(
        next.parent,
        published_commit(&f.journal, second.command.id).unwrap()
    );
    let mut publication = approved.command.clone();
    publication.id = CommandId::new();
    publication.agent_spec.as_mut().unwrap().prompt =
        format!("{DIRECT_MERGE_PREFIX}{}", continuation.command.id);
    let publication = f.journal.receive(publication).unwrap();
    publish_approved(&f.journal, &publication, &f.args).unwrap();
    assert_eq!(
        fs::read_to_string(f.target.join("parallel.txt")).unwrap(),
        "new target change"
    );
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "combined change"
    );
    assert_eq!(
        fs::read_to_string(f.target.join("followup.txt")).unwrap(),
        "follow-up"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn approved_snapshot_updates_an_unchecked_branch_without_touching_local_work() {
    let f = fixture().await;
    let before = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
    git(&f.target, &["switch", "-c", "personal"]).unwrap();
    fs::write(f.target.join("result.txt"), "personal untracked work").unwrap();
    prepare_for_review(&f.journal, &f.record, &f.args, "Implemented").unwrap();
    assert_eq!(
        git(&f.target, &["rev-parse", "refs/heads/main"]).unwrap(),
        before
    );
    let mut command = f.record.command.clone();
    command.id = CommandId::new();
    command.agent_spec = Some(serde_json::from_value(serde_json::json!({
        "role":MERGER_ROLE,"prompt":format!("{DIRECT_MERGE_PREFIX}{}", f.record.command.id),"profile":ExecutionProfile::default()
    })).unwrap());
    let publication = f.journal.receive(command).unwrap();
    fs::rename(&f.work, f.work.with_extension("saved")).unwrap();
    let candidate = integration_candidate(&f.journal, &publication, &f.args).unwrap();
    git(
        &candidate.repository,
        &["merge-base", "--is-ancestor", &before, &candidate.oid],
    )
    .unwrap();
    assert!(
        candidate.resolution_base.is_none(),
        "An upload prerequisite must not turn an approved snapshot into a conflict resolution"
    );
    assert_eq!(
        candidate.oid,
        source_plan(&f.journal, &publication, f.record.command.id)
            .unwrap()
            .snapshot
            .unwrap()
    );
    publish_approved(&f.journal, &publication, &f.args).unwrap();
    assert_eq!(
        git(&f.target, &["symbolic-ref", "--short", "HEAD"]).unwrap(),
        "personal"
    );
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), before);
    assert_eq!(
        git(&f.target, &["show", "main:result.txt"]).unwrap(),
        "result"
    );
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "personal untracked work"
    );
}
fn parallel(f: &Fixture) -> (Record, PathBuf) {
    let mut command = f.record.command.clone();
    command.id = CommandId::new();
    command.stream_id = StreamId::new();
    command.workspace_spec.as_mut().unwrap().branch = format!("factory/{}", command.stream_id);
    let record = f.journal.receive(command).unwrap();
    let CommandOutput::Workspace { workspace } = workspace::prepare(
        &f.journal,
        &record.command,
        None,
        f.args.workspace_root.as_deref().unwrap(),
    ) else {
        panic!("parallel workspace failed")
    };
    (record, PathBuf::from(workspace.path))
}

fn merger_command(source: &RunnerCommand) -> RunnerCommand {
    let mut command = source.clone();
    command.id = CommandId::new();
    command.state = CommandState::Pending;
    command.agent_spec = Some(
        serde_json::from_value(serde_json::json!({
            "prompt": format!("{MERGE_PARENT_PREFIX}{}", source.id),
            "role": MERGER_ROLE,
            "profile": ExecutionProfile::default(),
        }))
        .unwrap(),
    );
    command
}

#[tokio::test(flavor = "multi_thread")]
async fn factory_managed_results_advance_the_base_without_resetting_the_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    let journal_path = dir.path().join("journal");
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
        journal_path.to_str().unwrap(),
        "--workspace-root",
        root.to_str().unwrap(),
    ]);
    let command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":stream,"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "intent_key":"APP-42",
        "workspace_spec":{"project_id":project,"branch":format!("factory/{stream}"),
        "base_branch":"main","setup":{"runner_id":runner,
        "repository_source":"factory:managed","repository_path":"",
        "service_registration":"","harness":null}}
    }))
    .unwrap();
    let journal = Journal::open(&journal_path, &args.server, runner).unwrap();
    let mut record = journal.receive(command).unwrap();
    crate::managed::ensure_repository(&journal, &mut record, &args)
        .await
        .unwrap();
    let CommandOutput::Workspace { workspace } =
        workspace::prepare(&journal, &record.command, None, &root)
    else {
        panic!("managed workspace failed")
    };
    let work = PathBuf::from(workspace.path);
    fs::write(work.join("result.txt"), "remote result").unwrap();
    let mut parallel = record.command.clone();
    parallel.id = CommandId::new();
    parallel.stream_id = StreamId::new();
    parallel.workspace_spec.as_mut().unwrap().branch = format!("factory/{}", parallel.stream_id);
    let source = journal.receive(parallel).unwrap();
    let CommandOutput::Workspace {
        workspace: parallel_work,
    } = workspace::prepare(&journal, &source.command, None, &root)
    else {
        panic!("parallel managed workspace failed")
    };
    let original = Path::new(&parallel_work.path);
    fs::write(original.join("result.txt"), "parallel result").unwrap();
    let published = publish_with_summary(&journal, &record, &args, "Remote result")
        .unwrap()
        .unwrap();
    assert_eq!(published, work);
    assert_eq!(
        git(&work, &["show", "-s", "--format=%s", "main"]).unwrap(),
        "APP-42: Remote result"
    );
    assert_eq!(
        git(&work, &["status", "--porcelain", "--untracked-files=all"]).unwrap(),
        "?? result.txt"
    );
    let repository = workspace::repository(
        &journal,
        record.command.workspace_spec.as_ref().unwrap(),
        None,
        &root,
    )
    .unwrap();
    assert_eq!(
        git(&repository, &["show", "main:result.txt"]).unwrap(),
        "remote result"
    );
    assert_ne!(
        git(&work, &["rev-parse", "HEAD"]).unwrap(),
        git(&repository, &["rev-parse", "main"]).unwrap()
    );
    assert!(publish_with_summary(&journal, &record, &args, "Remote result").is_ok());
    assert!(publish(&journal, &source, &args)
        .unwrap_err()
        .is::<PublicationConflict>());
    let merger = journal.receive(merger_command(&source.command)).unwrap();
    let isolated = execution_workspace(&journal, &merger, &args, true).unwrap();
    git(original, &["add", "--all"]).unwrap();
    managed_commit(original, &["commit", "-m", "Save worktree changes"]).unwrap();
    managed_commit(
        original,
        &["merge", "-s", "ours", "--no-edit", &isolated.base_commit],
    )
    .unwrap();
    let isolated = Path::new(&isolated.path);
    let target = git(&repository, &["rev-parse", "main"]).unwrap();
    assert!(managed_commit(isolated, &["merge", "--no-edit", &target]).is_err());
    fs::write(isolated.join("result.txt"), "merged result").unwrap();
    git(isolated, &["add", "--", "result.txt"]).unwrap();
    managed_commit(isolated, &["commit", "-m", "resolve conflict"]).unwrap();
    publish(&journal, &merger, &args).unwrap();
    assert_eq!(
        git(&repository, &["show", "main:result.txt"]).unwrap(),
        "merged result"
    );
    assert_eq!(
        fs::read_to_string(original.join("result.txt")).unwrap(),
        "merged result"
    );
    assert_eq!(
        managed_export_commit(
            &journal,
            &merger.command,
            &workspace::common_dir(&repository).unwrap()
        )
        .unwrap(),
        Some(git(&repository, &["rev-parse", "main"]).unwrap())
    );
}
#[tokio::test(flavor = "multi_thread")]
async fn split_git_tags_the_published_commit_and_reconciles_without_a_second_tag() {
    let mut f = fixture_with(|command| {
        command.intent_key = Some("YOLO-123".into());
        command.workspace_spec.as_mut().unwrap().target_git = Some(TargetGitPlan {
            commit: true,
            commit_message: Some("User-selected subject".into()),
            tag: Some(TargetTag::Patch),
            ..Default::default()
        });
    })
    .await;
    // This fixture simulates a locally owned execution, not recovery after
    // losing the accepted command's write-ahead journal.
    f.record.recovery_required = false;
    let before = git(&f.work, &["rev-parse", "HEAD"]).unwrap();
    fs::write(f.target.join("dirty"), "user file").unwrap();
    assert!(publish(&f.journal, &f.record, &f.args).is_err());
    assert!(published_commit(&f.journal, f.record.command.id).is_err());
    assert_eq!(git(&f.target, &["tag", "--list"]).unwrap(), "");
    fs::remove_file(f.target.join("dirty")).unwrap();
    publish(&f.journal, &f.record, &f.args).unwrap();
    let commit = published_commit(&f.journal, f.record.command.id).unwrap();
    assert_eq!(
        git(&f.target, &["log", "-1", "--format=%s"]).unwrap(),
        "YOLO-123: User-selected subject"
    );
    assert_eq!(git(&f.work, &["rev-parse", "HEAD"]).unwrap(), before);
    assert_ne!(before, commit);
    assert!(crate::target_git::execute(&f.journal, &mut f.record, Some(&commit)).0);
    assert_eq!(git(&f.target, &["rev-parse", "v0.1.0"]).unwrap(), commit);
    let mut replay = f.journal.receive(f.record.command.clone()).unwrap();
    assert!(crate::target_git::execute(&f.journal, &mut replay, Some(&commit)).0);
    assert_eq!(git(&f.target, &["tag", "--list"]).unwrap(), "v0.1.0");
}
#[tokio::test(flavor = "multi_thread")]
async fn parallel_disjoint_results_combine_and_continuations_do_not_erase_other_work() {
    let f = fixture().await;
    let (mut second, work) = parallel(&f);
    second.command.intent_key = Some("YOLO-124".into());
    fs::write(work.join("other.txt"), "second result").unwrap();
    let head = git(&work, &["rev-parse", "HEAD"]).unwrap();
    let index = git(&work, &["ls-files", "--stage"]).unwrap();
    publish_with_summary(&f.journal, &f.record, &f.args, "Add first result").unwrap();
    let first = git(
        &f.target,
        &["show", "-s", "--format=%an%n%ae%n%cn%n%ce%n%s"],
    )
    .unwrap();
    assert_eq!(first, "Local Developer\ndeveloper@example.invalid\nLocal Developer\ndeveloper@example.invalid\nAdd first result");
    publish_with_summary(
        &f.journal,
        &second,
        &f.args,
        "### Add second result\n\nWrite the parallel output to other.txt.",
    )
    .unwrap();
    let combined = git(&f.target, &["show", "-s", "--format=%an%n%ae%n%s%n%b"]).unwrap();
    assert!(combined
        .starts_with("Local Developer\ndeveloper@example.invalid\nYOLO-124: Add second result\n"));
    assert!(combined.contains("Write the parallel output to other.txt."));
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "result"
    );
    assert_eq!(
        fs::read_to_string(f.target.join("other.txt")).unwrap(),
        "second result"
    );
    assert_eq!(git(&work, &["rev-parse", "HEAD"]).unwrap(), head);
    assert_eq!(git(&work, &["ls-files", "--stage"]).unwrap(), index);
    let combined = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
    publish(&f.journal, &second, &f.args).unwrap();
    assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), combined);
    second.command.id = CommandId::new();
    fs::write(work.join("other.txt"), "second followup").unwrap();
    publish(&f.journal, &second, &f.args).unwrap();
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "result"
    );
    assert_eq!(
        fs::read_to_string(f.target.join("other.txt")).unwrap(),
        "second followup"
    );
    let mut first = f.record.clone();
    first.command.id = CommandId::new();
    fs::write(f.work.join("result.txt"), "first followup").unwrap();
    publish(&f.journal, &first, &f.args).unwrap();
    assert_eq!(
        fs::read_to_string(f.target.join("result.txt")).unwrap(),
        "first followup"
    );
    assert_eq!(
        fs::read_to_string(f.target.join("other.txt")).unwrap(),
        "second followup"
    );
}
#[tokio::test(flavor = "multi_thread")]
async fn automatic_merge_never_executes_repository_merge_drivers() {
    let f = fixture().await;
    let (second, work) = parallel(&f);
    let marker = f._dir.path().join("driver-ran");
    // Concurrent add/add uses the custom driver if it is not overridden.
    fs::write(f.work.join(".gitattributes"), "result.txt merge=hostile\n").unwrap();
    fs::write(work.join(".gitattributes"), "result.txt merge=hostile\n").unwrap();
    fs::write(work.join("result.txt"), "other").unwrap();
    git(
        &work,
        &[
            "config",
            "merge.hostile.driver",
            &format!("touch {}; true", marker.display()),
        ],
    )
    .unwrap();
    publish(&f.journal, &f.record, &f.args).unwrap();
    assert!(publish(&f.journal, &second, &f.args).is_err());
    assert!(!marker.exists());
}
