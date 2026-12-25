use super::*;

#[test]
fn stateless_empty_admission_never_calculates_capacity() {
    assert_eq!(capacity_for_pending_work::<usize>(false,||panic!("No admission work must not calculate capacity")).unwrap(),None);
    assert_eq!(capacity_for_pending_work(true,||Ok(7)).unwrap(),Some(7));
    assert!(matches!(capacity_for_pending_work::<usize>(true,||Err(StoreError::Internal)),Err(StoreError::Internal)));
    assert!(ADMISSION_NEEDED_SQL.contains("NOT t.draft"));
    assert!(ADMISSION_NEEDED_SQL.contains("'rework_queued'"));
    assert!(ADMISSION_NEEDED_SQL.contains("deleted_intents"));
}

#[test]
fn stateless_capacity_projection_has_no_clock_or_scheduler_poll_and_is_project_scoped() {
    let tick=include_str!("../../../../src/store/scheduler/tick.rs");
    assert!(!tick.contains("cache.capacity"));
    assert!(!tick.contains("refresh_capacity_projects"));
    let projection=include_str!("../../../../src/store/scheduler/capacity.rs");
    assert!(projection.contains("WHERE p.id=ANY($1::text[])"));
    assert!(!projection.contains("tokio::time"));
    assert!(!projection.contains("Instant"));
    let background=include_str!("../../../../src/background.rs");
    assert!(background.contains("\"capacity\"=>self.refresh_capacity_projects"));
}
