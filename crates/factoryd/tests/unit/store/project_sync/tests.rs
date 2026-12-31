#[path = "../../../support/task_submission.rs"]
mod task_submission_support;
use super::*;
use task_submission_support::task_submission;

#[test]
fn stateless_sync_discovery_respects_other_assignments_and_confirmed_heads() {
    let source = || RunnerSources {
        id: ProjectId::new(),
        branch: "main".into(),
        repository: "factory:managed".into(),
        binding: None,
        mirror: None,
        setup: None,
        unassigned: false,
    };
    assert!(!source().resolve(Default::default()).initialize);
    assert!(
        RunnerSources {
            unassigned: true,
            ..source()
        }
        .resolve(Default::default())
        .initialize
    );
    let assigned = || RunnerSources {
        binding: Some("/copy".into()),
        mirror: Some("/copy".into()),
        setup: Some("legacy".into()),
        ..source()
    };
    let initial = assigned().resolve(Default::default());
    assert_eq!(initial.local, ["/copy"]);
    assert_eq!(initial.legacy.as_deref(), Some("legacy"));
    let confirmed = assigned().resolve(wire::State {
        head: Some("confirmed".into()),
        ..Default::default()
    });
    assert!(confirmed.local.is_empty() && confirmed.legacy.is_none());
    assert_eq!(confirmed.personal, ["/copy"]);
}

#[test]
fn stateless_native_git_retention_restores_exact_candidate_pin_and_preserves_failures() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    checked(repo, &["init", "--bare", "--object-format=sha1"]).unwrap();
    let tree = checked(repo, &["mktree"]).unwrap();
    let base = checked(repo, &["commit-tree", &tree, "-m", "base"]).unwrap();
    let oid = checked(
        repo,
        &["commit-tree", &tree, "-p", &base, "-m", "candidate"],
    )
    .unwrap();
    let reference = format!("refs/factory/commits/{oid}");
    assert!(!git(repo, &["show-ref", "--verify", &reference]).unwrap().0);
    for _ in 0..2 {
        keep(repo, &oid).unwrap();
        assert_eq!(checked(repo, &["rev-parse", &reference]).unwrap(), oid);
        checked(repo, &["update-ref", &reference, &base]).unwrap();
    }
    assert!(keep(repo, &"0".repeat(40)).is_err());
    assert!(keep(repo, "--all").is_err());
    let blob = checked(repo, &["hash-object", "-w", "--stdin"]).unwrap();
    assert!(keep(repo, &blob).is_err());
}

#[test]
fn stateless_native_fetch_supports_receiver_only_and_diverged_histories() {
    let source = tempfile::tempdir().unwrap();
    let repo = source.path();
    checked(repo, &["init", "--bare"]).unwrap();
    let tree = checked(repo, &["mktree"]).unwrap();
    let root = checked(repo, &["commit-tree", &tree, "-m", "root"]).unwrap();
    let head = checked(repo, &["commit-tree", &tree, "-p", &root, "-m", "head"]).unwrap();
    let fork = checked(repo, &["commit-tree", &tree, "-p", &root, "-m", "fork"]).unwrap();
    let descendant = checked(
        repo,
        &["commit-tree", &tree, "-p", &head, "-m", "descendant"],
    )
    .unwrap();
    let missing = "0".repeat(40);
    for from in [&root, &fork, &missing, &head, &descendant] {
        let receiver = tempfile::tempdir().unwrap();
        checked(receiver.path(), &["init", "--bare"]).unwrap();
        if from != &missing {
            checked(
                receiver.path(),
                &[
                    "fetch",
                    factory_platform::git_path(repo).unwrap().as_ref(),
                    from,
                ],
            )
            .unwrap();
        }
        checked(
            receiver.path(),
            &[
                "fetch",
                factory_platform::git_path(repo).unwrap().as_ref(),
                &head,
            ],
        )
        .unwrap();
        assert_eq!(
            checked(receiver.path(), &["cat-file", "-t", &head]).unwrap(),
            "commit"
        );
    }
}

