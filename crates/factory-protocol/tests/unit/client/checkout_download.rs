use super::*;
use factory_platform::checkout_local::FetchLock;

#[tokio::test(start_paused = true)]
async fn large_transfer_still_owns_its_commit_after_eight_seconds() {
    let project = ProjectId::new();
    let oid = "a".repeat(40);
    let owner = FetchLock::download(project, &oid).unwrap();
    let wait = join_download(project, oid);
    tokio::pin!(wait);
    assert!(futures_util::poll!(&mut wait).is_pending());
    tokio::time::advance(Duration::from_secs(15)).await;
    assert!(futures_util::poll!(&mut wait).is_pending());
    tokio::time::resume();
    drop(owner);
    assert!(wait.await.is_some());
}
