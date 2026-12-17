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

pub(super) fn blocker(independent: bool, same_worktree: bool, left: Access<'_>, right: Access<'_>) -> Option<&'static str> {
    if !independent { return Some("Dieselbe Session wird gerade verarbeitet"); }
    if same_worktree { return Some("Derselbe Worktree wird gerade verarbeitet"); }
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
    Some("Git-/Worktree-Zugriff wartet auf einen laufenden Befehl")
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
}
