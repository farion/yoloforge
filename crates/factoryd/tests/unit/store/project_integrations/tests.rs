use super::*;

include!(
    "support/stateless_terminal_merger_turns_resume_only_without_input_or_technical_blockers.rs"
);

#[test]
fn stateless_only_original_reviewed_intent_can_publish_without_a_second_validation() {
    let id = CommandId::new();
    let source = format!("intent/{id}");
    assert!(reviewed_tip(&source, Some(id), None));
    assert!(!reviewed_tip(&source, Some(id), Some("repair")));
    assert!(!reviewed_tip(&source, None, None));
    assert!(!reviewed_tip(&source, Some(CommandId::new()), None));
    assert!(!reviewed_tip(&format!("merger/{id}"), Some(id), None));
    assert!(!reviewed_tip("personal", None, None));
}

#[test]
fn stateless_failed_validation_is_history_only_while_unblocked_repair_owns_work() {
    for failed in ["failed", "script_error"] {
        assert!(candidate_failure_blocks(Some(failed), false, None));
        assert!(!candidate_failure_blocks(Some(failed), true, None));
        // Stopping/failing recovery exposes the unchanged failed check.
        assert!(candidate_failure_blocks(Some(failed), false, None));
        for blocker in ["workspace_failed", "internal_failure", "model_missing"] {
            assert!(
                !candidate_failure_blocks(Some(failed), false, Some(blocker)),
                "The new execution error must not be overwritten by the old validation failure"
            );
        }
    }
    for state in [None, Some("queued"), Some("running"), Some("succeeded")] {
        for working in [false, true] {
            assert!(!candidate_failure_blocks(state, working, None));
        }
    }
}

#[test]
fn stateless_repair_assignment_preserves_project_command_and_integration_identity() {
    assert_eq!(ASSIGN_REPAIR.split_whitespace().collect::<Vec<_>>().join(" "),
        "UPDATE project_integrations SET merger_prepare=(SELECT prepare_id FROM project_mergers WHERE project_id=$1), merger_command=$2 WHERE sequence=$3");
    let id = ProjectId::new();
    let command = CommandId::new();
    for assigned in [None, Some(command)] {
        let values = repair_assignment(id, assigned, 42);
        assert!(matches!(&values[0], pg::Value::Text(project) if project == &id.to_string()));
        match assigned {
            Some(expected) => assert!(
                matches!(&values[1], pg::Value::Text(command) if command == &expected.to_string())
            ),
            None => assert!(matches!(&values[1], pg::Value::Null)),
        }
        assert!(matches!(values[2], pg::Value::Integer(42)));
    }
}

#[test]
fn stateless_sync_advance_fences_the_previous_head_and_returns_unsigned_revision_text() {
    let project = ProjectId::new();
    assert!(advance_values(project, "old", "old").is_none());
    let values = advance_values(project, "old", "new").unwrap();
    assert!(matches!(&values[0],pg::Value::Text(v) if v=="new"));
    assert!(matches!(&values[1],pg::Value::Text(v) if v==&project.to_string()));
    assert!(matches!(&values[2],pg::Value::Text(v) if v=="old"));
    assert_eq!(ADVANCE_HEAD.split_whitespace().collect::<Vec<_>>().join(" "), "UPDATE project_sync SET head=$1,revision=revision+1 WHERE project_id=$2 AND head=$3 RETURNING revision::text");
}

#[test]
fn stateless_failed_candidate_keeps_submission_identity_even_if_already_submitted() {
    let original = "a".repeat(40);
    let failed = "b".repeat(40);
    let mut row: wire::Integration = serde_json::from_value(serde_json::json!({
        "sequence": 698, "source": "desktop/client", "oid": original,
        "status": "proposed", "base": "c".repeat(40), "resolution": failed
    }))
    .unwrap();
    let receipts = std::collections::BTreeSet::from([
        (row.source.clone(), original.clone()),
        (row.source.clone(), failed.clone()),
    ]);
    for state in [Status::Conflict, Status::Queued, Status::Proposed] {
        row.status = state;
        assert_eq!(repair_source(&row), failed);
        assert_eq!(row.oid, original);
        assert!(receipts.contains(&(row.source.clone(), row.oid.clone())));
    }
    row.resolution = None;
    assert_eq!(repair_source(&row), original);
    let migration = include_str!("../../../../postgres/current/integrations.sql");
    assert!(migration.contains("status<>'proposed' OR resolution_oid IS NOT NULL"));
    assert!(migration.contains("status<>'integrated' OR resolution_oid IS NULL"));
    let candidate_rule = migration
        .split_once("CONSTRAINT project_integrations_candidate_check")
        .unwrap()
        .1
        .split_once("CHECK ((status = 'integrated')")
        .unwrap()
        .0;
    assert!(!candidate_rule.contains("UNIQUE"));
}

