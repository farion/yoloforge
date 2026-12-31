use super::*;

#[test]
fn stateless_cleanup_fences_only_its_saved_cursor() {
    let planned = CleanupCursor {
        phase: 2,
        item: 4,
        after: 81,
    };
    assert_ne!(
        planned,
        CleanupCursor {
            after: 82,
            ..planned
        }
    );
    assert_ne!(
        planned,
        CleanupCursor {
            phase: 3,
            ..planned
        }
    );
    assert_ne!(planned, CleanupCursor { item: 5, ..planned });
}

#[test]
fn stateless_one_mutation_is_the_cleanup_yield_boundary() {
    assert!(Action::None.is_empty());
    for action in [
        Action::TicketInputs,
        Action::BlobChunk(42),
        Action::ResetBlob("command".into()),
        Action::Complete,
    ] {
        assert!(!action.is_empty());
    }
}
