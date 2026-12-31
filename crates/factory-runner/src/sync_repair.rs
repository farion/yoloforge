//! Explicit operator repair: never offer local drafts as shared results.
use super::*;

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/sync_repair/support/align_selected.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/sync_repair/support/restore_local.rs"
));

pub(super) async fn apply(
    client: &FactoryClient,
    runner: RunnerId,
    root: &Path,
    reg: RegistrationId,
    project: &wire::Project,
    request: RequestId,
    head: &str,
    _journal: &Path,
) -> Result<()> {
    let cache = repo(root, project.id)?;
    let present = tokio::task::block_in_place(|| -> Result<bool> {
        init(&cache, head)?;
        Ok(tip(&cache, head).is_some())
    })?;
    if !present {
        client
            .fetch_git_commit(project.id, Some((runner, reg)), &cache, head)
            .await?;
    }
    tokio::task::block_in_place(|| -> Result<()> {
        pin_sync_commit(&cache, head)?;
        let reference = format!("refs/heads/{}", project.branch);
        let current = tip(&cache, &reference);
        let applied = tip(&cache, APPLIED);
        align_cache(
            &cache,
            &project.branch,
            head,
            current.as_deref(),
            applied.as_deref(),
            current.as_deref(),
        )?;
        Ok(())
    })?;
    client
        .complete_sync_repair(
            runner,
            reg,
            project.id,
            &wire::RepairReceipt {
                request_id: request,
                oid: head.into(),
            },
        )
        .await?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/sync_repair/tests.rs"]
mod tests;
