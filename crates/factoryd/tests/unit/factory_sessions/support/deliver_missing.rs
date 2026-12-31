/// Final native reconciliation immediately before retrying a durable message
/// ID. Reads must all succeed; absence or activity is never inferred from an
/// HTTP failure. OpenCode also deduplicates admission by this same ID.
#[cfg(test)]
async fn deliver_missing(
    client: &OpenCodeClient,
    session: &str,
    message: &str,
    prompt: &str,
    queue: bool,
) -> Result<bool> {
    deliver_missing_input(client, session, message, prompt, queue, &[], &[]).await
}
