#[path = "../../../support/task_submission.rs"]
mod task_submission_support;
use task_submission_support::task_submission;
use super::*;

#[test]
fn stateless_sync_discovery_respects_other_assignments_and_confirmed_heads() {
    let source=||RunnerSources {
        id:ProjectId::new(),branch:"main".into(),repository:"factory:managed".into(),
        binding:None,mirror:None,setup:None,unassigned:false,
    };
    assert!(!source().resolve(Default::default()).initialize);
    assert!(RunnerSources {unassigned:true,..source()}.resolve(Default::default()).initialize);
    let assigned=||RunnerSources {
        binding:Some("/copy".into()),mirror:Some("/copy".into()),setup:Some("legacy".into()),..source()
    };
    let initial=assigned().resolve(Default::default());
    assert_eq!(initial.local,["/copy"]);
    assert_eq!(initial.legacy.as_deref(),Some("legacy"));
    let confirmed=assigned().resolve(wire::State {head:Some("confirmed".into()),..Default::default()});
    assert!(confirmed.local.is_empty() && confirmed.legacy.is_none());
    assert_eq!(confirmed.personal,["/copy"]);
}

#[test]
fn stateless_native_git_retention_restores_exact_candidate_pin_and_preserves_failures() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    checked(repo, &["init", "--bare", "--object-format=sha1"]).unwrap();
    let tree = checked(repo, &["mktree"]).unwrap();
    let base = checked(repo, &["commit-tree", &tree, "-m", "base"]).unwrap();
    let oid = checked(repo, &["commit-tree", &tree, "-p", &base, "-m", "candidate"]).unwrap();
    let reference = format!("refs/factory/commits/{oid}");
    assert!(!git(repo, &["show-ref", "--verify", &reference]).unwrap().0);
    for _ in 0..2 {
        keep(repo,&oid).unwrap();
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
    let source=tempfile::tempdir().unwrap();
    let repo=source.path();
    checked(repo,&["init","--bare"]).unwrap();
    let tree=checked(repo,&["mktree"]).unwrap();
    let root=checked(repo,&["commit-tree",&tree,"-m","root"]).unwrap();
    let head=checked(repo,&["commit-tree",&tree,"-p",&root,"-m","head"]).unwrap();
    let fork=checked(repo,&["commit-tree",&tree,"-p",&root,"-m","fork"]).unwrap();
    let descendant=checked(repo,&["commit-tree",&tree,"-p",&head,"-m","descendant"]).unwrap();
    let missing="0".repeat(40);
    for from in [&root,&fork,&missing,&head,&descendant] {
        let receiver=tempfile::tempdir().unwrap();
        checked(receiver.path(),&["init","--bare"]).unwrap();
        if from!=&missing {
            checked(receiver.path(),&["fetch",factory_platform::git_path(repo).unwrap().as_ref(),from]).unwrap();
        }
        checked(receiver.path(),&["fetch",factory_platform::git_path(repo).unwrap().as_ref(),&head]).unwrap();
        assert_eq!(checked(receiver.path(),&["cat-file","-t",&head]).unwrap(),"commit");
    }
}

