use super::*;
#[test]
fn stateless_slow_reads_are_measured_without_verbose_logging_or_user_text() {
    assert!(!should_report(false,Duration::from_millis(249)));
    assert!(should_report(false,Duration::from_millis(250)));
    assert!(should_report(true,Duration::ZERO));
    let request=Request::new("desktop_view",Instant::now()).view("secret user input");
    assert_eq!(request.view,"other");
    {let _span=span(Phase::Page);}
    ACTIVE.with(|active|assert!(active.borrow().is_some()));
}
