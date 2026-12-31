use super::*;

#[test]
fn native_catalog_is_disabled_by_default_and_only_addition_or_hourly_deadline_refreshes_it() {
    let mut schedule = NativeSchedule::default();
    assert!(!schedule.enabled);
    assert!(schedule.due.is_none());
    schedule.configured(false);
    assert!(schedule.due.is_none());
    schedule.configured(true);
    assert!(schedule.due.unwrap() <= Instant::now());
    schedule.refreshed();
    let due = schedule.due.unwrap();
    assert!(due > Instant::now() + Duration::from_secs(3590));
    for _ in 0..100 {
        schedule.configured(true);
    }
    assert_eq!(
        schedule.due,
        Some(due),
        "Other provider changes and heartbeat ticks must not refresh Claude"
    );
    schedule.configured(false);
    assert!(schedule.due.is_none());
    schedule.configured(true);
    assert!(
        schedule.due.unwrap() <= Instant::now(),
        "Adding Claude again must refresh immediately"
    );
}

#[test]
fn unchanged_notifications_never_reload_the_catalog_and_changes_refresh_immediately() {
    let mut schedule = Schedule::new();
    assert_eq!(Schedule::interval(), Duration::from_secs(3600));
    let cursor = RequestId::new();
    schedule.observed(cursor);
    assert!(schedule.refresh_due <= Instant::now());
    schedule.refreshed(true);
    let due = schedule.refresh_due;
    for _ in 0..100 {
        schedule.observed(cursor);
    }
    assert_eq!(
        schedule.refresh_due, due,
        "Transport keepalives must not reload the model catalog"
    );
    assert!(due > Instant::now() + Duration::from_secs(3590));
    schedule.observed(RequestId::new());
    assert!(
        schedule.refresh_due <= Instant::now(),
        "Provider changes must not wait for the hourly timer"
    );
}

#[test]
fn only_a_concrete_refresh_error_uses_the_short_retry() {
    let mut schedule = Schedule::new();
    schedule.refreshed(false);
    assert!(schedule.refresh_due <= Instant::now() + Duration::from_secs(30));
    schedule.refreshed(true);
    assert!(schedule.refresh_due > Instant::now() + Duration::from_secs(3590));
}
