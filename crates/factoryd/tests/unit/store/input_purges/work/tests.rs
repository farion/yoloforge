use super::*;

#[test]
fn stateless_deletion_plans_reject_changed_source_boundaries() {
    let planned=Boundary(42,81);
    assert_eq!(planned,Boundary(42,81));
    assert_ne!(planned,Boundary(43,81));
    assert_ne!(planned,Boundary(42,82));
}

#[test]
fn stateless_one_mutation_is_the_cleanup_yield_boundary() {
    assert!(Action::None.is_empty());
    for action in [Action::TicketInputs,Action::BlobChunk(42),Action::ResetBlob("command".into()),Action::Complete] {
        assert!(!action.is_empty());
    }
}
