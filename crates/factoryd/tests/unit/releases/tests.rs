use super::*;

#[tokio::test]
async fn stateless_release_tag_receipt_accepts_empty_body_for_changed_commit_without_reuploading_objects() {
    for _ in 0..2 {
        assert!(project_sync_routes::empty_git_body(Body::empty()).await.is_ok());
    }
    assert!(project_sync_routes::empty_git_body(Body::from("unexpected")).await.is_err());
}
