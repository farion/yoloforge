#[test]
fn stateless_read_observations_retry_on_events_but_reuse_immutable_results() {
    assert!(due::<bool>(None));
    assert!(!due(Some(&Sample {
        value: Some(false),
        running: false
    })));
    assert!(due::<bool>(Some(&Sample {
        value: None,
        running: false
    })));
    assert_eq!(status::<bool>(None), ObservationStatus::Pending);
    assert_eq!(
        status::<bool>(Some(&Sample {
            value: None,
            running: true
        })),
        ObservationStatus::Running
    );
    assert!(!due::<bool>(Some(&Sample {
        value: None,
        running: true
    })));
}
