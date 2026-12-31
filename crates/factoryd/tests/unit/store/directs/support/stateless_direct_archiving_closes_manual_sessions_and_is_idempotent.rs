#[test]
fn stateless_direct_archiving_closes_manual_sessions_and_is_idempotent() {
    use DirectState::*;
    for state in [Open, Archiving, Archived] {
        assert_eq!(
            requested_archive_state(state, true, false).unwrap(),
            Archived
        );
    }
    assert!(requested_archive_state(Open, true, true).is_err());
    assert_eq!(
        requested_archive_state(Archiving, false, false).unwrap(),
        Open
    );
    assert_eq!(requested_archive_state(Open, false, false).unwrap(), Open);
    assert_eq!(
        requested_archive_state(Archived, false, false).unwrap(),
        Open
    );
    assert!(requested_archive_state(Archived, false, true).is_err());
}
