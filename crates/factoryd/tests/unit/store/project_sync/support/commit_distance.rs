#[cfg(test)]
pub(super) fn commit_distance(repo: &Path, copy: &str, head: &str) -> Option<wire::CommitDistance> {
    commit_distance_result(repo, copy, head).ok()
}
