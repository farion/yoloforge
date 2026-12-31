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

pub(super) fn blocker(
    independent: bool,
    same_worktree: bool,
    left: Access<'_>,
    right: Access<'_>,
) -> Option<Blocker> {
    if !independent && !left.preparation && !right.preparation {
        return Some(Blocker::Session);
    }
    let workspace_lock = if left.preparation || right.preparation {
        Blocker::Preparation
    } else {
        Blocker::Worktree
    };
    if same_worktree || !independent {
        return Some(workspace_lock);
    }
    if left.parallel || right.parallel {
        if let (Some(a), Some(b)) = (left.plan, right.plan) {
            if a.ready
                && b.ready
                && !overlap(a.path, b.path)
                && (!(left.target_git || right.target_git) || !overlap(a.common_dir, b.common_dir))
            {
                return None;
            }
        }
        // A new worktree may be prepared beside an existing isolated agent.
        // Unknown/overlapping existing paths and target-Git remain serialized.
        for (prepare, agent) in [(left, right), (right, left)] {
            if prepare.preparation
                && !prepare.target_git
                && agent.agent
                && !agent.target_git
                && agent.plan.is_some_and(|p| {
                    p.ready && prepare.plan.is_none_or(|new| !overlap(new.path, p.path))
                })
            {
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
#[path = "../tests/unit/dispatch_policy/tests.rs"]
mod tests;
