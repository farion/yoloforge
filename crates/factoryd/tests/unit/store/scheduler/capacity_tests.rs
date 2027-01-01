use super::*;

#[test]
fn stateless_removed_intent_releases_capacity_even_after_memberships_are_removed() {
    assert!(!reserves_slot(false, false, true));
    assert!(!reserves_slot(true, false, true));
    assert!(reserves_slot(true, true, true));
    assert!(reserves_slot(false, false, false));
    assert!(!reserves_slot(true, false, false));

    let orphan = StreamId::new();
    let ready = StreamId::new();
    let slots = [(orphan, false, false, true), (ready, true, true, true)];
    let retained = || {
        slots
            .into_iter()
            .filter_map(|(id, linked, retained, origin)| {
                reserves_slot(linked, retained, origin).then_some(id)
            })
    };
    assert!(admission_for_slots(retained(), 2, None));
    assert!(!admission_for_slots(retained(), 1, None));
    assert!(!admission_for_slots(retained(), 1, Some(orphan)));
    assert!(admission_for_slots(retained(), 1, Some(ready)));
}

#[test]
fn stateless_empty_admission_never_calculates_capacity() {
    assert_eq!(
        capacity_for_pending_work::<usize>(false, || panic!(
            "No admission work must not calculate capacity"
        ))
        .unwrap(),
        None
    );
    assert_eq!(capacity_for_pending_work(true, || Ok(7)).unwrap(), Some(7));
    assert!(matches!(
        capacity_for_pending_work::<usize>(true, || Err(StoreError::Internal)),
        Err(StoreError::Internal)
    ));
    assert!(ADMISSION_NEEDED_SQL.contains("NOT t.draft"));
    assert!(ADMISSION_NEEDED_SQL.contains("'rework_queued'"));
    assert!(ADMISSION_NEEDED_SQL.contains("deleted_intents"));
}

#[test]
fn stateless_capacity_projection_has_no_clock_or_scheduler_poll_and_is_project_scoped() {
    let first = ProjectId::new();
    let other = ProjectId::new();
    let value = factory_protocol::ProjectCapacity {
        occupied: 2,
        waiting: 1,
        limit: 3,
    };
    let mut cache = BTreeMap::from([(other, value)]);
    let projection = BTreeMap::from([(first, value)]);
    assert!(publish_capacity(&mut cache, &[first, first], &projection));
    assert_eq!(cache.get(&first), Some(&value));
    assert!(!publish_capacity(&mut cache, &[first], &projection));
    assert!(publish_capacity(&mut cache, &[first], &BTreeMap::new()));
    assert_eq!(cache, BTreeMap::from([(other, value)]));
    assert!(crate::background::KINDS.contains(&"capacity"));
    assert_eq!(crate::background::parallelism("capacity"), 1);
}
