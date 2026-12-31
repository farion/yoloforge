#[cfg(test)]
#[test]
fn checkout_probe_reports_fixed_categories_without_git_stderr() {
    use CheckoutProbeFailure::*;
    for (diagnostic, expected) in [
        (
            "fatal: detected dubious ownership in repository at 'C:/private/repo'",
            Ownership,
        ),
        (
            "fatal: cannot change to 'C:/private/repo': Access is denied",
            Access,
        ),
        (
            "fatal: cannot change to 'C:/private/repo': Filename too long",
            PathTooLong,
        ),
        (
            "fatal: not a git repository (or any of the parent directories): .git",
            NotRepository,
        ),
        ("fatal: unexpected detail C:/private/repo", Unknown),
    ] {
        let failure = CheckoutProbeFailure::classify(diagnostic.as_bytes());
        assert_eq!(failure, expected);
        assert!(!failure.to_string().contains("C:/private/repo"));
    }
}
