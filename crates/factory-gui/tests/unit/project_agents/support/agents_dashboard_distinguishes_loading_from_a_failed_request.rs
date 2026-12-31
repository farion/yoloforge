#[test]
fn agents_dashboard_distinguishes_loading_from_a_failed_request() {
    let mut view = View::default();
    assert_eq!(loading_status(&view, true), crate::tr!("Wird geladen …"));
    assert_eq!(loading_status(&view, false), crate::tr!("Offline"));
    view.error = Some("HTTP 404".into());
    assert_eq!(
        loading_status(&view, true),
        crate::tr!("Agenten konnten nicht geladen werden.")
    );
}
