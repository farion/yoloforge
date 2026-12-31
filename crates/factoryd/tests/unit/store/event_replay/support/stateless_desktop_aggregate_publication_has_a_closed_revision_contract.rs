#[test]
fn stateless_desktop_aggregate_publication_has_a_closed_revision_contract() {
    let value = serde_json::to_value(factory_core::Revision(7)).unwrap();
    assert_eq!(
        event_variant("desktop.aggregates", &value).unwrap(),
        "Revision"
    );
    validate_event_identity("desktop.aggregates", "desktop", &value).unwrap();
}
