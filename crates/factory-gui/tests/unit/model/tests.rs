use super::*;
#[test]
fn pages_are_scoped_and_time_is_safe() {
    assert_eq!(Page::Tasks.title(), "Intents");
    assert!(!timestamp(0).is_empty());
}
