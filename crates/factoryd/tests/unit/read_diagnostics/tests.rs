use super::*;

#[tokio::test]
async fn stateless_http_timing_preserves_stream_frames_and_length() {
    use http_body::Body as _;
    let timed = |inner| TimedBody {
        inner,
        started: Instant::now(),
        headers: Duration::ZERO,
        route: None,
        status: 200,
    };
    let fixed = timed(axum::body::Body::from("hello"));
    assert_eq!(fixed.size_hint().exact(), Some(5));
    let (send, receive) = tokio::sync::oneshot::channel::<bytes::Bytes>();
    let stream = futures_util::stream::once(receive);
    let mut body = timed(axum::body::Body::from_stream(stream));
    assert!(!body.is_end_stream());
    let frame = futures_util::future::poll_fn(|cx| std::pin::Pin::new(&mut body).poll_frame(cx));
    tokio::pin!(frame);
    assert!(futures_util::poll!(&mut frame).is_pending());
    send.send(bytes::Bytes::from_static(b"chunk")).unwrap();
    assert_eq!(frame.await.unwrap().unwrap().into_data().unwrap(), "chunk");
}
#[test]
fn stateless_slow_reads_are_measured_without_verbose_logging_or_user_text() {
    assert!(!should_report(false, Duration::from_millis(99)));
    assert!(should_report(false, Duration::from_millis(100)));
    assert!(should_report(true, Duration::ZERO));
    let request = Request::new("desktop_view", Instant::now()).view("secret user input");
    assert_eq!(request.view, "other");
    {
        let _span = span(Phase::Page);
    }
    ACTIVE.with(|active| assert!(active.borrow().is_some()));
}

#[test]
fn stateless_stream_wait_is_sql_time_without_inventing_additional_queries() {
    let _request = Request::new("stream", Instant::now());
    {
        let _span = span(Phase::Sql);
    }
    let before = ACTIVE.with(|active| {
        let active = active.borrow();
        let m = active.as_ref().unwrap();
        (m.sql_calls, m.sql_us)
    });
    sql_stream_wait(Duration::from_micros(1234));
    sql_stream_wait(Duration::from_micros(2345));
    ACTIVE.with(|active| {
        let active = active.borrow();
        let m = active.as_ref().unwrap();
        assert_eq!(m.sql_calls, before.0);
        assert_eq!(m.sql_us, before.1 + 3579);
    });
}