#[test]
fn stateless_queue_combines_real_git_branches_without_advancing_main() {
    let directory = tempfile::tempdir().unwrap();
    let repo = directory.path();
    git::checked(repo, &["init", "--bare", "--object-format=sha1"]).unwrap();
    let tree = git::checked(repo, &["mktree"]).unwrap();
    let root = git::checked(repo, &["commit-tree", &tree, "-m", "root"]).unwrap();
    git::checked(repo, &["update-ref", "refs/heads/main", &root]).unwrap();
    let commit = |name: &str, parent: &str| {
        git::checked(repo, &["commit-tree", &tree, "-p", parent, "-m", name]).unwrap()
    };
    let first = commit("first", &root);
    let second = commit("second", &first);
    let independent = commit("independent", &root);
    let tips = vec![first, second, independent];
    let candidate = merge_queue(&root, tips.clone(), |base, tip| {
        git::merge_tips(repo, base, &[tip.to_owned()])
    })
    .unwrap()
    .unwrap();
    for tip in &tips {
        assert!(git::ancestor(repo, tip, &candidate).unwrap());
    }
    assert!(git::ancestor(repo, &root, &candidate).unwrap());
    assert_eq!(
        git::checked(repo, &["rev-parse", "refs/heads/main"]).unwrap(),
        root
    );
    assert_eq!(
        merge_queue(&root, tips, |base, tip| git::merge_tips(
            repo,
            base,
            &[tip.to_owned()]
        ))
        .unwrap()
        .as_deref(),
        Some(candidate.as_str())
    );
}

#[test]
fn stateless_queue_validates_only_the_combined_candidate() {
    let mut merges = Vec::new();
    let result = merge_queue("main", ["a", "b", "c"].map(str::to_owned), |base, tip| {
        merges.push((base.to_owned(), tip.to_owned()));
        Ok(Some(format!("{base}+{tip}")))
    })
    .unwrap();
    assert_eq!(result.as_deref(), Some("main+a+b+c"));
    assert_eq!(
        merges,
        vec![
            ("main".into(), "a".into()),
            ("main+a".into(), "b".into()),
            ("main+a+b".into(), "c".into())
        ]
    );
}

#[test]
fn stateless_queue_skips_later_conflicts_but_never_omits_its_owner() {
    for conflict in 0..3 {
        let mut calls = 0;
        let result = merge_queue("main", ["a", "b", "c"].map(str::to_owned), |_, tip| {
            let fails = calls == conflict;
            calls += 1;
            Ok((!fails).then(|| tip.to_owned()))
        })
        .unwrap();
        assert_eq!(calls, if conflict == 0 { 1 } else { 3 });
        assert_eq!(
            result.as_deref(),
            match conflict {
                0 => None,
                1 => Some("c"),
                _ => Some("b"),
            }
        );
    }
    assert!(merge_queue("main", ["a".into()], |_, _| Err(StoreError::Internal)).is_err());
    assert_eq!(
        merge_queue("main", [], |_, _| panic!("empty queue")).unwrap(),
        None
    );
}

#[test]
fn stateless_integration_admission_has_no_role_runner_or_queue_head_dependency() {
    assert!(READY_INTEGRATIONS.contains("processing_until_ms<=$1"));
    assert!(READY_INTEGRATIONS.contains("retry_after_ms<=$1"));
    assert!(READY_INTEGRATIONS.contains("NOT p.paused"));
    assert!(READY_INTEGRATIONS.contains("DISTINCT ON (i.project_id)"));
    for unrelated in [
        "commands",
        "command_agents",
        "runner",
        "earlier",
        "status<>'integrated'",
    ] {
        assert!(!READY_INTEGRATIONS.contains(unrelated), "{unrelated}");
    }
}

