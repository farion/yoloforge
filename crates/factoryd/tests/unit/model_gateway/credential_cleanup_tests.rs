use super::*;

#[tokio::test]
async fn stateless_cleanup_drains_full_pages_parks_on_empty_and_retries_failed_reads() {
    for (count, expected) in [(0, Next::Park), (15, Next::Park), (16, Next::Drain)] {
        let ids = (0..count).map(|i| i.to_string()).collect::<Vec<_>>();
        let mut removed = Vec::new();
        let action = clean_page(Some(ids.clone()), |id| {
            removed.push(id);
            std::future::ready(true)
        })
        .await;
        assert_eq!(removed, ids);
        assert_eq!(action, expected);
    }
    assert_eq!(
        clean_page(None, |_| async { panic!("no rows") }).await,
        Next::Retry
    );
}

#[tokio::test]
async fn stateless_failed_credential_does_not_skip_remaining_deletions_or_drain_immediately() {
    let mut attempted = Vec::new();
    let action = clean_page(Some((0..16).map(|i| i.to_string()).collect()), |id| {
        let success = id != "1";
        attempted.push(id);
        std::future::ready(success)
    })
    .await;
    assert_eq!(action, Next::Retry);
    assert_eq!(attempted.len(), 16);
    assert_eq!(attempted.last().unwrap(), "15");
}
