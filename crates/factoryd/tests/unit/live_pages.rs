use super::*;

#[tokio::test]
async fn stateless_overlapping_feeds_share_only_the_same_read_and_keep_concurrent_wakes() {
    let pages = Pages::default();
    let read = pages.join(true, 42).await;
    let signal = Arc::new(tokio::sync::Notify::new());
    let mut changed = Box::pin(signal.clone().notified_owned());
    changed.as_mut().enable();
    signal.notify_waiters();
    let peer = pages.join(true, 42).await;
    assert!(Arc::ptr_eq(&read, &peer));
    assert!(!Arc::ptr_eq(&read, &pages.join(false, 42).await));
    assert!(!Arc::ptr_eq(&read, &pages.join(true, 43).await));
    read.get_or_init(|| async { Some((VecDeque::new(), Some(changed.shared()))) })
        .await;
    for subscriber in [&read, &peer] {
        let (_, wake) = subscriber.get().unwrap().as_ref().unwrap();
        assert!(wake.clone().unwrap().now_or_never().is_some());
    }
    assert!(!Arc::ptr_eq(&read, &pages.join(true, 42).await));
}