#[test]
#[cfg(windows)]
fn stateless_git_retention_handles_verbatim_workspace_paths() {
    let root = tempfile::tempdir().unwrap();
    let repo = root.path().canonicalize().unwrap();
    assert!(repo.to_str().unwrap().starts_with(r"\\?\"));
    checked(&repo, &["init", "--bare", "--object-format=sha1"]).unwrap();
    let tree = checked(&repo, &["mktree"]).unwrap();
    let oid = checked(&repo, &["commit-tree", &tree, "-m", "long path candidate"]).unwrap();
    keep(&repo, &oid).unwrap();
    assert_eq!(
        checked(
            &repo,
            &["rev-parse", &format!("refs/factory/commits/{oid}")]
        )
        .unwrap(),
        oid
    );
}

#[test]
fn stateless_commit_distance_counts_the_two_sides_of_real_git_history() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    checked(repo, &["init", "--bare", "--object-format=sha1"]).unwrap();
    let tree = checked(repo, &["mktree"]).unwrap();
    let make = |name: &str, parent: Option<&str>| {
        let mut args = vec!["commit-tree", tree.as_str(), "-m", name];
        if let Some(parent) = parent {
            args.extend(["-p", parent]);
        }
        checked(repo, &args).unwrap()
    };
    let root = make("root", None);
    let first = make("first", Some(&root));
    let head = make("head", Some(&first));
    let fork = make("fork", Some(&root));
    assert_eq!(
        commit_distance(repo, &root, &head),
        Some(wire::CommitDistance {
            ahead: 0,
            behind: 2
        })
    );
    assert_eq!(
        commit_distance(repo, &head, &root),
        Some(wire::CommitDistance {
            ahead: 2,
            behind: 0
        })
    );
    assert_eq!(
        commit_distance(repo, &fork, &head),
        Some(wire::CommitDistance {
            ahead: 1,
            behind: 2
        })
    );
    assert_eq!(commit_distance(repo, &"0".repeat(40), &head), None);
    assert_eq!(commit_distance(repo, "--all", &head), None);
}

#[test]
fn stateless_sync_readiness_selects_only_receipts_conflicts_and_runner_blockers() {
    for forbidden in ["json", "data", "observed_oid", "replaced_oid", "SELECT *"] {
        assert!(
            !READY_SQL.contains(forbidden),
            "Readiness must not load {forbidden}"
        );
    }
    assert!(READY_SQL.contains("r.project_id=$1 AND r.oid=$2"));
    assert!(READY_SQL.contains("r.seen_ms>0 AND a.seen_ms>=$3"));
    assert!(READY_SQL.contains("project_sync_conflicts"));
    assert!(READY_SQL.contains("s.blocked_reason IS NOT NULL OR s.repair_request IS NOT NULL"));
    assert!(READY_SQL.contains("$4::text IS NULL OR r.runner_id=$4"));
}

// Compile-only without explicit database test permission.
#[test]
fn relational_sync_readiness_preserves_exact_oid_registration_and_live_runner_conflicts_and_repairs(
) {
    let db = Connection::open_test(std::path::Path::new(":memory:")).unwrap();
    let sql = format!(
        "WITH cases AS (SELECT n FROM generate_series(0,63) n),
        project_sync_ready AS (SELECT 'p'::text AS project_id,n::text AS runner_id,
            CASE WHEN n&1=0 THEN 'tip' ELSE 'other' END AS oid,
             CASE WHEN n&2=0 THEN 1000 ELSE 0 END AS seen_ms FROM cases),
        factory_merger_workers AS (SELECT ''::text AS runner_id,0 AS seen_ms WHERE false),
        automatic_runner_contacts AS (SELECT ''::text AS runner_id,0 AS seen_ms WHERE false),
        live_automatic_runners AS (SELECT n::text AS runner_id,
            CASE WHEN n&4=0 THEN 1000 ELSE 1 END AS seen_ms FROM cases),
        project_sync_conflicts AS (SELECT 'p'::text AS project_id WHERE $5::boolean
            UNION ALL SELECT 'unrelated'),
        project_sync_runner_state AS (SELECT 'p'::text AS project_id,n::text AS runner_key,
            CASE WHEN n&8<>0 THEN ''::text END AS blocked_reason,
            CASE WHEN n&16<>0 THEN 'request'::text END AS repair_request FROM cases
            UNION ALL SELECT 'unrelated','0','blocked','pending')
        {READY_SQL}"
    );
    let mut statement = db.prepare(&sql).unwrap();
    for conflict in [false, true] {
        for runner in [None, Some("0"), Some("32"), Some("missing")] {
            let actual = statement
                .query_map(params!["p", "tip", 100, runner, conflict], |row| {
                    row.get::<_, String>(0)
                })
                .unwrap()
                .collect::<pg::Result<Vec<_>>>()
                .unwrap();
            let expected = if conflict {
                Vec::new()
            } else {
                ["0", "32"]
                    .into_iter()
                    .filter(|id| runner.is_none_or(|runner| runner == *id))
                    .map(str::to_string)
                    .collect()
            };
            assert_eq!(actual, expected, "conflict={conflict}, runner={runner:?}");
        }
    }
}

fn save_fixture(store: &Store, id: ProjectId, state: &wire::State) {
    let mut connection = store.0.get().unwrap();
    let tx = connection.transaction().unwrap();
    save(&tx, id, state).unwrap();
    tx.commit().unwrap();
}

// Compile-only without explicit database test permission.
#[test]
fn sync_summary_distinguishes_local_commits_from_unavailable_copies() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open_test(&directory.path().join("targets.db")).unwrap();
    let project = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            name: "Targets".into(),
            key: None,
            logo: None,
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap()
        .id;
    save_fixture(
        &store,
        project,
        &wire::State {
            head: Some("a".repeat(40)),
            ..Default::default()
        },
    );
    let report = |phase, commit| wire::TargetReport {
        auto_submit_at_ms: None,
        name: "Desktop".into(),
        path: "/checkout".into(),
        commit,
        phase,
    };
    let summary = || {
        state(&store.0.read().unwrap(), project)
            .unwrap()
            .unwrap()
            .local_targets
    };
    let changed = RequestId::new();
    store
        .report_local_target(
            project,
            changed,
            report(wire::TargetPhase::LocalChanges, Some("b".repeat(40))),
        )
        .unwrap();
    assert_eq!(
        summary(),
        wire::LocalTargetActivity {
            waiting: 1,
            local_changes: true,
            ..Default::default()
        }
    );
    store
        .report_local_target(
            project,
            RequestId::new(),
            report(wire::TargetPhase::Unavailable, None),
        )
        .unwrap();
    assert_eq!(
        summary(),
        wire::LocalTargetActivity {
            waiting: 2,
            local_changes: true,
            blocked: true,
            ..Default::default()
        }
    );
    store
        .report_local_target(
            project,
            RequestId::new(),
            report(wire::TargetPhase::Syncing, None),
        )
        .unwrap();
    assert!(summary().working);

    store
        .0
        .get()
        .unwrap()
        .execute(
            "UPDATE project_local_targets SET seen_ms=0 WHERE project_id=$1",
            [project.to_string()],
        )
        .unwrap();
    store
        .report_local_target(
            project,
            RequestId::new(),
            report(wire::TargetPhase::Current, Some("a".repeat(40))),
        )
        .unwrap();
    assert_eq!(summary(), wire::LocalTargetActivity::default());
    assert_eq!(
        store
            .local_targets(project, Default::default())
            .unwrap()
            .entries
            .len(),
        4,
        "Offline checkouts stay visible in the detail list"
    );

    let revision = || {
        state(&store.0.read().unwrap(), project)
            .unwrap()
            .unwrap()
            .revision
    };
    let offline_revision = revision();
    store
        .report_local_target(
            project,
            changed,
            report(wire::TargetPhase::LocalChanges, Some("b".repeat(40))),
        )
        .unwrap();
    assert_eq!(
        summary(),
        wire::LocalTargetActivity {
            waiting: 1,
            local_changes: true,
            ..Default::default()
        }
    );
    assert_eq!(
        revision(),
        offline_revision + 1,
        "Reconnection must publish a sync update even for an identical report"
    );
    store
        .report_local_target(
            project,
            changed,
            report(wire::TargetPhase::Current, Some("a".repeat(40))),
        )
        .unwrap();
    assert_eq!(summary(), wire::LocalTargetActivity::default());
}

