use super::*;
use factory_protocol::worktree_cleanup::{Candidate, Check};

#[test]
fn stateless_worktree_cleanup_accepts_single_and_ordered_batch_without_deduplicating_epochs() {
    let project = ProjectId::new();
    let stream = StreamId::new();
    let candidate = |epoch| Candidate {
        project,
        stream,
        epoch,
    };
    let one = serde_json::to_value(candidate(7)).unwrap();
    let Check::One(parsed) = serde_json::from_value(one).unwrap() else {
        panic!("single candidate")
    };
    assert_eq!(
        (parsed.project, parsed.stream, parsed.epoch),
        (project, stream, 7)
    );
    let json = serde_json::to_value([candidate(7), candidate(2), candidate(7)]).unwrap();
    let Check::Many(batch) = serde_json::from_value(json).unwrap() else {
        panic!("batch")
    };
    assert_eq!(
        batch.iter().map(|row| row.epoch).collect::<Vec<_>>(),
        [7, 2, 7]
    );
    assert!(serde_json::from_value::<Check>(serde_json::json!([{"epoch":1}])).is_err());
}

#[tokio::test]
async fn stateless_runtime_access_requires_termination_on_the_authenticated_registration() {
    let (mut registry, input, registration) = crate::runner_registry_tests::fixture();
    registry
        .entries
        .get_mut(&input.id)
        .unwrap()
        .input
        .capabilities
        .push(CHECKPOINT_CAPABILITY.to_owned());
    let registry = RwLock::new(registry);
    let mut headers = HeaderMap::new();
    headers.insert(RUNNER_HEADER, registration.to_string().parse().unwrap());
    let rejected = runtime_access(&registry, input.id, &headers)
        .await
        .err()
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::CONFLICT);
    let bytes = axum::body::to_bytes(rejected.into_body(), 4096)
        .await
        .unwrap();
    let error: ApiError = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(error.code, ErrorCode::WorkConflict);
    assert_eq!(error.message, "Runner lacks runtime termination capability");
    registry
        .try_write()
        .unwrap()
        .entries
        .get_mut(&input.id)
        .unwrap()
        .input
        .capabilities
        .push(RUNTIME_TERMINATION_CAPABILITY.to_owned());
    let guard = runtime_access(&registry, input.id, &headers).await.unwrap();
    assert_eq!(guard.entries[&input.id].registration, registration);
    drop(guard);
    assert!(registry.try_write().is_ok());
}
