use super::*;

#[test]
fn retry_is_staggered_bounded_and_resettable() {
    let mut retry = Retry::default();
    for seconds in [1, 2, 5, 10, 30, 60, 60, 60] {
        let delay = retry.delay(0);
        assert_eq!(delay, Duration::from_millis(seconds * 900));
    }
    retry.reset();
    assert_eq!(retry.delay(200), Duration::from_millis(1100));
    for _ in 0..100 {
        assert!(retry.delay(u32::MAX) <= Duration::from_secs(60));
    }
}
