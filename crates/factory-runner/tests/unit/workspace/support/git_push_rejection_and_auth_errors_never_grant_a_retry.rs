#[cfg(test)]
#[test]
fn git_push_rejection_and_auth_errors_never_grant_a_retry() {
    use GitNetworkFailure::*;
    assert_eq!(
        classify_git_failure("fatal: Failed to connect to example.invalid"),
        Connection
    );
    assert_eq!(
        classify_git_failure("fatal: The requested URL returned error: 403"),
        Denied
    );
    assert_eq!(
        classify_git_failure("! [remote rejected] main -> main (connection reset by peer)"),
        Rejected
    );
    assert_eq!(
        classify_git_failure("fatal: the remote end hung up unexpectedly"),
        Unknown
    );
    assert_eq!(classify_git_failure("remote: operation timed out"), Unknown);
}
