use super::*;
use crate::database::ToValue;

pub(super) fn confirmed_checkout_base(db: &Connection, project: ProjectId) -> Result<String> {
    db.query_row("SELECT s.head FROM project_sync s JOIN active_projects p ON p.id=s.project_id
        WHERE s.project_id=$1 AND p.repository='factory:managed' AND s.head IS NOT NULL
        AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=s.project_id)",
        [project.to_string()], |row| row.get(0)).optional()?
        .ok_or(StoreError::Invalid("Zuerst den bestätigten Factory-Stand in Sync klären."))
}
use factory_protocol::project_sync as wire;
use std::{collections::BTreeMap, fs, path::PathBuf, process::Command};
#[path = "sync_download_cache.rs"]
mod sync_download_cache;

pub(crate) fn state(db: &Connection, id: ProjectId) -> Result<Option<wire::State>> {
    Ok(super::project_sync_storage::query(db,"WHERE p.project_id=$1",[id.to_string()])?.remove(&id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_download_restores_the_exact_candidate_pin_and_preserves_failures() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        checked(repo, &["init", "--bare", "--object-format=sha1"]).unwrap();
        let tree = checked(repo, &["mktree"]).unwrap();
        let base = checked(repo, &["commit-tree", &tree, "-m", "base"]).unwrap();
        let oid = checked(repo, &["commit-tree", &tree, "-p", &base, "-m", "candidate"]).unwrap();
        let reference = format!("refs/factory/commits/{oid}");
        assert!(!git(repo, &["show-ref", "--verify", &reference]).unwrap().0);
        for from in [None, Some(base.as_str())] {
            let (bundle_dir, _, len) = download_bundle(repo, &oid, from).unwrap();
            assert!(len > 0);
            assert_eq!(checked(repo, &["rev-parse", &reference]).unwrap(), oid);
            let bundle = bundle_dir.path().join("base.bundle");
            let bundle = factory_platform::git_path(&bundle).unwrap();
            let heads = checked(repo, &["bundle", "list-heads", bundle.as_ref()]).unwrap();
            assert_eq!(heads, format!("{oid} {reference}"));
            checked(repo, &["bundle", "verify", bundle.as_ref()]).unwrap();
            // A stale pin must not silently export a different candidate either.
            checked(repo, &["update-ref", &reference, &base]).unwrap();
        }
        assert!(download_bundle(repo, &"0".repeat(40), None).is_err());
        assert!(download_bundle(repo, "--all", None).is_err());
        let blob = checked(repo, &["hash-object", "-w", "--stdin"]).unwrap();
        assert!(download_bundle(repo, &blob, None).is_err());
    }

    #[test]
    fn stateless_sync_bundle_supports_receiver_only_and_diverged_delta_bases() {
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
                let seed=source.path().join(format!("{from}.bundle"));
                let seed=factory_platform::git_path(&seed).unwrap();
                checked(repo,&["update-ref","refs/heads/seed",from]).unwrap();
                checked(repo,&["bundle","create",seed.as_ref(),"refs/heads/seed"]).unwrap();
                checked(receiver.path(),&["bundle","unbundle",seed.as_ref()]).unwrap();
            }
            let (directory,_,bytes)=download_bundle(repo,&head,Some(from)).unwrap();
            assert!(bytes>0);
            let path=directory.path().join("base.bundle");
            let path=factory_platform::git_path(&path).unwrap();
            checked(receiver.path(),&["bundle","verify",path.as_ref()]).unwrap();
            checked(receiver.path(),&["bundle","unbundle",path.as_ref()]).unwrap();
            assert_eq!(checked(receiver.path(),&["cat-file","-t",&head]).unwrap(),"commit");
            assert_eq!(checked(repo,&["bundle","list-heads",path.as_ref()]).unwrap(),
                format!("{head} refs/factory/commits/{head}"));
        }
    }

    #[test]
    #[cfg(windows)]
    fn stateless_git_bundle_handles_verbatim_workspace_paths() {
        let root=tempfile::tempdir().unwrap();
        let repo=root.path().canonicalize().unwrap();
        assert!(repo.to_str().unwrap().starts_with(r"\\?\"));
        checked(&repo,&["init","--bare","--object-format=sha1"]).unwrap();
        let tree=checked(&repo,&["mktree"]).unwrap();
        let oid=checked(&repo,&["commit-tree",&tree,"-m","long path candidate"]).unwrap();
        let (directory,_,bytes)=download_bundle(&repo,&oid,None).unwrap();
        assert!(bytes>0);
        let bundle=directory.path().join("base.bundle");
        let bundle=factory_platform::git_path(&bundle).unwrap();
        checked(&repo,&["bundle","verify",bundle.as_ref()]).unwrap();
        assert_eq!(checked(&repo,&["bundle","list-heads",bundle.as_ref()]).unwrap(),
            format!("{oid} refs/factory/commits/{oid}"));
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
            repository: "factory:managed".into(), base_branch: "main".into(), runner_mapping: None,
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
    fn stateless_git_retries_normalization_before_requesting_a_merger_agent() {
        let (directory, root, left, right) = stateless_merge_fixture(true);
        let repo = directory.path();
        assert!(!git(repo, &["merge-tree", "--write-tree", &left, &right]).unwrap().0);
        let original_file = std::fs::read(repo.join("file.txt")).unwrap();
        let original_status = checked(repo, &["status", "--porcelain=v1"]).unwrap();
        let merge = merge_tips(repo, &left, std::slice::from_ref(&right)).unwrap().unwrap();
        assert!(ancestor(repo, &left, &merge).unwrap());
        assert!(ancestor(repo, &right, &merge).unwrap());
        assert_eq!(checked(repo, &["show", &format!("{merge}:file.txt")]).unwrap(), "first\nright\nlast");
        assert_eq!(merge_tips(repo, &left, &[right]).unwrap(), Some(merge));
        assert_eq!(checked(repo, &["rev-parse", "HEAD"]).unwrap(), root);
        assert_eq!(std::fs::read(repo.join("file.txt")).unwrap(), original_file);
        assert_eq!(checked(repo, &["status", "--porcelain=v1"]).unwrap(), original_status);
        assert!(!std::fs::read_dir(repo).unwrap().any(|entry|
            entry.unwrap().file_name().to_string_lossy().starts_with("factory-merge-")));
    }

    #[test]
    fn stateless_git_never_forces_a_winner_for_real_content_conflicts() {
        let (directory, root, left, right) = stateless_merge_fixture(false);
        let repo = directory.path();
        assert_eq!(merge_tips(repo, &left, &[right]).unwrap(), None);
        assert_eq!(checked(repo, &["rev-parse", "HEAD"]).unwrap(), root);
        assert_eq!(std::fs::read(repo.join("file.txt")).unwrap(), b"first\r\nright\r\nlast\r\n");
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
            repository: "factory:managed".into(), base_branch: "main".into(), runner_mapping: None,
        }).unwrap().id;
        let repo = store.sync_repo(project, &root).unwrap();
        let runner = RunnerId::new();
        checked(&repo, &["-c", "protocol.file.allow=always", "fetch", history.path().to_str().unwrap(), &root]).unwrap();
        keep(&repo, &root).unwrap();
        save_fixture(&store, project, &wire::State { head: Some(root.clone()), revision: 1, ..Default::default() });
        let submit = |oid: &str| {
            keep(history.path(), oid).unwrap();
            let bundle = directory.path().join(format!("{oid}.bundle"));
            checked(history.path(), &["bundle", "create", bundle.to_str().unwrap(), &format!("refs/factory/commits/{oid}")]).unwrap();
            store.submit_personal(project, wire::PersonalSubmission { oid: oid.into(), runner:Some(runner),desktop:None }, &bundle).unwrap()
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
            repository: "factory:managed".into(), base_branch: "main".into(), runner_mapping: None,
        }).unwrap();
        let a = RunnerId::new();
        let b = RunnerId::new();
        for runner in [a,b] { store.observe_automatic_runner_location(runner, true, false, false, false).unwrap(); }
        store.sync_projects(a).unwrap();
        let offer = |oid: &str| {
            keep(gitdir.path(), oid).unwrap();
            let path = dir.path().join(format!("{oid}.bundle"));
            checked(gitdir.path(), &["bundle", "create", path.to_str().unwrap(), &format!("refs/factory/commits/{oid}")]).unwrap();
            store.sync_offer(a, project.id, wire::Input { registration: RegistrationId::new(), source: "cache".into(), oid: oid.into(), error: None }, Some(&path))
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
        assert!(store.sync_download(project.id, &root, None).unwrap().2 > 0);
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
        let submission = store.submit_personal(project.id, wire::PersonalSubmission { oid: left.clone(), runner: Some(a),desktop:None },
            &dir.path().join(format!("{left}.bundle"))).unwrap();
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
            repository: "factory:managed".into(), base_branch: "main".into(), runner_mapping: None,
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
                    repository: "factory:managed".into(), base_branch: "main".into(), runner_mapping: None,
                }).unwrap();
                store.update_profile(project.id, UpdateProfile {
                    request_id: RequestId::new(), expected_revision: project.revision,
                    profile: ExecutionProfile { provider_id: "test".into(), model_id: "test".into(), ..Default::default() },
                }).unwrap();
                let ticket = store.save_task(SaveTask {
                    request_id: RequestId::new(), id: None, expected_revision: Revision(0),
                    project_id: project.id, requested_session: None, prompt: "Keep my work".into(), images: vec![],
                }).unwrap();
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
}