fn history() -> (tempfile::TempDir, String, String, String) {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    checked(repo, &["init", "--bare"]).unwrap();
    let tree = checked(repo, &["mktree"]).unwrap();
    let root = checked(repo, &["commit-tree", &tree, "-m", "base"]).unwrap();
    let left = checked(repo, &["commit-tree", &tree, "-p", &root, "-m", "left"]).unwrap();
    let right = checked(repo, &["commit-tree", &tree, "-p", &root, "-m", "right"]).unwrap();
    (dir, root, left, right)
}

#[test]
fn stateless_bootstrap_uses_source_events_without_waiting_for_time() {
    let (dir, _, left, right) = history();
    let project: Project = serde_json::from_value(serde_json::json!({
        "id":ProjectId::new(), "revision":1, "name":"Legacy", "repository":"https://example.invalid/repo.git",
        "base_branch":"main", "created_unix_ms":0
    })).unwrap();
    let mut state = wire::State {
        bootstrap_ms: 1,
        ..Default::default()
    };
    state.observed.insert("runner/cache".into(), left.clone());
    evaluate_bootstrap(dir.path(), &project, &mut state, 1).unwrap();
    assert!(state.head.is_none());
    assert!(state.conflict.is_empty());
    state.observed.insert("external".into(), right.clone());
    evaluate_bootstrap(dir.path(), &project, &mut state, 1).unwrap();
    assert!(state.head.is_none());
    assert_eq!(state.conflict.len(), 2);
    state.observed.insert("external".into(), left.clone());
    evaluate_bootstrap(dir.path(), &project, &mut state, 1).unwrap();
    assert_eq!(state.head, Some(left));
}

