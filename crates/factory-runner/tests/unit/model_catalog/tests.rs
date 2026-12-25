use super::*;

#[test]
fn unchanged_notifications_never_reload_the_catalog_and_changes_refresh_immediately() {
    let mut schedule=Schedule::new();
    assert_eq!(Schedule::interval(),Duration::from_secs(3600));
    let cursor=RequestId::new();
    schedule.observed(cursor);
    assert!(schedule.refresh_due<=Instant::now());
    schedule.refreshed(true);
    let due=schedule.refresh_due;
    for _ in 0..100 {schedule.observed(cursor);}
    assert_eq!(schedule.refresh_due,due,"Transport keepalives must not reload the model catalog");
    assert!(due>Instant::now()+Duration::from_secs(3590));
    schedule.observed(RequestId::new());
    assert!(schedule.refresh_due<=Instant::now(),"Provider changes must not wait for the hourly timer");
}

#[test]
fn only_a_concrete_refresh_error_uses_the_short_retry() {
    let mut schedule=Schedule::new();
    schedule.refreshed(false);
    assert!(schedule.refresh_due<=Instant::now()+Duration::from_secs(30));
    schedule.refreshed(true);
    assert!(schedule.refresh_due>Instant::now()+Duration::from_secs(3590));
}