#[test]
#[cfg(windows)]
fn stateless_git_retention_handles_verbatim_workspace_paths() {
    let root=tempfile::tempdir().unwrap();
    let repo=root.path().canonicalize().unwrap();
    assert!(repo.to_str().unwrap().starts_with(r"\\?\"));
    checked(&repo,&["init","--bare","--object-format=sha1"]).unwrap();
    let tree=checked(&repo,&["mktree"]).unwrap();
    let oid=checked(&repo,&["commit-tree",&tree,"-m","long path candidate"]).unwrap();
    keep(&repo,&oid).unwrap();
    assert_eq!(checked(&repo,&["rev-parse",&format!("refs/factory/commits/{oid}")]).unwrap(),oid);
}

#[test]
fn stateless_commit_distance_counts_the_two_sides_of_real_git_history() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    checked(repo, &["init", "--bare", "--object-format=sha1"]).unwrap();
    let tree = checked(repo, &["mktree"]).unwrap();
    let make = |name: &str, parent: Option<&str>| {
        let mut args = vec!["commit-tree", tree.as_str(), "-m", name];
        if let Some(parent) = parent { args.extend(["-p", parent]); }
        checked(repo, &args).unwrap()
    };
    let root = make("root", None);
    let first = make("first", Some(&root));
    let head = make("head", Some(&first));
    let fork = make("fork", Some(&root));
    assert_eq!(commit_distance(repo, &root, &head), Some(wire::CommitDistance { ahead: 0, behind: 2 }));
    assert_eq!(commit_distance(repo, &head, &root), Some(wire::CommitDistance { ahead: 2, behind: 0 }));
    assert_eq!(commit_distance(repo, &fork, &head), Some(wire::CommitDistance { ahead: 1, behind: 2 }));
    assert_eq!(commit_distance(repo, &"0".repeat(40), &head), None);
    assert_eq!(commit_distance(repo, "--all", &head), None);
}

#[test]
fn stateless_sync_readiness_selects_only_receipts_conflicts_and_runner_blockers() {
    for forbidden in ["json","data","observed_oid","replaced_oid","SELECT *"] {
        assert!(!READY_SQL.contains(forbidden),"Readiness must not load {forbidden}");
    }
    assert!(READY_SQL.contains("r.project_id=$1 AND r.oid=$2"));
    assert!(READY_SQL.contains("r.seen_ms>0 AND a.seen_ms>=$3"));
    assert!(READY_SQL.contains("project_sync_conflicts"));
    assert!(READY_SQL.contains("s.blocked_reason IS NOT NULL OR s.repair_request IS NOT NULL"));
    assert!(READY_SQL.contains("$4::text IS NULL OR r.runner_id=$4"));
}

// Compile-only without explicit database test permission.
#[test]
fn relational_sync_readiness_preserves_exact_oid_registration_and_live_runner_conflicts_and_repairs() {
    let db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
    let sql=format!("WITH cases AS (SELECT n FROM generate_series(0,63) n),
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
        {READY_SQL}");
    let mut statement=db.prepare(&sql).unwrap();
    for conflict in [false,true] {
        for runner in [None,Some("0"),Some("32"),Some("missing")] {
            let actual=statement.query_map(params!["p","tip",100,runner,conflict],|row|row.get::<_,String>(0))
                .unwrap().collect::<pg::Result<Vec<_>>>().unwrap();
            let expected=if conflict {Vec::new()} else {
                ["0","32"].into_iter().filter(|id|runner.is_none_or(|runner|runner==*id))
                    .map(str::to_string).collect()
            };
            assert_eq!(actual,expected,"conflict={conflict}, runner={runner:?}");
        }
    }
}

fn save_fixture(store: &Store,id: ProjectId,state: &wire::State) {
    let mut connection=store.0.get().unwrap();
    let tx=connection.transaction().unwrap();
    save(&tx,id,state).unwrap();
    tx.commit().unwrap();
}

// Compile-only without explicit database test permission.
#[test]
fn sync_summary_distinguishes_local_commits_from_unavailable_copies() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open_test(&directory.path().join("targets.db")).unwrap();
    let project = store.create_project(CreateProject {
        request_id: RequestId::new(), name: "Targets".into(), key: None, logo: None,
        repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap().id;
    save_fixture(&store, project, &wire::State { head: Some("a".repeat(40)), ..Default::default() });
    let report = |phase, commit| wire::TargetReport {auto_submit_at_ms:None,
        name: "Desktop".into(), path: "/checkout".into(), commit, phase,
    };
    let summary = || state(&store.0.read().unwrap(), project).unwrap().unwrap().local_targets;
    let changed = RequestId::new();
    store.report_local_target(project, changed,
        report(wire::TargetPhase::LocalChanges, Some("b".repeat(40)))).unwrap();
    assert_eq!(summary(), wire::LocalTargetActivity {
        waiting: 1, local_changes: true, ..Default::default()
    });
    store.report_local_target(project, RequestId::new(), report(wire::TargetPhase::Unavailable, None)).unwrap();
    assert_eq!(summary(), wire::LocalTargetActivity {
        waiting: 2, local_changes: true, blocked: true, ..Default::default()
    });
    store.report_local_target(project, RequestId::new(),
        report(wire::TargetPhase::Syncing, None)).unwrap();
    assert!(summary().working);

    store.0.get().unwrap().execute("UPDATE project_local_targets SET seen_ms=0 WHERE project_id=$1",
        [project.to_string()]).unwrap();
    store.report_local_target(project, RequestId::new(),
        report(wire::TargetPhase::Current, Some("a".repeat(40)))).unwrap();
    assert_eq!(summary(), wire::LocalTargetActivity::default());
    assert_eq!(store.local_targets(project, Default::default()).unwrap().entries.len(), 4,
        "Offline checkouts stay visible in the detail list");

    let revision = || state(&store.0.read().unwrap(), project).unwrap().unwrap().revision;
    let offline_revision = revision();
    store.report_local_target(project, changed,
        report(wire::TargetPhase::LocalChanges, Some("b".repeat(40)))).unwrap();
    assert_eq!(summary(), wire::LocalTargetActivity { waiting: 1, local_changes: true, ..Default::default() });
    assert_eq!(revision(), offline_revision + 1, "Reconnection must publish a sync update even for an identical report");
    store.report_local_target(project, changed,
        report(wire::TargetPhase::Current, Some("a".repeat(40)))).unwrap();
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
    let mut state = wire::State { bootstrap_ms: 1, ..Default::default() };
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
    let mut s = wire::State { bootstrap_ms: 1, ..Default::default() };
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
    let mut s = wire::State { head: Some(root.clone()), ..Default::default() };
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
        checked(dir.path(), &["update-index", "--add", "--cacheinfo", "100644", &blob, "same-file"]).unwrap();
        let tree = checked(dir.path(), &["write-tree"]).unwrap();
        tips.push(checked(dir.path(), &["commit-tree", &tree, "-p", &root, "-m", content]).unwrap());
    }
    let mut s = wire::State { head: Some(root.clone()), ..Default::default() };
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
    assert_eq!(merge_tips(dir.path(), &root, &[left.clone()]).unwrap(), Some(left.clone()));
    let merge = merge_tips(dir.path(), &left, &[right.clone()]).unwrap().unwrap();
    assert!(ancestor(dir.path(), &left, &merge).unwrap());
    assert!(ancestor(dir.path(), &right, &merge).unwrap());
    assert_eq!(merge_tips(dir.path(), &left, &[right]).unwrap(), Some(merge));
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
        if let Some(parent) = parent { args.extend(["-p", parent]); }
        checked(repo, &args).unwrap()
    };
    let root = commit(b"first\r\nmiddle\r\nlast\r\n", false, None);
    checked(repo, &["update-ref", "refs/heads/main", &root]).unwrap();
    let left = commit(if normalization { b"first\nmiddle\nlast\n" }
        else { b"first\r\nleft\r\nlast\r\n" }, normalization, Some(&root));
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
    assert_eq!(checked(repo, &["status", "--porcelain=v1"]).unwrap(), original_status);
}

#[test]
fn stateless_git_never_forces_a_winner_for_real_content_conflicts() {
    let (directory, root, left, right) = stateless_merge_fixture(false);
    let repo = directory.path();
    let capture = crate::store::git_journal::Capture::start();
    assert_eq!(merge_tips(repo, &left, &[right]).unwrap(), None);
    capture.assert_single_object_merge(repo);
    assert_eq!(checked(repo, &["rev-parse", "HEAD"]).unwrap(), root);
    assert_eq!(std::fs::read(repo.join("file.txt")).unwrap(), b"first\r\nright\r\nlast\r\n");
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
    let (directory,_,left,right)=stateless_merge_fixture(false);
    let repo=directory.path();
    let conflict=git_output(repo,&["merge-tree","--write-tree",&left,&right],&[]).unwrap();
    assert_eq!(merge_succeeded(&conflict).unwrap(),false);
    for args in [
        vec!["merge-tree","--invalid-factory-option"],
        vec!["merge-tree","--write-tree",&left,"missing-commit"],
    ] {
        let failed=git_output(repo,&args,&[]).unwrap();
        assert!(merge_succeeded(&failed).is_err());
    }
    assert!(merge_tips(repo,&left,&["f".repeat(40)]).is_err());
}

fn validate_fixture_candidate(store:&Store,project:ProjectId,runner:RunnerId) {
    store.identify_runner(runner,"Validation fixture",None).unwrap();
    store.observe_automatic_runner_location(runner,true,false,false,false).unwrap();
    store.0.get().unwrap().execute("INSERT INTO project_runner_bindings(project_id,runner_id,repository_path,service_registration)
        VALUES($1,$2,'/fixture','fixture') ON CONFLICT(project_id,runner_id) DO NOTHING",
        params![project.to_string(),runner.to_string()]).unwrap();
    let registration=RegistrationId::new();
    let job=store.claim_project_check(runner,registration).unwrap().expect("pending validation");
    assert_eq!(job.project,project);
    assert!(!store.update_project_check(runner,RegistrationId::new(),job.id,
        factory_protocol::project_checks::Update {exit_code:Some(0),..Default::default()}).unwrap(),
        "A different registration cannot authorize integration");
    let update=factory_protocol::project_checks::Update {exit_code:Some(0),..Default::default()};
    assert!(store.update_project_check(runner,registration,job.id,update.clone()).unwrap());
    assert!(store.update_project_check(runner,registration,job.id,update).unwrap(),"Lost acknowledgements replay safely");
    store.integration_tick().unwrap();
}

#[test]
fn stale_proposal_approval_requeues_original_commit_after_an_unrelated_entry_advances_head() {
    use wire::IntegrationStatus::*;
    let (history, root, submitted, later) = history();
    let proposed = merge_tips(history.path(), &submitted, std::slice::from_ref(&later)).unwrap().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open_test(&directory.path().join("queue.db")).unwrap();
    let project = store.create_project(CreateProject {
        request_id: RequestId::new(), name: "Queue".into(), key: None, logo: None,
        repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap().id;
    let repo = store.sync_repo(project, &root).unwrap();
    let runner = RunnerId::new();
    checked(&repo, &["-c", "protocol.file.allow=always", "fetch", history.path().to_str().unwrap(), &root]).unwrap();
    keep(&repo, &root).unwrap();
    save_fixture(&store, project, &wire::State { head: Some(root.clone()), revision: 1, ..Default::default() });
    let submit = |oid: &str| {
        keep(history.path(), oid).unwrap();
        checked(&repo,&["fetch",factory_platform::git_path(history.path()).unwrap().as_ref(),oid]).unwrap();
        store.submit_personal(project, wire::PersonalSubmission { oid: oid.into(), runner:Some(runner),desktop:None }).unwrap()
    };
    let original = submit(&submitted);
    checked(&repo, &["-c", "protocol.file.allow=always", "fetch", history.path().to_str().unwrap(), &proposed]).unwrap();
    keep(&repo, &proposed).unwrap();
    // Fixture for a retained Merger proposal, not an operator approval.
    store.0.get().unwrap().execute("UPDATE project_integrations SET status='proposed',base_oid=$1,resolution_oid=$2 WHERE sequence=$3",
        params![root,proposed,original.sequence]).unwrap();
    let newer = submit(&later);
    assert!(newer.sequence > original.sequence);
    // Simulate another already completed integration. The background tick
    // now finalizes retained proposals automatically, so advancing the
    // fixture explicitly is necessary to exercise a stale legacy approval.
    {
        let mut connection=store.0.get().unwrap();
        let tx=connection.transaction().unwrap();
        tx.execute("UPDATE project_sync SET head=$1,revision=revision+1 WHERE project_id=$2",
            params![later,project.to_string()]).unwrap();
        tx.execute("UPDATE project_integrations SET status='integrated',base_oid=$1,result_oid=$2 WHERE sequence=$3",
            params![root,later,newer.sequence]).unwrap();
        tx.commit().unwrap();
    }
    assert_eq!(state(&store.0.get().unwrap(), project).unwrap().unwrap().head.as_deref(), Some(later.as_str()));
    let stale = store.approve_resolution(project, original.sequence,
        wire::ApproveResolution { base: root, resolution: proposed.clone() }).unwrap();
    assert_eq!(stale.status, Queued);
    assert_eq!(stale.oid, submitted);
    assert!(stale.resolution.is_none());
    assert_eq!(state(&store.0.get().unwrap(), project).unwrap().unwrap().head.as_deref(), Some(later.as_str()));
    store.integration_tick().unwrap();
    assert_eq!(state(&store.0.get().unwrap(),project).unwrap().unwrap().head.as_deref(),Some(later.as_str()),
        "The merged candidate cannot advance the base before validation");
    validate_fixture_candidate(&store,project,runner);
    let page = store.integrations(project, wire::IntegrationQuery::default()).unwrap();
    let entry = page.entries.iter().find(|row| row.sequence == original.sequence).unwrap();
    assert_eq!(entry.status, Integrated);
    assert_eq!(entry.base.as_deref(), Some(later.as_str()));
    assert_ne!(entry.result.as_deref(), Some(proposed.as_str()));
}

#[test]
fn bundle_offer_and_readiness_are_scoped_to_exact_confirmed_commit() {
    use futures_util::FutureExt;
    let (gitdir, root, left, _) = history();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("state.db")).unwrap();
    let project = store.create_project(CreateProject {
        request_id: RequestId::new(), name: "Sync".into(), key: None, logo: None,
        repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    let a = RunnerId::new();
    let b = RunnerId::new();
    for runner in [a,b] { store.observe_automatic_runner_location(runner, true, false, false, false).unwrap(); }
    store.sync_projects(a).unwrap();
    let offer = |oid: &str| {
        keep(gitdir.path(), oid).unwrap();
        let repo=store.sync_repo(project.id,oid).unwrap();
        checked(&repo,&["fetch",factory_platform::git_path(gitdir.path()).unwrap().as_ref(),oid]).unwrap();
        store.sync_offer(a, project.id, wire::Input { registration: RegistrationId::new(), source: "cache".into(), oid: oid.into(), error: None })
    };
    assert!(offer(&root).unwrap().head.is_none());
    let wake = store.scheduler_wakeup();
    assert!(wake.notified().now_or_never().is_some());
    assert!(offer(&root).unwrap().head.is_none());
    assert!(wake.notified().now_or_never().is_none());
    {
        let mut db = store.0.get().unwrap();
        let mut s = state(&db, project.id).unwrap().unwrap();
        s.bootstrap_ms = 1;
        let tx=db.transaction().unwrap();
        save(&tx, project.id, &s).unwrap();
        tx.commit().unwrap();
    }
    assert_eq!(store.sync_projects(b).unwrap()[0].state.head.as_deref(), Some(root.as_str()));
    assert!(store.git_transport_repository(project.id,"sha1").unwrap().is_dir());
    store.sync_ack(b, project.id, &root).unwrap();
    assert!(wake.notified().now_or_never().is_some());
    store.sync_ack(b, project.id, &root).unwrap();
    assert!(wake.notified().now_or_never().is_none());
    store.0.get().unwrap().execute(
        "UPDATE project_sync_ready SET seen_ms=0 WHERE project_id=$1",
        [project.id.to_string()],
    ).unwrap();
    store.sync_ack(b, project.id, &root).unwrap();
    assert!(wake.notified().now_or_never().is_some());
    assert_eq!(ready(&store.0.get().unwrap(), project.id, None, &root).unwrap(), vec![b]);
    assert!(offer(&left).is_err(), "Runner offers must not advance a confirmed Factory base");
    let submission = store.submit_personal(project.id, wire::PersonalSubmission { oid: left.clone(), runner: Some(a),desktop:None }).unwrap();
    assert_eq!(submission.status, wire::IntegrationStatus::Queued);
    assert_eq!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap().head.as_deref(), Some(root.as_str()));
    store.integration_tick().unwrap();
    assert_eq!(state(&store.0.get().unwrap(),project.id).unwrap().unwrap().head.as_deref(),Some(root.as_str()),
        "An unvalidated candidate is not the Factory base");
    validate_fixture_candidate(&store,project.id,a);
    assert_eq!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap().head.as_deref(), Some(left.as_str()));
    assert!(store.sync_ack(b, project.id, &root).is_err());
    assert!(ready(&store.0.get().unwrap(), project.id, None, &left).unwrap().is_empty());
    store.sync_ack(a, project.id, &left).unwrap();
    assert_eq!(ready(&store.0.get().unwrap(), project.id, None, &left).unwrap(), vec![a]);
    store.sync_ack(b, project.id, &left).unwrap();
    assert_eq!(ready(&store.0.get().unwrap(), project.id, None, &left).unwrap().len(), 2);
    store.sync_report(b, project.id, &left, Some("Local edits: commit or save them; sync retries automatically")).unwrap();
    let blocked = state(&store.0.get().unwrap(), project.id).unwrap().unwrap();
    assert!(blocked.blocked.contains_key(&b.to_string()));
    assert_eq!(ready(&store.0.get().unwrap(), project.id, None, &left).unwrap(), vec![a]);
    store.sync_report(b, project.id, &root, None).unwrap_err();
    assert_eq!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap(), blocked);
    store.sync_report(b, project.id, &left, Some("Local edits: commit or save them; sync retries automatically")).unwrap();
    assert_eq!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap(), blocked,
        "Repeated failures must not flood project events");
    store.sync_ack(b, project.id, &left).unwrap();
    assert!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap().blocked.is_empty());
    assert_eq!(ready(&store.0.get().unwrap(), project.id, None, &left).unwrap().len(), 2);
    let mut conflict = state(&store.0.get().unwrap(), project.id).unwrap().unwrap();
    conflict.conflict = vec![root, left.clone()];
    save_fixture(&store,project.id,&conflict);
    assert!(ready(&store.0.get().unwrap(), project.id, None, &left).unwrap().is_empty(),
        "Previously acknowledged runners must not start fresh work on a conflicted main");
    assert!(store.sync_ack(a, project.id, &left).is_err());
}