#[test]
fn stateless_proposal_decisions_never_advance_a_stale_or_unvalidated_candidate() {
    // All combinations, including a head change during validation and
    // lost/repeated validation notifications, use the production decision.
    for head in ["base", "newer"] {
        for validated in [false, true] {
            let action = proposal_action("base", head, validated);
            assert_eq!(
                action == ProposalAction::Advance,
                head == "base" && validated
            );
            assert_eq!(action == ProposalAction::Rebase, head != "base");
            assert_eq!(
                action == ProposalAction::Validate,
                head == "base" && !validated
            );
            for _ in 0..4 {
                assert_eq!(proposal_action("base", head, validated), action);
            }
        }
    }
    assert_eq!(
        proposal_action("base", "base", false),
        ProposalAction::Validate
    );
    assert_eq!(
        proposal_action("base", "newer", true),
        ProposalAction::Rebase
    );
    assert_eq!(
        proposal_action("newer", "newer", false),
        ProposalAction::Validate
    );
    assert_eq!(
        proposal_action("newer", "newer", true),
        ProposalAction::Advance
    );
}

#[test]
fn stateless_validation_repair_preserves_pinned_history_and_cannot_bypass_revalidation() {
    let directory = tempfile::tempdir().unwrap();
    let repo = directory.path();
    git::checked(repo, &["init", "--bare", "--object-format=sha1"]).unwrap();
    let tree = git::checked(repo, &["mktree"]).unwrap();
    let base = git::checked(repo, &["commit-tree", &tree, "-m", "Factory"]).unwrap();
    let candidate = git::checked(
        repo,
        &["commit-tree", &tree, "-p", &base, "-m", "Failed candidate"],
    )
    .unwrap();
    let repaired = git::checked(
        repo,
        &["commit-tree", &tree, "-p", &candidate, "-m", "Repair"],
    )
    .unwrap();
    let unrelated = git::checked(
        repo,
        &["commit-tree", &tree, "-p", &base, "-m", "Drops candidate"],
    )
    .unwrap();
    assert!(validate_resolution(repo, &base, &candidate, &repaired).is_ok());
    assert!(validate_resolution(repo, &base, &candidate, &unrelated).is_err());
    assert!(
        validate_resolution(repo, &base, &candidate, &candidate).is_ok(),
        "Tooling repair may leave the tip unchanged"
    );
    for result in [&candidate, &repaired] {
        assert_ne!(result, &base);
        assert_eq!(
            proposal_action(&base, &base, false),
            ProposalAction::Validate
        );
    }
    assert_eq!(proposal_action(&base, &base, true), ProposalAction::Advance);
    assert_eq!(
        proposal_action(&base, &repaired, true),
        ProposalAction::Rebase
    );
}

#[test]
fn stateless_later_git_failure_cannot_poison_a_valid_batch_owner() {
    let result = merge_queue(
        "base",
        ["clean", "broken", "later"].map(str::to_owned),
        |_, tip| {
            if tip == "broken" {
                Err(StoreError::Internal)
            } else {
                Ok(Some(tip.into()))
            }
        },
    )
    .unwrap();
    assert_eq!(result.as_deref(), Some("clean"));
    assert!(merge_queue("base", ["broken".into()], |_, _| Err(StoreError::Internal)).is_err());
}

