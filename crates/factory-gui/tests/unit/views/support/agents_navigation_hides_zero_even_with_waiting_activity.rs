#[test]
fn agents_navigation_hides_zero_even_with_waiting_activity() {
    let mut counts = factory_protocol::desktop_reads::NavigationCounts {
        working_agents: Some(0),
        activity_working: 2,
        activity_open: 3,
        ..Default::default()
    };
    assert_eq!(
        indexed_navigation_badges(&counts, Page::ProjectActivity),
        (vec![], String::new())
    );
    counts.working_agents = None; // Older servers only report the previous activity scope.
    assert_eq!(
        indexed_navigation_badges(&counts, Page::ProjectActivity).0,
        vec![(2, BLUE)]
    );
}