#[test]
fn stateless_bootstrap_conflicts_require_a_choice_even_for_cleanly_mergeable_tips() {
    let (dir, _, left, right) = history();
    let mut s = wire::State {
        bootstrap_ms: 1,
        ..Default::default()
    };
    s.observed.insert("one/cache".into(), left.clone());
    evaluate(dir.path(), &mut s, 2).unwrap();
    assert_eq!(s.head.as_ref(), Some(&left));
    s.observed.insert("two/cache".into(), right.clone());
    evaluate(dir.path(), &mut s, 3).unwrap();
    assert_eq!(s.head.as_ref(), Some(&left));
    assert!(s.conflict.contains(&left));
    assert!(s.conflict.contains(&right));
    let before = s.clone();
    evaluate(dir.path(), &mut s, 4).unwrap();
    assert_eq!(s, before, "Repeated observations must not choose a source");
}

#[test]
fn selection_does_not_readopt_losing_branch_and_keeps_last_confirmed_base() {
    let (dir, root, left, right) = history();
    let mut s = wire::State {
        head: Some(root.clone()),
        ..Default::default()
    };
    s.observed.insert("one/cache".into(), left.clone());
    s.observed.insert("external".into(), right.clone());
    evaluate(dir.path(), &mut s, 10_000).unwrap();
    assert_eq!(s.head, Some(root));
    s.head = Some(left.clone());
    s.replace.insert("external".into(), right);
    evaluate(dir.path(), &mut s, 11_000).unwrap();
    assert_eq!(s.head, Some(left));
    assert!(s.conflict.is_empty());
}