#[test]
fn stateless_bounded_batch_explores_all_clean_conflict_and_error_combinations() {
    for encoded in 0..81u32 {
        let outcomes = (0..4)
            .map(|i| (encoded / 3u32.pow(i)) % 3)
            .collect::<Vec<_>>();
        let mut called = 0;
        let result = merge_queue("base", (0..4).map(|i| format!("tip{i}")), |base, tip| {
            let outcome = outcomes[called];
            called += 1;
            match outcome {
                0 => Ok(Some(format!("{base}+{tip}"))),
                1 => Ok(None),
                _ => Err(StoreError::Internal),
            }
        });
        match outcomes[0] {
            1 => {
                assert_eq!(result.unwrap(), None);
                assert_eq!(called, 1);
            }
            2 => {
                assert!(result.is_err());
                assert_eq!(called, 1);
            }
            _ => {
                let candidate = result.unwrap().unwrap();
                assert!(candidate.starts_with("base+tip0"), "{encoded}: {candidate}");
                let stop = outcomes.iter().position(|state| *state == 2).unwrap_or(4);
                assert_eq!(called, if stop < 4 { stop + 1 } else { 4 });
                for (i, state) in outcomes.iter().enumerate() {
                    assert_eq!(
                        candidate.contains(&format!("tip{i}")),
                        i < stop && *state == 0,
                        "batch {encoded}, tip {i}: {candidate}"
                    );
                }
            }
        }
    }
}

#[test]
fn stateless_content_conflict_does_not_stop_an_independent_git_submission() {
    let directory = tempfile::tempdir().unwrap();
    let repo = directory.path();
    git::checked(repo, &["init", "-b", "main"]).unwrap();
    std::fs::write(repo.join("shared.txt"), "base\n").unwrap();
    git::checked(repo, &["add", "."]).unwrap();
    git::checked(repo, &["commit", "-m", "base"]).unwrap();
    let root = git::checked(repo, &["rev-parse", "HEAD"]).unwrap();
    let commit = |parent: &str, file: &str, text: &str| {
        git::checked(repo, &["checkout", "--detach", parent]).unwrap();
        std::fs::write(repo.join(file), text).unwrap();
        git::checked(repo, &["add", file]).unwrap();
        git::checked(repo, &["commit", "-m", file]).unwrap();
        git::checked(repo, &["rev-parse", "HEAD"]).unwrap()
    };
    let head = commit(&root, "shared.txt", "left\n");
    let conflict = commit(&root, "shared.txt", "right\n");
    let independent = commit(&root, "independent.txt", "independent\n");
    git::checked(repo, &["update-ref", "refs/heads/main", &head]).unwrap();
    let merge = |base: &str, tip: &str| git::merge_tips(repo, base, &[tip.to_owned()]);
    // First pass records the actual conflict. Its agent can remain waiting;
    // the next queued submission does not depend on that agent or runner.
    assert_eq!(
        merge_queue(&head, [conflict.clone(), independent.clone()], merge).unwrap(),
        None
    );
    let candidate = merge_queue(&head, [independent.clone()], merge)
        .unwrap()
        .unwrap();
    assert!(git::ancestor(repo, &head, &candidate).unwrap());
    assert!(git::ancestor(repo, &independent, &candidate).unwrap());
    assert!(!git::ancestor(repo, &conflict, &candidate).unwrap());
    assert_eq!(
        git::checked(repo, &["show", &format!("{candidate}:shared.txt")]).unwrap(),
        "left"
    );
    assert_eq!(
        git::checked(repo, &["rev-parse", "refs/heads/main"]).unwrap(),
        head
    );
    assert_eq!(
        proposal_action(&head, &head, false),
        ProposalAction::Validate
    );
    assert_eq!(proposal_action(&head, &head, true), ProposalAction::Advance);
    // Git objects remain immutable; repeated scheduling yields the same candidate.
    assert_eq!(
        merge_queue(&head, [independent], merge).unwrap(),
        Some(candidate)
    );
}

#[test]
fn stateless_merger_prompts_leave_validation_to_runner() {
    let policy = embedded_prompt!("merger/factory-git.md");
    let conflict = integration_repair_prompt("conflict", "base", "source", None).unwrap();
    let repair = integration_repair_prompt(
        "proposed",
        "base",
        "source",
        Some(("failed", b"runner diagnostic")),
    )
    .unwrap();
    assert!(repair.contains("runner diagnostic") && repair.contains("static inspection only"));
    for prompt in [
        format!("{conflict}\n\n{policy}"),
        format!("{repair}\n\n{policy}"),
        format!("{}\n\n{policy}", embedded_prompt!("merger/maintenance.md")),
        embedded_prompt!("merger/resolve-conflict.md", original_id = "source").to_string(),
        embedded_prompt!("merger/retry-reviewed-delivery.md", diagnosis = "failed").to_string(),
    ] {
        assert!(prompt.contains("Only the Runner validates the candidate."));
        assert!(prompt.contains("Never execute `.factory/validate.sh`"));
        let lower = prompt.to_lowercase();
        for forbidden in [
            "run the relevant tests",
            "run appropriate checks",
            "run the failing check",
            "use syntax checks",
        ] {
            assert!(!lower.contains(forbidden), "{prompt}");
        }
    }
}