#[test]
fn explicit_repairs_keep_factory_head_survive_restart_and_require_the_exact_receipt() {
    let (history, root, left, right) = history();
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("repair.db");
    let store = Store::open_test(&database).unwrap();
    let project = store.create_project(CreateProject {
        request_id: RequestId::new(), name: "Repair all".into(), key: None, logo: None,
        repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    let runners = [RunnerId::new(), RunnerId::new()];
    for runner in runners { store.observe_automatic_runner_location(runner, true, false, false, false).unwrap(); }
    let repo = store.sync_repo(project.id, &root).unwrap();
    for oid in [&root, &left, &right] {
        checked(&repo, &["-c", "protocol.file.allow=always", "fetch", history.path().to_str().unwrap(), oid]).unwrap();
        keep(&repo, oid).unwrap();
    }
    let initial = wire::State {
        head: Some(root.clone()), conflict: vec![root.clone(), left.clone(), right.clone()], revision: 3,
        observed: [(format!("{}/cache", runners[0]), left.clone()), (format!("{}/cache", runners[1]), right.clone())].into(),
        blocked: [(runners[0].to_string(), "Local conflict".into())].into(),
        ..Default::default()
    };
    save_fixture(&store,project.id,&initial);
    let request = RequestId::new();
    assert!(store.repair_sync(project.id, wire::Repair {
        request_id: RequestId::new(), revision: 3, runners: runners.to_vec(), selected: None,
    }).is_err());
    let repair = || wire::Repair { request_id: request, revision: 3, runners: runners.to_vec(), selected: Some(root.clone()) };
    let queued = store.repair_sync(project.id, repair()).unwrap();
    assert_eq!(queued.head, Some(root.clone()), "The explicitly selected base is retained");
    assert!(queued.conflict.is_empty());
    assert_eq!(queued.repairs.len(), 2);
    assert!(queued.blocked.is_empty(), "Old checkout failures are superseded by the pending repair");
    assert_eq!(store.repair_sync(project.id, repair()).unwrap(), queued, "UI retries must be idempotent");
    for tip in [&left, &right] { checked(&repo, &["cat-file", "-e", tip]).unwrap(); }
    drop(store);
    let store = Store::open_test(&database).unwrap();
    for runner in runners { store.observe_automatic_runner_location(runner, true, false, false, false).unwrap(); }
    assert_eq!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap(), queued);
    let receipt = |request_id, oid: &str| wire::RepairReceipt { request_id, oid: oid.into() };
    assert!(store.complete_sync_repair(runners[0], project.id, receipt(RequestId::new(), &root)).is_err());
    assert!(store.complete_sync_repair(runners[0], project.id, receipt(request, &left)).is_err());
    store.sync_report(runners[0], project.id, &root, Some("Repair attempt failed")).unwrap();
    let failed = state(&store.0.get().unwrap(), project.id).unwrap().unwrap();
    assert!(failed.blocked.contains_key(&runners[0].to_string()) && failed.repairs.len() == 2,
        "A new blocker stays visible while the durable repair can retry");
    // Even a concurrent ordinary ACK must not bypass the pending repair.
    store.sync_ack(runners[0], project.id, &root).unwrap();
    assert!(ready(&store.0.get().unwrap(), project.id, None, &root).unwrap().is_empty());
    store.complete_sync_repair(runners[0], project.id, receipt(request, &root)).unwrap();
    assert_eq!(ready(&store.0.get().unwrap(), project.id, None, &root).unwrap(), vec![runners[0]]);
    assert_eq!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap().repairs.len(), 1);
    store.complete_sync_repair(runners[1], project.id, receipt(request, &root)).unwrap();
    let finished = state(&store.0.get().unwrap(), project.id).unwrap().unwrap();
    assert!(finished.repairs.is_empty() && finished.blocked.is_empty());
    store.repair_sync(project.id, repair()).unwrap();
    assert_eq!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap(), finished,
        "A lost UI confirmation must not recreate finished repair jobs");
    store.sync_report(runners[0], project.id, &root, Some("A later checkout failure")).unwrap();
    store.complete_sync_repair(runners[0], project.id, receipt(request, &root)).unwrap();
    assert!(state(&store.0.get().unwrap(), project.id).unwrap().unwrap().blocked.contains_key(&runners[0].to_string()));
    assert!(!ready(&store.0.get().unwrap(), project.id, None, &root).unwrap().contains(&runners[0]),
        "An old repair receipt cannot hide a new sync failure");
}

