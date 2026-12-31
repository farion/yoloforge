#[cfg(test)]
async fn collect_bundle_with_idle(
    body: axum::body::Body,
    budget: Arc<tokio::sync::Semaphore>,
    limit: usize,
    idle: std::time::Duration,
) -> Result<(axum::body::Bytes, tokio::sync::OwnedSemaphorePermit), Response> {
    collect_bundle_with_limits(
        body,
        budget,
        limit,
        idle,
        std::time::Duration::from_secs(300),
        None,
    )
    .await
}