#[test]
fn stateless_validation_failures_schedule_pinned_repairs_without_becoming_git_conflicts() {
    assert!(FAILED_CANDIDATE.contains("v.commit_oid=i.resolution_oid"));
    assert!(FAILED_CANDIDATE.contains("ORDER BY v.sequence DESC LIMIT 1"));
    assert!(FAILED_CANDIDATE.contains("('failed','script_error')"));
    let prompt = validation_repair_prompt("base", "candidate", b"schema is stale");
    for required in [
        "`base`",
        "`candidate`",
        "schema is stale",
        "not a Git conflict",
        "Do not weaken, skip or remove checks",
        "validates the result again",
    ] {
        assert!(prompt.contains(required), "{required}");
    }
    for status in ["queued", "proposed", "conflict", "integrated"] {
        for check in [
            None,
            Some("queued"),
            Some("running"),
            Some("succeeded"),
            Some("interrupted"),
            Some("failed"),
            Some("script_error"),
        ] {
            let prompt = integration_repair_prompt(
                status,
                "base",
                "source",
                check.map(|state| (state, b"failure".as_slice())),
            );
            assert_eq!(
                prompt.is_some(),
                status == "conflict"
                    || status == "proposed" && matches!(check, Some("failed" | "script_error")),
                "{status}/{check:?}"
            );
        }
    }
}

#[test]
#[ignore = "Requires explicit permission to start a test database"]
fn postgres_merger_progress_prefers_running_work_then_the_queue_head() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open_test(&directory.path().join("merger-progress.db")).unwrap();
    let project = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            name: "Merger progress".into(),
            key: None,
            logo: None,
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let id = project.id.to_string();
    let db = store.0.get().unwrap();
    let head = "a".repeat(40);
    let source = "b".repeat(40);
    let candidate = "c".repeat(40);
    db.execute(
        "INSERT INTO project_sync(project_id,head,revision,bootstrap_ms) VALUES($1,$2,1,0)
        ON CONFLICT(project_id) DO UPDATE SET head=excluded.head",
        params![id, head],
    )
    .unwrap();
    let older:u64=db.query_row("INSERT INTO project_integrations(project_id,source,oid) VALUES($1,'older',$2) RETURNING sequence",
        params![id,head],|r|r.get(0)).unwrap();
    let active: u64 = db
        .query_row(
            "INSERT INTO project_integrations(project_id,source,oid,status,base_oid,resolution_oid)
        VALUES($1,'active',$2,'proposed',$3,$4) RETURNING sequence",
            params![id, source, head, candidate],
            |r| r.get(0),
        )
        .unwrap();
    db.execute(
        "INSERT INTO project_integrations(project_id,source,oid) VALUES($1,'newer',$2)",
        params![id, source],
    )
    .unwrap();
    let run = RequestId::new().to_string();
    db.execute("INSERT INTO project_validation_runs(id,integration,commit_oid,state,started_ms,registration)
        VALUES($1,$2,$3,'running',1,$4)",params![run,active,candidate,RegistrationId::new().to_string()]).unwrap();
    let read = || {
        merger_progress(&db, project.id, false, None)
            .unwrap()
            .unwrap()
    };
    let progress = read();
    assert_eq!(progress.integration, active);
    assert_eq!(progress.commit.as_deref(), Some(candidate.as_str()));
    assert_eq!(progress.validation_state.as_deref(), Some("running"));
    assert!(progress.working);

    // The old run must not count as active once the candidate changes.
    db.execute(
        "UPDATE project_integrations SET resolution_oid=$1 WHERE sequence=$2",
        params![source, active],
    )
    .unwrap();
    let progress = read();
    assert_eq!(progress.integration, older);
    assert_eq!(progress.status, Status::Queued);
    assert!(!progress.working);
}