pub(super) fn states(db: &Connection) -> Result<BTreeMap<ProjectId, wire::State>> {
    super::project_sync_storage::query(db,"WHERE EXISTS(SELECT 1 FROM active_projects a WHERE a.id=p.project_id)",[])
}

#[derive(Default)]
pub(crate) struct Overview {
    states: BTreeMap<ProjectId, wire::State>,
    confirmed: BTreeMap<(RunnerId, ProjectId), (String, u64)>,
}

impl Overview {
    pub(crate) fn header_projects(&self) -> BTreeMap<ProjectId, wire::HeaderProject> {
        self.states.iter().map(|(&id, state)| (id, wire::HeaderProject {
            head: state.head.clone(),
            conflicted: !state.conflict.is_empty(),
            integration: state.integration.clone(),
        })).collect()
    }

    pub(super) fn load(db: &Connection, states: BTreeMap<ProjectId, wire::State>, now: u64) -> Result<Self> {
        Self::load_receipts(db, states, now, None)
    }

    fn load_receipts(db: &Connection, states: BTreeMap<ProjectId, wire::State>, _now: u64, project: Option<ProjectId>) -> Result<Self> {
        let filter = if project.is_some() { " AND r.project_id=$2" } else { "" };
        // A receipt belongs to a registration and immutable head, not a timer.
        // The registry fences it by registered_unix_ms; registration deletes
        // old receipts before admitting that Runner again.
        let mut args = vec![1u64.to_value()];
        if let Some(project) = project { args.push(project.to_string().to_value()); }
        let mut stmt = db.prepare(&format!("SELECT r.project_id,r.runner_id,r.oid,r.seen_ms FROM project_sync_ready r
            JOIN active_projects p ON p.id=r.project_id WHERE r.seen_ms>=$1{filter}"))?;
        let rows = stmt.query_map(args, |r| Ok((
            r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, u64>(3)?,
        )))?;
        let confirmed = rows.map(|row| {
            let (project, runner, oid, seen) = row?;
            Ok(((runner.parse().map_err(|_| StoreError::Internal)?,
                project.parse().map_err(|_| StoreError::Internal)?), (oid, seen)))
        }).collect::<Result<_>>()?;
        Ok(Self { states, confirmed })
    }

    pub(crate) fn status(&self, runner: RunnerId, registered: u64, active: impl Fn(ProjectId, &str) -> bool) -> wire::RunnerStatus {
        let mut status = wire::RunnerStatus { projects: self.states.len(), ..Default::default() };
        let key = runner.to_string();
        for (&project, state) in &self.states {
            let blocked = !state.conflict.is_empty() || state.blocked.contains_key(&key) || state.repairs.contains_key(&key);
            if !blocked && self.confirmed.get(&(runner, project)).is_some_and(|(oid, seen)|
                *seen >= registered && state.head.as_ref() == Some(oid))
            {
                continue;
            }
            status.behind += 1;
            status.blocked += usize::from(blocked);
            status.syncing |= !blocked && state.head.as_deref().is_some_and(|head| active(project, head));
        }
        status
    }

    pub(crate) fn projects(&self, runner: RunnerId, registered: u64,
        active: impl Fn(ProjectId, &str) -> bool,
    ) -> BTreeMap<ProjectId, wire::ProjectStatus> {
        self.states.iter().map(|(&id, state)| {
            let receipt = self.confirmed.get(&(runner, id));
            let key = runner.to_string();
            let repair_pending = state.repairs.contains_key(&key);
            (id, wire::ProjectStatus {
                applied: receipt.map(|(oid, _)| oid.clone()),
                confirmed: !repair_pending && state.conflict.is_empty() && !state.blocked.contains_key(&key)
                    && receipt.is_some_and(|(oid, seen)| *seen >= registered && state.head.as_ref() == Some(oid)),
                syncing: state.head.as_deref().is_some_and(|head| active(id, head)),
                repair_pending,
            })
        }).collect()
    }
}

const READY_SQL: &str = "SELECT r.runner_id FROM project_sync_ready r
        JOIN (SELECT runner_id,seen_ms FROM live_automatic_runners
            UNION ALL SELECT runner_id,seen_ms FROM factory_merger_workers WHERE runner_id=$4) a ON a.runner_id=r.runner_id
         WHERE r.project_id=$1 AND r.oid=$2 AND r.seen_ms>0 AND a.seen_ms>=$3
         AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=r.project_id)
         AND NOT EXISTS(SELECT 1 FROM project_sync_runner_state s
             WHERE s.project_id=r.project_id AND s.runner_key=r.runner_id
                 AND (s.blocked_reason IS NOT NULL OR s.repair_request IS NOT NULL))
         AND ($4::text IS NULL OR r.runner_id=$4) ORDER BY r.runner_id NULLS FIRST";

pub(super) fn ready(db: &Connection, id: ProjectId, runner: Option<RunnerId>, oid: &str) -> Result<Vec<RunnerId>> {
    let mut stmt = db.prepare(READY_SQL)?;
    let rows = stmt.query_map(params![id.to_string(), oid, super::super::unix_ms().saturating_sub(30_000), runner.map(|r|r.to_string())], |r| r.get::<_, String>(0))?;
    let runners: Vec<RunnerId> = rows.map(|r| r?.parse().map_err(|_| StoreError::Internal)).collect::<Result<_>>()?;
    Ok(runners)
}

fn save(db: &Transaction<'_>, id: ProjectId, s: &wire::State) -> Result<()> {
    super::project_sync_storage::save(db,id,s)?;
    db.wake_sync_on_commit();
    Ok(())
}

pub(super) fn git(repo: &Path, args: &[&str]) -> Result<(bool, String)> {
    git_env(repo, args, &[])
}

#[cfg(test)]
pub(super) fn commit_distance(repo: &Path, copy: &str, head: &str) -> Option<wire::CommitDistance> {
    commit_distance_result(repo, copy, head).ok()
}

pub(super) fn commit_distance_result(repo: &Path, copy: &str, head: &str) -> std::result::Result<wire::CommitDistance, String> {
    if !valid_git_oid(copy) || !valid_git_oid(head) || copy.len() != head.len()
        { return Err("Git-Abstand: ungültige Commit-ID".into()); }
    if !repo.join("HEAD").is_file() { return Err("Git-Abstand: Factory-Repository fehlt".into()); }
    if repo.join("shallow").exists() { return Err("Git-Abstand: Repository enthält nur einen Teil der Historie".into()); }
    let text = super::read_observations::git_output_result(repo, &["--no-replace-objects", "rev-list", "--left-right", "--count",
        &format!("{copy}...{head}"), "--"])?;
    let invalid = || "Git-Abstand: ungültige rev-list-Ausgabe".to_owned();
    let (ahead, behind) = text.trim().split_once('\t').ok_or_else(invalid)?;
    Ok(wire::CommitDistance { ahead: ahead.parse().map_err(|_|invalid())?,
        behind: behind.parse().map_err(|_|invalid())? })
}

pub(super) fn git_command(repo: &Path) -> Command {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os().filter(|(k,_)| k.to_string_lossy().starts_with("GIT_")) {
        command.env_remove(key);
    }
    // Rust filesystem paths can be verbatim Win32 paths; Git's MSYS parser
    // needs ordinary drive/UNC syntax, also for the working directory.
    let directory=factory_platform::git_path(repo)
        .map(|path|PathBuf::from(path.as_ref())).unwrap_or_else(|_|repo.to_path_buf());
    command.current_dir(directory);
    #[cfg(windows)]
    command.args(["-c","core.longpaths=true"]);
    command.env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", if cfg!(windows) { "NUL" } else { "/dev/null" });
    command
}

fn git_env(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<(bool, String)> {
    let output=git_output(repo,args,env)?;
    Ok((output.status.success(), String::from_utf8_lossy(&output.stdout).trim().into()))
}

fn git_output(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<std::process::Output> {
    let started=crate::unix_ms();
    let flags=["-c", "core.hooksPath=/dev/null", "-c", "gc.auto=0", "-c", "transfer.fsckObjects=true"];
    let output = git_command(repo)
        .env("GIT_AUTHOR_NAME", "YoloForge").env("GIT_AUTHOR_EMAIL", "factory@yoloforge.invalid")
        .env("GIT_COMMITTER_NAME", "YoloForge").env("GIT_COMMITTER_EMAIL", "factory@yoloforge.invalid")
        .envs(env.iter().copied())
        .args(flags).args(args).output();
    super::git_journal::record(repo,&flags.into_iter().chain(args.iter().copied()).collect::<Vec<_>>(),started,&output);
    output.map_err(|_| StoreError::Internal)
}

// Both a real conflict and invalid merge-tree arguments can return exit 1.
// Conflicts/non-ancestry are normal results; diagnostics on stderr indicate a
// failed invocation and must not be relabeled as an agent-resolvable conflict.
// Never turn a broken Git invocation into an invitation to start a model.
fn merge_succeeded(output: &std::process::Output) -> Result<bool> {
    match output.status.code() {
        Some(0)=>Ok(true),
        Some(1) if output.stderr.is_empty()=>Ok(false),
        _=>Err(StoreError::Invalid("Git-Merge konnte nicht ausgeführt werden; Git-Protokoll prüfen")),
    }
}

pub(super) fn checked(repo: &Path, args: &[&str]) -> Result<String> {
    let (ok, out) = git(repo, args)?;
    if ok { Ok(out) } else { Err(StoreError::Invalid("Git-Projektstand konnte nicht synchronisiert werden")) }
}

pub(super) fn keep(repo: &Path, oid: &str) -> Result<()> {
    if !valid_git_oid(oid) || checked(repo, &["cat-file", "-t", oid])? != "commit" {
        return Err(StoreError::Invalid("Ungültiger Basiscommit"));
    }
    checked(repo, &["update-ref", &format!("refs/factory/commits/{oid}"), oid])?;
    Ok(())
}

fn download_bundle(repo: &Path, oid: &str, from: Option<&str>) -> Result<(std::sync::Arc<tempfile::TempDir>, fs::File, u64)> {
    let from=from.filter(|from|*from!=oid && valid_git_oid(from) && from.len()==oid.len());
    sync_download_cache::get(repo,oid,from,||build_download_bundle(repo,oid,from))
}

fn build_download_bundle(repo: &Path, oid: &str, from: Option<&str>) -> Result<(tempfile::TempDir, fs::File, u64)> {
    // The caller has already authorized this exact OID. Rebuild its retention
    // ref from the commit object: missing/stale refs must not turn a valid
    // candidate download into HTTP 400 or silently export a different commit.
    keep(repo, oid)?;
    let dir = tempfile::tempdir().map_err(|_| StoreError::Internal)?;
    let bundle = dir.path().join("base.bundle");
    let git_bundle=factory_platform::git_path(&bundle).map_err(|_|StoreError::Internal)?;
    let reference = format!("refs/factory/commits/{oid}");
    let mut args = vec!["-c","pack.threads=1","-c","pack.windowMemory=32m",
        "bundle", "create", git_bundle.as_ref(), &reference];
    let exclude;
    if let Some(from) = from.filter(|from| *from != oid && valid_git_oid(from)) {
        // Receiver-only commits are normal. Diverged bases can still exclude
        // their reachable objects, but a descendant would exclude the entire
        // requested head and Git refuses to create that empty bundle.
        let available=git_output(repo,&["rev-parse","--verify","--quiet",&format!("{from}^{{commit}}")],&[])?;
        let available=match available.status.code() {
            Some(0)=>true,
            Some(1) if available.stderr.is_empty()=>false,
            _=>return Err(StoreError::Invalid("Git-Basiscommit konnte nicht geprüft werden")),
        };
        if available && !ancestor(repo, oid, from)? {
            exclude = format!("^{from}");
            args.push(&exclude);
        }
    }
    checked(repo, &args)?;
    let file = fs::File::open(bundle).map_err(|_| StoreError::Internal)?;
    let len = file.metadata().map_err(|_| StoreError::Internal)?.len();
    Ok((dir, file, len))
}

pub(super) fn ancestor(repo: &Path, left: &str, right: &str) -> Result<bool> {
    if left==right {return Ok(true);}
    merge_succeeded(&git_output(repo,&["merge-base","--is-ancestor",left,right],&[])?)
}

fn evaluate(_repo: &Path, s: &mut wire::State, _now: u64) -> Result<()> {
    let mut tips = s.observed.iter().filter(|(key, tip)| s.replace.get(*key) != Some(*tip))
        .map(|(_, oid)| oid.clone()).collect::<Vec<_>>();
    if let Some(head) = &s.head { tips.push(head.clone()); }
    tips.sort();
    tips.dedup();
    if tips.len() == 1 {
        s.head = tips.first().cloned();
    }
    s.conflict = if tips.len() > 1 { tips } else { Vec::new() };
    Ok(())
}

pub(super) fn merge_tips(repo: &Path, base: &str, tips: &[String]) -> Result<Option<String>> {
    let mut merged = base.to_owned();
    for tip in tips {
        if ancestor(repo, tip, &merged)? { continue; }
        if ancestor(repo, &merged, tip)? {
            merged = tip.clone();
            continue;
        }
        let output = git_output(repo, &["merge-tree", "--write-tree", &merged, tip], &[])?;
        let clean=merge_succeeded(&output)?;
        let text=String::from_utf8_lossy(&output.stdout);
        let tree = text.lines().next().unwrap_or_default();
        if !valid_git_oid(tree) {return Err(StoreError::Invalid("Git-Merge hat keinen gültigen Ergebnisbaum geliefert"));}
        if clean {
            merged = merge_commit(repo, tree, &merged, tip)?;
        } else if let Some(commit) = retry_merge(repo, &merged, tip)? {
            merged = commit;
        } else {
            return Ok(None);
        }
    }
    Ok(Some(merged))
}

fn merge_commit(repo: &Path, tree: &str, left: &str, right: &str) -> Result<String> {
    // Reproducible commits also make retries after a stale DB claim harmless.
    let timestamp = [left, right].into_iter().map(|parent| {
        checked(repo, &["show", "-s", "--format=%ct", parent])?
            .parse::<i64>().map_err(|_| StoreError::Internal)
    }).collect::<Result<Vec<_>>>()?.into_iter().max().unwrap_or(0).saturating_add(1);
    let date = format!("@{timestamp} +0000");
    let (ok, commit) = git_env(repo, &["commit-tree", tree, "-p", left, "-p", right,
        "-m", "Merge Factory project bases"], &[("GIT_AUTHOR_DATE", &date), ("GIT_COMMITTER_DATE", &date)])?;
    if !ok || !valid_git_oid(&commit) { return Err(StoreError::Internal); }
    Ok(commit)
}

fn retry_merge(repo: &Path, left: &str, right: &str) -> Result<Option<String>> {
    // Git merge supports strategy options on older supported hosts where
    // merge-tree does not. Each attempt owns an isolated disposable checkout;
    // no user's worktree, branch, index or unresolved files are ever reset.
    // Never use ours/theirs, ignore whitespace, or discard a parent's changes.
    for algorithm in ["histogram", "patience", "minimal"] {
        let attempt = tempfile::Builder::new().prefix("factory-merge-").tempdir_in(repo)
            .map_err(|_| StoreError::Internal)?;
        let workspace = attempt.path().join("checkout");
        let source = repo.canonicalize().map_err(|_| StoreError::Internal)?;
        let source = factory_platform::git_path(&source).map_err(|_| StoreError::Internal)?;
        let target = factory_platform::git_path(&workspace).map_err(|_| StoreError::Internal)?;
        checked(repo, &["clone", "--shared", "--no-checkout", "--no-hardlinks", "--", &source, &target])?;
        checked(&workspace, &["checkout", "--detach", left, "--"])?;
        let option = format!("diff-algorithm={algorithm}");
        let output = git_output(&workspace, &["merge", "--no-commit", "--no-ff", "--no-edit",
            "-s", "ort", "-Xrenormalize", "-X", &option, "--", right], &[])?;
        if !merge_succeeded(&output)? {
            if checked(&workspace,&["ls-files","--unmerged"])?.is_empty() {
                return Err(StoreError::Invalid("Git-Merge fehlgeschlagen, ohne einen Inhaltskonflikt zu hinterlassen"));
            }
            continue;
        }
        let tree = checked(&workspace, &["write-tree"])?;
        let commit = merge_commit(&workspace, &tree, left, right)?;
        // Import objects only. main still advances solely after validation.
        checked(repo, &["-c", "protocol.file.allow=always", "fetch", "--no-tags",
            "--no-write-fetch-head", "--", &target, &commit])?;
        return Ok(Some(commit));
    }
    Ok(None)
}

fn project(db: &Connection, id: ProjectId) -> Result<Project> {
    super::relational::load_project(db,id)
}

fn mark_managed(db: &Transaction<'_>, mut project: Project, state: &wire::State) -> Result<()> {
    if project.repository == "factory:managed" || state.head.is_none() || !state.conflict.is_empty() {
        return Ok(());
    }
    // Keep old locations and setup data intact for already issued commands.
    if super::work::absolute_runner_path(&project.repository) {
        if let Some(setup) = &project.setup {
            project.mirrors.entry(setup.runner_id).or_insert_with(|| ProjectMirror { path: project.repository.clone() });
        }
    }
    project.repository = "factory:managed".into();
    project.revision.0 = project.revision.0.checked_add(1).ok_or(StoreError::Internal)?;
    super::relational::save_project(db, &project)?;
    event(db, "project.updated", project.id.to_string(), &project)
}

fn sources(p: &Project, runner: RunnerId, state: wire::State) -> wire::Project {
    let authoritative = state.head.is_some() && state.conflict.is_empty();
    let mut local = Vec::new();
    if let Some(binding) = p.runner_bindings.get(&runner).filter(|b| super::work::absolute_runner_path(&b.repository_path)) {
        local.push(binding.repository_path.clone());
    }
    if let Some(mirror) = p.mirrors.get(&runner) { local.push(mirror.path.clone()); }
    if super::work::absolute_runner_path(&p.repository) && p.setup.as_ref().is_some_and(|s| s.runner_id == runner) {
        local.push(p.repository.clone());
    }
    local.sort();
    local.dedup();
    let personal = if authoritative { std::mem::take(&mut local) } else { Vec::new() };
    wire::Project {
        id: p.id, branch: p.base_branch.clone(), local,
        legacy: p.setup.as_ref().filter(|s| !authoritative && s.runner_id == runner).map(|s| s.repository_source.clone()),
        external: (!authoritative && valid_external(&p.repository)).then(|| p.repository.clone()),
        initialize: !authoritative && p.repository == "factory:managed" && p.setup.is_none()
            && p.runner_bindings.is_empty() && p.mirrors.is_empty(),
        authoritative, personal,
        state,
    }
}

fn missing_bootstrap_evidence(project: &Project, observed: &BTreeMap<String, String>) -> bool {
    if valid_external(&project.repository) && !observed.contains_key("external") {
        return true;
    }
    let setup_runner = project.setup.as_ref().map(|setup| setup.runner_id);
    if super::work::absolute_runner_path(&project.repository) && setup_runner.is_none() {
        return true;
    }
    project.runner_bindings.keys().copied().chain(project.mirrors.keys().copied())
        .chain(setup_runner).any(|runner| {
            let spec = sources(project, runner, wire::State::default());
            spec.local.iter().any(|path| !observed.contains_key(&format!(
                "{runner}/local/{:x}", Sha256::digest(path.as_bytes()))))
                || (spec.legacy.is_some() && spec.local.is_empty()
                    && !observed.contains_key(&format!("{runner}/legacy")))
        })
}

fn evaluate_bootstrap(repo: &Path, project: &Project, state: &mut wire::State, now: u64) -> Result<()> {
    let defer = state.head.is_none() && missing_bootstrap_evidence(project, &state.observed);
    evaluate(repo, state, now)?;
    if defer { state.head = None; }
    Ok(())
}

fn valid_external(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("ssh://") || url.starts_with("git@")
}

impl Store {
    pub(super) fn verify_git_root(&self, root: &Path) -> anyhow::Result<()> {
        let db = self.0.read().map_err(|_| anyhow::anyhow!("Cannot verify Factory Git storage"))?;
        // A cutover is explicit startup maintenance, not a scheduler query.
        // Read a bounded page and also check the complete object graph in each copied store.
        let mut cursor = String::new();
        loop {
            let projects = db.prepare("SELECT project_id,head FROM project_sync WHERE project_id>$1 ORDER BY project_id LIMIT 32")?
                .query_map([&cursor], |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)))?
                .collect::<pg::Result<Vec<_>>>()?;
            if projects.is_empty() { break; }
            for (project, head) in projects {
                let repo = root.join(&project);
                let mut oid_cursor = String::new();
                let mut first = true;
                loop {
                    let oids = db.prepare("SELECT oid FROM (
                        SELECT head AS oid FROM project_sync WHERE project_id=$1 AND head>$2
                        UNION SELECT observed_oid FROM project_sync_sources WHERE project_id=$1 AND observed_oid>$2
                        UNION SELECT replaced_oid FROM project_sync_sources WHERE project_id=$1 AND replaced_oid>$2
                        UNION SELECT oid FROM project_sync_conflicts WHERE project_id=$1 AND oid>$2
                        UNION SELECT oid FROM project_integrations WHERE project_id=$1 AND oid>$2
                        UNION SELECT resolution_oid FROM project_integrations WHERE project_id=$1 AND resolution_oid>$2
                        UNION SELECT result_oid FROM project_integrations WHERE project_id=$1 AND result_oid>$2
                    ) commits ORDER BY oid LIMIT 128")?.query_map(params![project,oid_cursor], |r| r.get::<_, String>(0))?
                        .collect::<pg::Result<Vec<_>>>()?;
                    if oids.is_empty() { break; }
                    if first {
                        first = false;
                        anyhow::ensure!(git(&repo, &["rev-parse", "--is-bare-repository"]).ok() == Some((true,"true".into())),
                            "Cannot switch Factory Git storage: copy the bare repository to {}", repo.display());
                    }
                    for oid in oids {
                        let pin = format!("refs/factory/commits/{oid}");
                        anyhow::ensure!(valid_git_oid(&oid) && git(&repo, &["rev-parse", "--verify", &pin]).ok() == Some((true, oid.clone())),
                            "Cannot switch Factory Git storage: {} lacks retained commit {oid}", repo.display());
                        oid_cursor = oid;
                    }
                }
                if head.is_some() || !first {
                    anyhow::ensure!(git(&repo, &["fsck", "--full", "--no-dangling"]).is_ok_and(|(ok, _)| ok),
                        "Cannot switch Factory Git storage: copy and verify {}", repo.display());
                }
                cursor = project;
            }
        }
        Ok(())
    }

    pub(crate) fn repair_sync(&self, id: ProjectId, input: wire::Repair) -> Result<wire::State> {
        if input.runners.len() > 128 {
            return Err(StoreError::Invalid("Zu viele Runner für einen Sync-Auftrag"));
        }
        let result = self.mutate(input.request_id, &format!("project.sync.repair/{id}"), &input, |db| {
            let config = project(db, id)?;
            let mut s = state(db, id)?.ok_or(StoreError::NotFound)?;
            // Live queue/target activity is read metadata, not part of a repair
            // receipt. Never duplicate it into historical request storage.
            s.integration=Default::default();
            s.local_targets=Default::default();
            if s.revision != input.revision { return Err(StoreError::WorkConflict); }
            let head = if s.head.is_none() && s.conflict.is_empty() && input.selected.is_some() {
                input.selected.clone().filter(|oid| s.observed.values().any(|tip| tip == oid))
            } else if s.conflict.is_empty() {
                if input.selected.is_some() { return Err(StoreError::WorkConflict); }
                s.head.clone()
            } else {
                Some(input.selected.clone().filter(|oid| s.conflict.contains(oid))
                    .ok_or(StoreError::Invalid("In Sync ausdrücklich eine gespeicherte Projektquelle auswählen"))?)
            }
                .ok_or(StoreError::Invalid("Noch kein gespeicherter Projektstand vorhanden"))?;
            let repo = self.sync_repo(id, &head)?;
            keep(&repo, &head)?;
            for (source, tip) in &s.observed {
                if tip != &head { s.replace.insert(source.clone(), tip.clone()); }
            }
            s.head = Some(head);
            s.conflict.clear();
            for runner in &input.runners {
                let key = runner.to_string();
                // This job supersedes the earlier checkout attempt. Keep the queue
                // as the readiness blocker and surface any newly reported failure.
                s.blocked.remove(&key);
                s.repairs.insert(key.clone(), input.request_id);
                db.execute("DELETE FROM project_sync_ready WHERE project_id=$1 AND runner_id=$2",
                    params![id.to_string(), key])?;
            }
            s.revision=s.revision.checked_add(1).ok_or(StoreError::Internal)?;
            save(db, id, &s)?;
            mark_managed(db, config, &s)?;
            append_event(db, "project.sync", &id.to_string(), &s.revision)?;
            Ok(s)
        });
        if result.is_ok() { self.wake_scheduler(); }
        result
    }

    pub(crate) fn complete_sync_repair(&self, runner: RunnerId, id: ProjectId, input: wire::RepairReceipt) -> Result<()> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        project(&db, id)?;
        let mut s = state(&db, id)?.ok_or(StoreError::NotFound)?;
        if s.head.as_deref() != Some(&input.oid) || !s.conflict.is_empty() { return Err(StoreError::WorkConflict); }
        if !s.repairs.contains_key(&runner.to_string()) {
            // A replay of an old successful receipt must not refresh readiness
            // or clear a failure reported after that job finished.
            return Ok(());
        }
        if let Some(request) = s.repairs.get(&runner.to_string()) {
            if *request != input.request_id { return Err(StoreError::WorkConflict); }
            s.repairs.remove(&runner.to_string());
            s.blocked.remove(&runner.to_string());
            s.revision=s.revision.checked_add(1).ok_or(StoreError::Internal)?;
            save(&db, id, &s)?;
            append_event(&db, "project.sync", &id.to_string(), &s.revision)?;
        }
        db.execute("INSERT INTO project_sync_ready VALUES($1,$2,$3,$4) ON CONFLICT(project_id,runner_id) DO UPDATE SET oid=excluded.oid,seen_ms=excluded.seen_ms",
            params![id.to_string(), runner.to_string(), input.oid, super::super::unix_ms()])?;
        db.commit()?;
        self.wake_scheduler();
        Ok(())
    }
    pub(crate) fn project_sync_overview(&self) -> Result<Overview> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        Overview::load(&db, states(&db)?, super::super::unix_ms())
    }
    pub(crate) fn project_sync_status(&self, project: ProjectId) -> Result<(Option<wire::State>, Overview, bool)> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let state = state(&tx, project)?;
        let overview = Overview::load_receipts(&tx, state.clone().map(|state| (project, state)).into_iter().collect(), crate::unix_ms(), Some(project))?;
        let requires_input = super::project_sync_storage::requires_input(&tx, project)?;
        tx.commit()?;
        Ok((state, overview, requires_input))
    }
    pub(super) fn sync_repo(&self, id: ProjectId, oid: &str) -> Result<PathBuf> {
        let repo = self.2.join(id.to_string());
        fs::create_dir_all(&repo).map_err(|_| StoreError::Internal)?;
        if !repo.join("HEAD").is_file() {
            checked(&repo, &["init", "--bare", if oid.len() == 64 { "--object-format=sha256" } else { "--object-format=sha1" }])?;
        }
        Ok(repo)
    }

    pub(crate) fn sync_comparison<'a>(&self, id: ProjectId, head: &str,
        commits: impl IntoIterator<Item = &'a str>) -> wire::CommitComparison {
        let commits = commits.into_iter().filter(|oid| *oid != head)
            .collect::<std::collections::BTreeSet<_>>();
        let observations = commits.iter().map(|oid|
            ((*oid).to_owned(),self.distance_observation(id,head,oid))).collect();
        let errors = commits.iter().filter_map(|oid|
            self.distance_error(id,head,oid).map(|error|((*oid).to_owned(),error))).collect();
        let distances = commits.into_iter()
            .filter_map(|oid| self.observed_distance(id, head, oid).map(|distance| (oid.to_owned(), distance)))
            .collect();
        wire::CommitComparison { head: head.into(), distances, observations, errors }
    }

    pub(crate) fn sync_projects(&self, runner: RunnerId) -> Result<Vec<wire::Project>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let projects=super::relational::query_projects(&db,"WHERE NOT p.deleted AND (
            EXISTS(SELECT 1 FROM project_setups s WHERE s.project_id=p.id AND s.runner_id=$1)
            OR p.repository='factory:managed' OR p.repository LIKE 'https://%'
             OR p.repository LIKE 'ssh://%' OR p.repository LIKE 'git@%'
             OR EXISTS(SELECT 1 FROM project_runner_bindings b WHERE b.project_id=p.id AND b.runner_id=$1)
             OR EXISTS(SELECT 1 FROM project_mirrors m WHERE m.project_id=p.id AND m.runner_id=$1)) ORDER BY p.rowid",
             [runner.to_string()])?;
        let mut current_states=super::project_sync_storage::query(&db,"WHERE p.project_id=ANY($1::text[])",
            [projects.iter().map(|project|project.id.to_string()).collect::<Vec<_>>()])?;
        let mut result = Vec::new();
        for p in projects {
            let s = current_states.remove(&p.id).unwrap_or_default();
            let mut spec = sources(&p, runner, s);
            if spec.initialize {
                let preparing: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
                    JOIN command_workspaces w ON w.command_id=c.id
                    WHERE s.project_id=$1 AND c.state IN ('pending','accepted')
                    AND w.setup_source='factory:managed')",
                    [p.id.to_string()], |r| r.get(0))?;
                spec.initialize = !preparing;
            }
            result.push(spec);
        }
        Ok(result)
    }

    /// Automatic bootstrap/recovery, never called by runner polling. Compute
    /// against a read snapshot, then recheck both inputs in a short transaction.
    pub fn refresh_project_sync_step(&self, id: ProjectId) -> Result<()> {
        let input = {
            let db=self.0.read().map_err(|_|StoreError::Internal)?;
            let projects=super::relational::query_projects(&db,"WHERE NOT p.deleted
                AND p.id=$1 AND (
                    EXISTS(SELECT 1 FROM project_setups s WHERE s.project_id=p.id)
                    OR p.repository='factory:managed' OR p.repository LIKE 'https://%'
                    OR p.repository LIKE 'ssh://%' OR p.repository LIKE 'git@%')
                ORDER BY p.id",[id.to_string()])?;
            projects.into_iter().map(|p|Ok((state(&db,p.id)?,p))).collect::<Result<Vec<_>>>()?
        };
        for (before,p) in input {
            let mut next=before.clone().unwrap_or_default();
            if !next.conflict.is_empty() || next.head.is_none() && next.bootstrap_ms!=0 {
                evaluate_bootstrap(&self.2.join(p.id.to_string()),&p,&mut next,crate::unix_ms())?;
            }
            let managed = next.head.as_deref().filter(|_|next.conflict.is_empty() && p.repository!="factory:managed")
                .is_some_and(|head|super::read_observations::git_output(&self.2.join(p.id.to_string()),
                    &["cat-file","-e",&format!("{head}^{{commit}}")]).is_some());
            if before.as_ref()==Some(&next) && !managed {continue;}
            let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
            let db=connection.transaction()?;
            if project(&db,p.id)?.revision!=p.revision || state(&db,p.id)?!=before {
                // The committed intervening event has queued another pass.
                continue;
            }
            if before.as_ref()!=Some(&next) {
                next.revision=next.revision.checked_add(1).ok_or(StoreError::Internal)?;
                save(&db,p.id,&next)?;
                append_event(&db,"project.sync",&p.id.to_string(),&next.revision)?;
            }
            if managed {mark_managed(&db,p,&next)?;}
            db.commit()?;
        }
        Ok(())
    }

    pub(crate) fn sync_offer(&self, runner: RunnerId, id: ProjectId, input: wire::Input, bundle: Option<&Path>) -> Result<wire::State> {
        let source_key = |spec: &wire::Project| -> Result<String> {
            if spec.authoritative {
                return Err(StoreError::Invalid("Bestätigter Factory-Stand: Änderungen müssen zur Projektintegration eingereicht werden"));
            }
            if input.source == "external" && spec.external.is_some() {
                Ok("external".into())
            } else if input.source == "cache" || (input.source == "legacy" && spec.legacy.is_some()) {
                Ok(format!("{runner}/{}", input.source))
            } else if let Some(index) = input.source.strip_prefix("local-").and_then(|n| n.parse::<usize>().ok()) {
                let path = spec.local.get(index).ok_or(StoreError::NotFound)?;
                Ok(format!("{runner}/local/{:x}", Sha256::digest(path.as_bytes())))
            } else {
                Err(StoreError::Invalid("Unbekannte Git-Quelle"))
            }
        };
        if !valid_git_oid(&input.oid) {
            return Err(StoreError::Invalid("Ungültiges Git-Bundle"));
        }
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let p = project(&db, id)?;
        let s = state(&db, id)?.unwrap_or_default();
        let key = source_key(&sources(&p, runner, s.clone()))?;
        let previous = s.observed.get(&key).cloned();
        let repo = self.sync_repo(id, &input.oid)?;
        drop(db);
        if !git(&repo, &["cat-file", "-e", &format!("{}^{{commit}}", input.oid)])?.0 {
            let path = bundle.ok_or(StoreError::Invalid("Git-Bundle fehlt"))?;
            let path = factory_platform::git_path(path).map_err(|_|StoreError::Internal)?;
            let advertised = checked(&repo, &["bundle", "list-heads", path.as_ref()])?;
            if advertised.lines().count() != 1 || advertised.split_once(' ').map(|(oid,_)| oid) != Some(&input.oid) {
                return Err(StoreError::Invalid("Bundle enthält nicht genau den gemeldeten Basiscommit"));
            }
            checked(&repo, &["bundle", "unbundle", path.as_ref()])?;
        }
        keep(&repo, &input.oid)?;
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let current = project(&db, id)?;
        let mut s = state(&db, id)?.unwrap_or_default();
        if p.repository != current.repository || p.base_branch != current.base_branch
            || source_key(&sources(&current, runner, s.clone()))? != key {
            return Err(StoreError::WorkConflict);
        }
        let changed = s.observed.get(&key) != Some(&input.oid);
        if changed {
            if s.observed.get(&key) != previous.as_ref() { return Err(StoreError::WorkConflict); }
            // Keep the losing tip suppressed until that source reports a different value.
            s.replace.remove(&key);
            s.observed.insert(key, input.oid);
            let now = super::super::unix_ms();
            if s.bootstrap_ms == 0 { s.bootstrap_ms = now; }
            evaluate_bootstrap(&repo, &current, &mut s, now)?;
            s.revision=s.revision.checked_add(1).ok_or(StoreError::Internal)?;
            save(&db, id, &s)?;
            append_event(&db, "project.sync", &id.to_string(), &s.revision)?;
        }
        db.commit()?;
        drop(connection);
        if changed { self.wake_scheduler(); }
        Ok(s)
    }

    pub(crate) fn sync_download(&self, id: ProjectId, oid: &str, from: Option<&str>) -> Result<(std::sync::Arc<tempfile::TempDir>, fs::File, u64)> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        project(&db, id)?;
        let s = state(&db, id)?.ok_or(StoreError::NotFound)?;
        // Conflict tips must be retrievable too: otherwise the prescribed
        // manual merge cannot be performed on a runner that lacks those commits.
        if !valid_git_oid(oid) || s.head.as_deref() != Some(oid) && !s.conflict.iter().any(|tip| tip == oid)
            && !db.query_row("SELECT EXISTS(SELECT 1 FROM project_integrations WHERE project_id=$1 AND (oid=$2 OR base_oid=$2 OR resolution_oid=$2))",
                params![id.to_string(),oid], |r| r.get::<_, bool>(0))? {
            return Err(StoreError::WorkConflict);
        }
        drop(db);
        let repo = self.sync_repo(id, oid)?;
        download_bundle(&repo, oid, from)
    }

    #[cfg(test)]
    pub(crate) fn sync_ack(&self, runner: RunnerId, id: ProjectId, oid: &str) -> Result<()> {
        self.sync_report(runner, id, oid, None)
    }

    pub(crate) fn sync_report(&self, runner: RunnerId, id: ProjectId, oid: &str, error: Option<&str>) -> Result<()> {
        if error.is_some_and(|text| text.is_empty() || text.len() > 16_384) {
            return Err(StoreError::Invalid("Ungültiger Projekt-Sync-Blocker"));
        }
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        project(&db, id)?;
        let mut s = state(&db, id)?.ok_or(StoreError::NotFound)?;
        if s.head.as_deref().unwrap_or_default() != oid { return Err(StoreError::WorkConflict); }
        if error.is_none() && !s.conflict.is_empty() { return Err(StoreError::WorkConflict); }
        let before = s.blocked.clone();
        match error {
            Some(error) => { s.blocked.insert(runner.to_string(), error.into()); }
            None => { s.blocked.remove(&runner.to_string()); }
        }
        if s.blocked != before {
            s.revision=s.revision.checked_add(1).ok_or(StoreError::Internal)?;
            save(&db, id, &s)?;
            append_event(&db, "project.sync", &id.to_string(), &s.revision)?;
        }
        if error.is_some() {
            db.execute("DELETE FROM project_sync_ready WHERE project_id=$1 AND runner_id=$2",
                params![id.to_string(), runner.to_string()])?;
            db.commit()?;
            return Ok(());
        }
        if !valid_git_oid(oid) { return Err(StoreError::WorkConflict); }
        let now = super::super::unix_ms();
        let was_ready: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_sync_ready
             WHERE project_id=$1 AND runner_id=$2 AND oid=$3 AND seen_ms>=$4)",
            params![id.to_string(), runner.to_string(), oid, now.saturating_sub(30_000)],
            |r| r.get(0),
        )?;
        db.execute("INSERT INTO project_sync_ready VALUES($1,$2,$3,$4) ON CONFLICT(project_id,runner_id) DO UPDATE SET oid=excluded.oid,seen_ms=excluded.seen_ms",
            params![id.to_string(), runner.to_string(), oid, now])?;
        db.commit()?;
        drop(connection);
        if !was_ready { self.wake_scheduler(); }
        Ok(())
    }

    pub(crate) fn resolve_sync(&self, id: ProjectId, input: wire::Resolve) -> Result<wire::State> {
        let selected = input.commit.ok_or(StoreError::Invalid("In Sync ausdrücklich eine gespeicherte Projektquelle auswählen"))?;
        self.repair_sync(id, wire::Repair { request_id: RequestId::new(), revision: input.revision, runners: vec![], selected: Some(selected) })
    }
}
