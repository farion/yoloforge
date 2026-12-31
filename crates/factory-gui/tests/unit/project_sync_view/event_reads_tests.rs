use super::*;

#[test]
fn sync_details_ignore_unrelated_events_and_fall_back_for_legacy_snapshots() {
    let project = ProjectId::new();
    let mut counts = factory_protocol::desktop_reads::NavigationCounts {
        project_id: project,
        sync_revision: Some(42),
        ..Default::default()
    };
    assert_eq!(
        sync_cursor(project, Some(&counts), 100),
        sync_cursor(project, Some(&counts), 105)
    );
    counts.sync_revision = Some(43);
    assert_eq!(sync_cursor(project, Some(&counts), 105), 43);
    assert_eq!(sync_cursor(ProjectId::new(), Some(&counts), 105), 105);
    counts.sync_revision = None;
    assert_eq!(sync_cursor(project, Some(&counts), 106), 106);
}

#[test]
fn successful_sync_status_waits_for_a_changed_source_or_view_not_a_timer() {
    let now = Instant::now();
    let mut read = StatusRead {
        polled: Some(now),
        source: Some((10, false)),
        ..Default::default()
    };
    assert_eq!(
        read.read_delay((10, false), now + Duration::from_secs(3600)),
        None
    );
    assert_eq!(read.read_delay((11, false), now), Some(Duration::ZERO));
    assert_eq!(read.read_delay((10, true), now), Some(Duration::ZERO));
    read.loading = true;
    assert_eq!(read.read_delay((11, true), now), None);
    read.loading = false;
    read.failed = true;
    assert_eq!(
        read.read_delay((10, false), now),
        Some(DETAIL_POLL_INTERVAL)
    );
    assert_eq!(
        read.read_delay((10, false), now + DETAIL_POLL_INTERVAL),
        Some(Duration::ZERO)
    );
}

#[test]
fn successful_sync_details_wait_for_changes_and_preserve_inflight_invalidations() {
    let now = Instant::now();
    let mut details = Details {
        polled: Some(now),
        ..Default::default()
    };
    assert_eq!(details.poll_delay(now + Duration::from_secs(3600)), None);
    details.refresh = true;
    assert_eq!(details.poll_delay(now), Some(Duration::ZERO));
    details.loading = true;
    assert_eq!(details.poll_delay(now), None);
    details.loading = false;
    assert_eq!(details.poll_delay(now), Some(Duration::ZERO));
    details.refresh = false;
    details.targets_error = Some("HTTP 503".into());
    assert_eq!(details.poll_delay(now), Some(DETAIL_POLL_INTERVAL));
}