#[test]
fn sync_changes_preserve_assigned_work_but_fence_conflicting_checkout_state() {
    for role in ["merger", "continuation", "manual", "fresh"] {
        for runner_changed in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open_test(&dir.path().join("state.db")).unwrap();
            let runner = RunnerId::new();
            let project = store.create_project(CreateProject {
                request_id: RequestId::new(), name: "Sync recovery".into(), key: None, logo: None,
                repository: "factory:managed".into(), base_branch: "main".into(),
            }).unwrap();
            store.update_profile(project.id, UpdateProfile {
                request_id: RequestId::new(), expected_revision: project.revision,
                profile: ExecutionProfile { provider_id: "test".into(), model_id: "test".into(), ..Default::default() },
            }).unwrap();
            let ticket = store.submit_task(task_submission(SaveTask {
                request_id: RequestId::new(), id: None, expected_revision: Revision(0),
                project_id: project.id, requested_session: None, prompt: "Keep my work".into(), images: vec![],
            })).unwrap();
            let owner = store.create_stream(CreateStream {
                request_id: RequestId::new(), project_id: project.id, runner_id: runner,
                goal: ticket.title.clone(), ticket_ids: vec![ticket.id],
            }).unwrap();
            let prepare = store.enqueue(owner.id, EnqueueCommand {
                request_id: RequestId::new(), expected_revision: owner.revision,
                kind: CommandKind::PrepareWorkspace, prompt: None,
            }).unwrap();
            store.acknowledge(runner, prepare.id, AckCommand {
                request_id: RequestId::new(), ownership_epoch: prepare.ownership_epoch,
            }).unwrap();
            store.complete(runner, prepare.id, CommandResult {
                request_id: RequestId::new(), ownership_epoch: prepare.ownership_epoch,
                result: CommandOutput::Workspace { workspace: Workspace {
                    path: "/test/worktree".into(), branch: owner.branch.clone(), base_commit: "a".repeat(40),
                }},
            }).unwrap();
            let revision = store.snapshot().unwrap().streams.into_iter().find(|s| s.id == owner.id).unwrap().revision;
            let mut command = store.enqueue(owner.id, EnqueueCommand {
                request_id: RequestId::new(), expected_revision: revision,
                kind: CommandKind::RunAgent, prompt: Some("Existing work".into()),
            }).unwrap();
            let spec = command.agent_spec.as_mut().unwrap();
            spec.role = if role == "merger" { MERGER_ROLE } else { "" }.into();
            spec.profile.provider_id = "test".into();
            spec.profile.model_id = "test".into();
            if role == "continuation" {
                spec.continuation = Some(SessionContinuation {
                    root_command_id: CommandId::new(), previous_command_id: CommandId::new(),
                });
            }
            spec.manual_turn = role == "manual";
            command.workspace_spec.as_mut().unwrap().setup = Some(ProjectSetup {
                repository_source: format!("factory:sync:{}", "a".repeat(40)),
                runner_id: runner, repository_path: String::new(), service_registration: String::new(), harness: None,
            });
            {
                let mut db = store.0.get().unwrap();
                let tx = db.transaction().unwrap();
                if let Some(continuation) = command.agent_spec.as_ref().and_then(|a| a.continuation.as_ref()) {
                    let mut predecessor = command.clone();
                    predecessor.state = CommandState::Succeeded;
                    predecessor.agent_spec.as_mut().unwrap().continuation = None;
                    predecessor.id = continuation.root_command_id;
                    super::super::command_storage::insert(&tx, &predecessor).unwrap();
                    predecessor.id = continuation.previous_command_id;
                    super::super::command_storage::insert(&tx, &predecessor).unwrap();
                }
                super::super::work::save_command(&tx, &command, "pending").unwrap();
                let mut ticket = ticket.clone();
                ticket.status = TicketState::InProgress;
                ticket.execution_command = Some(command.id);
                super::super::scheduler::save_ticket(&tx, &mut ticket).unwrap();
                tx.execute("INSERT INTO scheduler_runs(ticket_id,stream_id,prepare_id,agent_id,prompt)
                    VALUES($1,$2,$3,$3,$4)", params![ticket.id.to_string(), owner.id.to_string(),
                        command.id.to_string(), "Keep my work"]).unwrap();
                save(&tx, project.id, &wire::State {
                    head: Some(if runner_changed { "a" } else { "b" }.repeat(40)),
                    ..Default::default()
                }).unwrap();
                tx.commit().unwrap();
            }
            store.set_scheduler(project.id, SetScheduler {
                request_id: RequestId::new(), expected_revision: Revision(0),
                enabled: true, runner_ids: vec![runner], max_parallel: 1,
            }).unwrap();
            if runner_changed {
                let other = RunnerId::new();
                store.observe_automatic_runner_location(other, true, false, false, false).unwrap();
                store.sync_ack(other, project.id, &"a".repeat(40)).unwrap();
            }
            let ack = || AckCommand { request_id: RequestId::new(), ownership_epoch: command.ownership_epoch };
            if role == "fresh" && runner_changed {
                let mut sync = state(&store.0.get().unwrap(), project.id).unwrap().unwrap();
                sync.blocked.insert(runner.to_string(), "Commit local edits; sync retries".into());
                save_fixture(&store,project.id,&sync);
                assert!(store.acknowledge(runner, command.id, ack()).is_err(),
                    "A pending first turn must not bypass a newly reported checkout failure");
                sync.blocked.clear();
                sync.conflict = vec!["a".repeat(40), "b".repeat(40)];
                save_fixture(&store,project.id,&sync);
                assert!(store.acknowledge(runner, command.id, ack()).is_err(),
                    "A pending first turn must not start after main histories conflict");
                sync.conflict.clear();
                save_fixture(&store,project.id,&sync);
            }
            store.scheduler_tick().unwrap();
            let snapshot = store.snapshot().unwrap();
            let actual = snapshot.commands.iter().find(|c| c.id == command.id).unwrap();
            let ticket = snapshot.tickets.iter().find(|t| t.id == ticket.id).unwrap();
            assert_eq!(actual.state, CommandState::Pending, "{role}, runner changed: {runner_changed}");
            assert_eq!(ticket.execution_command, Some(command.id));
            assert_eq!(ticket.status, TicketState::ImplementationStarting);
            assert!(store.acknowledge(runner, command.id, ack()).is_ok(),
                "An assigned worktree stays pinned when the project base advances: {role}");
            assert_eq!(snapshot.commands.iter().filter(|c|c.stream_id==command.stream_id).count(),
                if role == "continuation" { 4 } else { 2 },
                "Do not silently replace assigned work");
        }
    }
}
