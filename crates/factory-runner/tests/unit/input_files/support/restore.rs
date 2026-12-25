/// Reopening a completed session restores earlier paths, including queued attachments.
#[cfg(test)]
pub fn restore(journal: &crate::journal::Journal, workspace: &Path) -> Result<()> {
    restore_inner(journal, workspace, None)
}
