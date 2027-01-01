#[test]
fn stateless_single_intent_check_survives_parallel_sync_and_repair() {
    use super::super::project_checks::{check_allows_integration, validation_required};

    let directory = tempfile::tempdir().unwrap();
    let repo = directory.path();
    git::checked(repo, &["init", "--bare", "--object-format=sha1"]).unwrap();
    let tree = git::checked(repo, &["mktree"]).unwrap();
    let a = git::checked(repo, &["commit-tree", &tree, "-m", "A"]).unwrap();
    let commit = |name: &str, parent: &str| {
        git::checked(repo, &["commit-tree", &tree, "-p", parent, "-m", name]).unwrap()
    };
    let intent = commit("intent", &a);
    let k = merge_queue(&a, [intent.clone()], |base, tip| {
        git::merge_tips(repo, base, &[tip.to_owned()])
    })
    .unwrap()
    .unwrap();
    assert!(validation_required(true, false, None));
    assert!(!check_allows_integration("running", false));

    // Sync advances independently while the Intent's immutable K is checked.
    let b = commit("desktop sync", &a);
    git::checked(repo, &["update-ref", "refs/heads/main", &b]).unwrap();
    assert_eq!(
        git::checked(repo, &["rev-parse", "refs/heads/main"]).unwrap(),
        b
    );
    assert!(!git::ancestor(repo, &intent, &b).unwrap());

    for (state, repaired) in [
        ("succeeded", false),
        ("failed", true),
        ("script_error", true),
        ("interrupted", true),
    ] {
        let source = if repaired {
            commit("automatic repair", &k)
        } else {
            k.clone()
        };
        assert!(check_allows_integration(state, repaired));
        assert_eq!(proposal_action(&a, &b, true), ProposalAction::Rebase);
        let k2 = merge_queue(&b, [source.clone()], |base, tip| {
            git::merge_tips(repo, base, &[tip.to_owned()])
        })
        .unwrap()
        .unwrap();
        assert_ne!(k2, k);
        for parent in [&b, &intent, &k, &source] {
            assert!(git::ancestor(repo, parent, &k2).unwrap());
        }
        assert_eq!(proposal_action(&b, &b, true), ProposalAction::Advance);
        // New commit, integration assignment and replay never renew the budget.
        for _ in 0..4 {
            assert!(!validation_required(true, false, Some(state)));
            assert!(!validation_required(true, true, Some(state)));
        }
    }
    for state in ["failed", "script_error", "interrupted"] {
        assert!(!check_allows_integration(state, false));
    }
}
