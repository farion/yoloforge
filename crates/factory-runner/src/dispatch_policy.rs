//! Database/runtime-free worktree concurrency decisions.
use std::path::Path;

#[derive(Clone, Copy)]
pub(super) struct Plan<'a> {
    pub ready: bool,
    pub path: &'a Path,
    pub common_dir: &'a Path,
}

#[derive(Clone, Copy)]
pub(super) struct Access<'a> {
    pub parallel: bool,
    pub preparation: bool,
    pub agent: bool,
    pub target_git: bool,
    pub plan: Option<Plan<'a>>,
}

fn overlap(left: &Path, right: &Path) -> bool {
    left.starts_with(right) || right.starts_with(left)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Blocker {
    Session,
    Preparation,
    Worktree,
    Git,
}

impl Blocker {
    pub fn detail(self) -> &'static str {
        match self {
            Self::Session => "Wartet auf den laufenden Auftrag in dieser Session",
            Self::Preparation => "Wartet auf die Workspace-Vorbereitung",
            Self::Worktree => "Wartet auf die Freigabe des Worktrees",
            Self::Git => "Wartet auf die Freigabe des Git-/Worktree-Zugriffs",
        }
    }
}

pub(super) fn blocker(independent: bool, same_worktree: bool, left: Access<'_>, right: Access<'_>) -> Option<Blocker> {
    if !independent && !left.preparation && !right.preparation {
        return Some(Blocker::Session);
    }
    let workspace_lock = if left.preparation || right.preparation {
        Blocker::Preparation
    } else {
        Blocker::Worktree
    };
    if same_worktree || !independent { return Some(workspace_lock); }
    if left.parallel || right.parallel {
        if let (Some(a), Some(b)) = (left.plan, right.plan) {
            if a.ready && b.ready && !overlap(a.path, b.path)
                && (!(left.target_git || right.target_git) || !overlap(a.common_dir, b.common_dir)) {
                return None;
            }
        }
        // A new worktree may be prepared beside an existing isolated agent.
        // Unknown/overlapping existing paths and target-Git remain serialized.
        for (prepare, agent) in [(left, right), (right, left)] {
            if prepare.preparation && !prepare.target_git && agent.agent && !agent.target_git
                && agent.plan.is_some_and(|p| p.ready
                    && prepare.plan.is_none_or(|new| !overlap(new.path, p.path))) {
                return None;
            }
        }
    }
    Some(if left.target_git || right.target_git {
        Blocker::Git
    } else if left.preparation || right.preparation {
        Blocker::Preparation
    } else {
        Blocker::Worktree
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(path: &str) -> Access<'_> {
        Access { parallel: true, preparation: false, agent: true, target_git: false,
            plan: Some(Plan { ready: true, path: Path::new(path), common_dir: Path::new("repo/.git") }) }
    }

    #[test]
    fn automation_runs_beside_intents_in_both_directions() {
        assert_eq!(blocker(true, false, agent("automation"), agent("intent")), None);
        assert_eq!(blocker(true, false, agent("intent"), agent("automation")), None);
    }

    #[test]
    fn automation_preparation_does_not_wait_for_intent() {
        let prepare = Access { parallel: false, preparation: true, agent: false, target_git: false, plan: None };
        assert_eq!(blocker(true, false, prepare, agent("intent")), None);
        assert_eq!(blocker(true, false, agent("intent"), prepare), None);
        assert!(blocker(true, false, prepare, prepare).is_some());
        assert!(blocker(true, false, Access { target_git: true, ..prepare }, agent("intent")).is_some());
    }

    #[test]
    fn sessions_worktrees_and_overlapping_paths_stay_protected() {
        assert!(blocker(false, false, agent("a"), agent("b")).is_some());
        assert!(blocker(true, true, agent("a"), agent("b")).is_some());
        assert!(blocker(true, false, agent("a"), agent("a/nested")).is_some());
        let prepare = Access { preparation: true, agent: false, ..agent("a/nested") };
        assert!(blocker(true, false, prepare, agent("a")).is_some());
    }

    #[test]
    fn target_git_and_unknown_paths_stay_protected() {
        let target = Access { target_git: true, agent: false, parallel: false, ..agent("target") };
        assert!(blocker(true, false, target, agent("intent")).is_some());
        assert!(blocker(true, false, agent("intent"), Access { plan: None, ..target }).is_some());
        assert!(blocker(true, false, agent("intent"), Access { plan: None, ..agent("other") }).is_some());
    }

    #[test]
    fn wait_reasons_distinguish_sessions_preparation_and_locks() {
        let a = agent("a");
        let b = agent("b");
        let prepare = Access { preparation: true, agent: false, plan: None, ..b };
        assert_eq!(blocker(false, false, a, b), Some(Blocker::Session));
        assert_eq!(blocker(true, true, a, b), Some(Blocker::Worktree));
        assert_eq!(blocker(true, true, a, prepare), Some(Blocker::Preparation));
        assert_eq!(blocker(false, true, a, prepare), Some(Blocker::Preparation));
        assert_eq!(blocker(true, false, prepare, prepare), Some(Blocker::Preparation));
        assert_eq!(blocker(true, false, a, agent("a/nested")), Some(Blocker::Worktree));
        let target = Access { target_git: true, ..b };
        assert_eq!(blocker(true, false, prepare, target), Some(Blocker::Git));
        assert_eq!(blocker(true, false, a, target), Some(Blocker::Git));
        for reason in [Blocker::Session, Blocker::Preparation, Blocker::Worktree, Blocker::Git] {
            assert!(!reason.detail().contains(':'));
            assert!(reason.detail().starts_with("Wartet auf "));
        }
    }
}
