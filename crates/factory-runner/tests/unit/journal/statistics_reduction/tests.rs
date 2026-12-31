use super::super::measurement_tests::{command, event};
use super::*;
#[test]
fn statistics_parallel_reduction_detects_changed_endpoints_and_retries_without_losing_either_operation(
) {
    let directory = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let journal = Journal::open(&directory.path().join("journal"), "http://test", runner).unwrap();
    let command = command(runner);
    let first = event(1, b"user\n", b"user\nfirst\n");
    let second = event(2, b"user\nfirst\n", b"user\nfirst\nsecond\n");
    let stale = prepare(&journal, &command, &[first.clone()]).unwrap();
    measure(&journal, &command, &[second]).unwrap();
    assert!(apply(&journal, &stale)
        .unwrap_err()
        .to_string()
        .contains("endpoints changed"));
    let (events, summaries) = measure(&journal, &command, &[first]).unwrap();
    assert_eq!(
        (events[0].files[0].added, events[0].files[0].removed),
        (1, 0)
    );
    assert_eq!((summaries[0].added, summaries[0].removed), (2, 0));
}
