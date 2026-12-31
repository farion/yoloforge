#[test]
fn stateless_instance_presence_validates_all_distinct_commands_in_one_owner_scoped_lookup() {
    let runner = RunnerId::new();
    let mut ids = (0..512).map(|_| CommandId::new()).collect::<Vec<_>>();
    ids.extend_from_within(..);
    let calls = std::cell::Cell::new(0);
    validate_instance_command_owners(runner, &ids, |owner, ids| {
        calls.set(calls.get() + 1);
        assert_eq!(owner, runner);
        assert_eq!(ids.len(), 512);
        assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
        Ok(ids.len() as u64)
    })
    .unwrap();
    assert_eq!(calls.get(), 1);
    validate_instance_command_owners(runner, &[], |_, _| {
        panic!("Empty presence must not acquire a connection")
    })
    .unwrap();
    assert!(
        matches!(
            validate_instance_command_owners(runner, &ids, |_, ids| Ok(ids.len() as u64 - 1)),
            Err(StoreError::WorkConflict)
        ),
        "A missing or foreign command must reject the entire report"
    );
    assert!(
        matches!(
            validate_instance_command_owners(runner, &ids, |_, _| Err(StoreError::Internal)),
            Err(StoreError::Internal)
        ),
        "Read failures must not be accepted as valid ownership"
    );
    assert!(INSTANCE_COMMAND_OWNERS.contains("runner_id=$1 AND id=ANY($2::text[])"));
}
