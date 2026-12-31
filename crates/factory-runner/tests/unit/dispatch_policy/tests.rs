use super::*;

fn agent(path: &str) -> Access<'_> {
    Access {
        parallel: true,
        preparation: false,
        agent: true,
        target_git: false,
        plan: Some(Plan {
            ready: true,
            path: Path::new(path),
            common_dir: Path::new("repo/.git"),
        }),
    }
}

#[test]
fn automation_runs_beside_intents_in_both_directions() {
    assert_eq!(
        blocker(true, false, agent("automation"), agent("intent")),
        None
    );
    assert_eq!(
        blocker(true, false, agent("intent"), agent("automation")),
        None
    );
}

#[test]
fn automation_preparation_does_not_wait_for_intent() {
    let prepare = Access {
        parallel: false,
        preparation: true,
        agent: false,
        target_git: false,
        plan: None,
    };
    assert_eq!(blocker(true, false, prepare, agent("intent")), None);
    assert_eq!(blocker(true, false, agent("intent"), prepare), None);
    assert!(blocker(true, false, prepare, prepare).is_some());
    assert!(blocker(
        true,
        false,
        Access {
            target_git: true,
            ..prepare
        },
        agent("intent")
    )
    .is_some());
}

#[test]
fn sessions_worktrees_and_overlapping_paths_stay_protected() {
    assert!(blocker(false, false, agent("a"), agent("b")).is_some());
    assert!(blocker(true, true, agent("a"), agent("b")).is_some());
    assert!(blocker(true, false, agent("a"), agent("a/nested")).is_some());
    let prepare = Access {
        preparation: true,
        agent: false,
        ..agent("a/nested")
    };
    assert!(blocker(true, false, prepare, agent("a")).is_some());
}

#[test]
fn target_git_and_unknown_paths_stay_protected() {
    let target = Access {
        target_git: true,
        agent: false,
        parallel: false,
        ..agent("target")
    };
    assert!(blocker(true, false, target, agent("intent")).is_some());
    assert!(blocker(
        true,
        false,
        agent("intent"),
        Access {
            plan: None,
            ..target
        }
    )
    .is_some());
    assert!(blocker(
        true,
        false,
        agent("intent"),
        Access {
            plan: None,
            ..agent("other")
        }
    )
    .is_some());
}

#[test]
fn wait_reasons_distinguish_sessions_preparation_and_locks() {
    let a = agent("a");
    let b = agent("b");
    let prepare = Access {
        preparation: true,
        agent: false,
        plan: None,
        ..b
    };
    assert_eq!(blocker(false, false, a, b), Some(Blocker::Session));
    assert_eq!(blocker(true, true, a, b), Some(Blocker::Worktree));
    assert_eq!(blocker(true, true, a, prepare), Some(Blocker::Preparation));
    assert_eq!(blocker(false, true, a, prepare), Some(Blocker::Preparation));
    assert_eq!(
        blocker(true, false, prepare, prepare),
        Some(Blocker::Preparation)
    );
    assert_eq!(
        blocker(true, false, a, agent("a/nested")),
        Some(Blocker::Worktree)
    );
    let target = Access {
        target_git: true,
        ..b
    };
    assert_eq!(blocker(true, false, prepare, target), Some(Blocker::Git));
    assert_eq!(blocker(true, false, a, target), Some(Blocker::Git));
    for reason in [
        Blocker::Session,
        Blocker::Preparation,
        Blocker::Worktree,
        Blocker::Git,
    ] {
        assert!(!reason.detail().contains(':'));
        assert!(reason.detail().starts_with("Wartet auf "));
    }
}