#[test]
fn content_conflicts_keep_the_confirmed_main_and_both_source_tips() {
    let (dir, root, _, _) = history();
    let mut tips = Vec::new();
    for content in ["left", "right"] {
        let file = dir.path().join("blob");
        fs::write(&file, content).unwrap();
        let blob = checked(dir.path(), &["hash-object", "-w", file.to_str().unwrap()]).unwrap();
        checked(dir.path(), &["read-tree", "--empty"]).unwrap();
        checked(
            dir.path(),
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                "100644",
                &blob,
                "same-file",
            ],
        )
        .unwrap();
        let tree = checked(dir.path(), &["write-tree"]).unwrap();
        tips.push(
            checked(
                dir.path(),
                &["commit-tree", &tree, "-p", &root, "-m", content],
            )
            .unwrap(),
        );
    }
    let mut s = wire::State {
        head: Some(root.clone()),
        ..Default::default()
    };
    s.observed.insert("a/cache".into(), tips[0].clone());
    s.observed.insert("b/cache".into(), tips[1].clone());
    evaluate(dir.path(), &mut s, 10_000).unwrap();
    assert_eq!(s.head, Some(root));
    assert_eq!(s.conflict.len(), 3);
    assert!(tips.iter().all(|tip| s.conflict.contains(tip)));
    let before = s.clone();
    evaluate(dir.path(), &mut s, 20_000).unwrap();
    assert_eq!(s, before, "A failed merge must not silently pick a winner");
}

#[test]
fn clean_queue_merge_is_deterministic_and_contains_both_tips() {
    let (dir, root, left, right) = history();
    assert_eq!(
        merge_tips(dir.path(), &root, &[left.clone()]).unwrap(),
        Some(left.clone())
    );
    let merge = merge_tips(dir.path(), &left, &[right.clone()])
        .unwrap()
        .unwrap();
    assert!(ancestor(dir.path(), &left, &merge).unwrap());
    assert!(ancestor(dir.path(), &right, &merge).unwrap());
    assert_eq!(
        merge_tips(dir.path(), &left, &[right]).unwrap(),
        Some(merge)
    );
}

fn stateless_merge_fixture(normalization: bool) -> (tempfile::TempDir, String, String, String) {
    let directory = tempfile::tempdir().unwrap();
    let repo = directory.path();
    checked(repo, &["init", "-b", "main"]).unwrap();
    checked(repo, &["config", "core.autocrlf", "false"]).unwrap();
    let commit = |contents: &[u8], attributes: bool, parent: Option<&str>| {
        std::fs::write(repo.join("file.txt"), contents).unwrap();
        if attributes {
            std::fs::write(repo.join(".gitattributes"), b"file.txt text eol=lf\n").unwrap();
        } else if repo.join(".gitattributes").exists() {
            std::fs::remove_file(repo.join(".gitattributes")).unwrap();
        }
        checked(repo, &["add", "-A"]).unwrap();
        let tree = checked(repo, &["write-tree"]).unwrap();
        let mut args = vec!["commit-tree", &tree, "-m", "fixture"];
        if let Some(parent) = parent {
            args.extend(["-p", parent]);
        }
        checked(repo, &args).unwrap()
    };
    let root = commit(b"first\r\nmiddle\r\nlast\r\n", false, None);
    checked(repo, &["update-ref", "refs/heads/main", &root]).unwrap();
    let left = commit(
        if normalization {
            b"first\nmiddle\nlast\n"
        } else {
            b"first\r\nleft\r\nlast\r\n"
        },
        normalization,
        Some(&root),
    );
    let right = commit(b"first\r\nright\r\nlast\r\n", false, Some(&root));
    (directory, root, left, right)
}

#[test]
fn stateless_git_hands_line_ending_conflicts_to_the_merger_without_retrying() {
    let (directory, root, left, right) = stateless_merge_fixture(true);
    let repo = directory.path();
    let original_file = std::fs::read(repo.join("file.txt")).unwrap();
    let original_status = checked(repo, &["status", "--porcelain=v1"]).unwrap();
    let capture = crate::store::git_journal::Capture::start();
    assert_eq!(merge_tips(repo, &left, &[right]).unwrap(), None);
    capture.assert_single_object_merge(repo);
    assert_eq!(checked(repo, &["rev-parse", "HEAD"]).unwrap(), root);
    assert_eq!(std::fs::read(repo.join("file.txt")).unwrap(), original_file);
    assert_eq!(
        checked(repo, &["status", "--porcelain=v1"]).unwrap(),
        original_status
    );
}

