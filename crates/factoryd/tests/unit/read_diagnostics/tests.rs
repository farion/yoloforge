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

#[test]
fn stateless_stream_wait_is_sql_time_without_inventing_additional_queries() {
    let _request=Request::new("stream",Instant::now());
    {let _span=span(Phase::Sql);}
    let before=ACTIVE.with(|active|{
        let active=active.borrow();
        let m=active.as_ref().unwrap();
        (m.sql_calls,m.sql_us)
    });
    sql_stream_wait(Duration::from_micros(1234));
    sql_stream_wait(Duration::from_micros(2345));
    ACTIVE.with(|active|{
        let active=active.borrow();
        let m=active.as_ref().unwrap();
        assert_eq!(m.sql_calls,before.0);
        assert_eq!(m.sql_us,before.1+3579);
    });
}
