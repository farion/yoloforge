use super::*;
use factory_protocol::desktop_reads::{DirectsAttention, OverviewAttention};

#[test]
fn stateless_cached_navigation_keeps_project_totals_and_independent_overview_selection() {
    let project = ProjectId::new();
    let other = ProjectId::new();
    let mut aggregates = Aggregates::default();
    aggregates.navigation.insert(
        project,
        NavigationCounts {
            project_id: project,
            intents: 7,
            drafts: 3,
            working_agents: Some(2),
            directs_attention: Some(DirectsAttention::NeedsInput),
            ..Default::default()
        },
    );
    aggregates.picker.insert(
        other,
        ProjectPickerEntry {
            overview_attention: Some(OverviewAttention::Blocked),
            overview_wait_yellow_at_ms: Some(42),
            ..Default::default()
        },
    );
    aggregates.all_attention = ProjectPickerEntry {
        overview_attention: Some(OverviewAttention::Working),
        ..Default::default()
    };
    let selected = aggregates.navigation(project, Some(other)).unwrap();
    assert_eq!(
        (selected.intents, selected.drafts, selected.working_agents),
        (7, 3, Some(2))
    );
    assert_eq!(
        selected.directs_attention,
        Some(DirectsAttention::NeedsInput)
    );
    assert_eq!(
        selected.overview_attention,
        Some(OverviewAttention::Blocked)
    );
    assert_eq!(selected.overview_wait_yellow_at_ms, Some(42));
    assert_eq!(
        aggregates
            .navigation(project, None)
            .unwrap()
            .overview_attention,
        Some(OverviewAttention::Working)
    );
    assert!(
        aggregates.navigation(other, None).is_none(),
        "Never fabricate totals for a missing observation"
    );
    assert_eq!(
        aggregates.navigation[&project].overview_attention, None,
        "Request selection never mutates the shared background snapshot"
    );
}
