use super::*;

#[test]
fn stateless_repeated_review_failures_back_off_without_abandoning_the_snapshot() {
    assert_eq!(
        [0, 1, 2, 3, 4, 5, u64::MAX].map(review_delay_ms),
        [15_000, 30_000, 60_000, 120_000, 240_000, 300_000, 300_000]
    );
}