#[test]
fn stateless_git_never_forces_a_winner_for_real_content_conflicts() {
    let (directory, root, left, right) = stateless_merge_fixture(false);
    let repo = directory.path();
    let capture = crate::store::git_journal::Capture::start();
    assert_eq!(merge_tips(repo, &left, &[right]).unwrap(), None);
    capture.assert_single_object_merge(repo);
    assert_eq!(checked(repo, &["rev-parse", "HEAD"]).unwrap(), root);
    assert_eq!(
        std::fs::read(repo.join("file.txt")).unwrap(),
        b"first\r\nright\r\nlast\r\n"
    );
}

#[test]
fn stateless_git_bare_factory_merges_only_objects_and_reports_real_conflicts() {
    for normalize in [false, true] {
        let (directory, root, left, right) = stateless_merge_fixture(normalize);
        let repo = directory.path().join("factory.git");
        std::fs::rename(directory.path().join(".git"), &repo).unwrap();
        checked(&repo, &["config", "core.bare", "true"]).unwrap();
        std::fs::remove_file(repo.join("index")).unwrap();
        let capture = crate::store::git_journal::Capture::start();
        let result = merge_tips(&repo, &left, &[right]).unwrap();
        capture.assert_single_object_merge(&repo);
        assert_eq!(result, None);
        assert!(!repo.join("index").exists());
        assert_eq!(checked(&repo, &["rev-parse", "HEAD"]).unwrap(), root);
    }
}

#[test]
fn stateless_git_invocation_errors_are_not_content_conflicts() {
    let (directory, _, left, right) = stateless_merge_fixture(false);
    let repo = directory.path();
    let conflict = git_output(repo, &["merge-tree", "--write-tree", &left, &right], &[]).unwrap();
    assert_eq!(merge_succeeded(&conflict).unwrap(), false);
    for args in [
        vec!["merge-tree", "--invalid-factory-option"],
        vec!["merge-tree", "--write-tree", &left, "missing-commit"],
    ] {
        let failed = git_output(repo, &args, &[]).unwrap();
        assert!(merge_succeeded(&failed).is_err());
    }
    assert!(merge_tips(repo, &left, &["f".repeat(40)]).is_err());
}

fn validate_fixture_candidate(store: &Store, project: ProjectId, runner: RunnerId) {
    store
        .identify_runner(runner, "Validation fixture", None)
        .unwrap();
    store
        .observe_automatic_runner_location(runner, true, false, false, false)
        .unwrap();
    store.0.get().unwrap().execute("INSERT INTO project_runner_bindings(project_id,runner_id,repository_path,service_registration)
        VALUES($1,$2,'/fixture','fixture') ON CONFLICT(project_id,runner_id) DO NOTHING",
        params![project.to_string(),runner.to_string()]).unwrap();
    let registration = RegistrationId::new();
    let job = store
        .claim_project_check(runner, registration)
        .unwrap()
        .expect("pending validation");
    assert_eq!(job.project, project);
    assert!(
        !store
            .update_project_check(
                runner,
                RegistrationId::new(),
                job.id,
                factory_protocol::project_checks::Update {
                    exit_code: Some(0),
                    ..Default::default()
                }
            )
            .unwrap(),
        "A different registration cannot authorize integration"
    );
    let update = factory_protocol::project_checks::Update {
        exit_code: Some(0),
        ..Default::default()
    };
    assert!(store
        .update_project_check(runner, registration, job.id, update.clone())
        .unwrap());
    assert!(
        store
            .update_project_check(runner, registration, job.id, update)
            .unwrap(),
        "Lost acknowledgements replay safely"
    );
    store.integration_tick().unwrap();
}

include!("repair_and_delivery.rs");
