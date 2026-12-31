#[test]
fn stateless_late_observation_cannot_cross_project_head_or_target_identity() {
    let project = ProjectId::new();
    let mut cache = Observations::default();
    cache.distances.insert(
        (project, "head-old".into(), "copy".into()),
        Sample {
            value: Some(CommitDistance {
                ahead: 1,
                behind: 2,
            }),
            running: false,
        },
    );
    for key in [
        (project, "head-new", "copy"),
        (project, "head-old", "copy-new"),
        (ProjectId::new(), "head-old", "copy"),
    ] {
        assert_eq!(
            status(cache.distances.get(&(key.0, key.1.into(), key.2.into()))),
            ObservationStatus::Pending
        );
    }
    let same = cache
        .distances
        .get(&(project, "head-old".into(), "copy".into()));
    assert_eq!(status(same), ObservationStatus::Ready);
    assert!(!due(same));
}
