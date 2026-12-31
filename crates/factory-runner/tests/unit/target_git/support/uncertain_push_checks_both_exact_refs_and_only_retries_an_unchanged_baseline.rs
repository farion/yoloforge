#[cfg(test)]
#[test]
fn uncertain_push_checks_both_exact_refs_and_only_retries_an_unchanged_baseline() {
    let before = Some("before".into());
    let head = Some("head".into());
    let retry = PushState::Retryable {
        baseline: before.clone(),
    };
    assert!(push_baseline(&retry, &(before.clone(), None), "head", true).unwrap());
    assert!(push_baseline(&retry, &(head.clone(), None), "head", true).is_err());
    assert!(push_baseline(&retry, &(before.clone(), head.clone()), "head", true).is_err());
    assert!(push_baseline(&PushState::Blocked, &(before.clone(), None), "head", true).is_err());
    assert!(push_baseline(&PushState::Unknown, &(before, None), "head", true).is_err());
    assert!(!push_baseline(&PushState::Unknown, &(head.clone(), head), "head", true).unwrap());
}
