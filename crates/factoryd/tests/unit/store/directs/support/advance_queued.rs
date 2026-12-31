/// Retry admission on the scheduler as well as on completion. Pauses and
/// temporarily unavailable integrations must not discard an accepted prompt.
#[cfg(test)]
pub(super) fn advance_queued(tx: &Transaction<'_>) -> Result<()> {
    advance_queued_in(tx, None)
}
