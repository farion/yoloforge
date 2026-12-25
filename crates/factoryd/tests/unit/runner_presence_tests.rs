use super::*;

#[tokio::test]
async fn stateless_presence_body_keeps_its_lease_until_closed_or_dropped() {
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
    struct Guard(Arc<AtomicUsize>);
    impl Drop for Guard {fn drop(&mut self) {self.0.fetch_add(1,Ordering::SeqCst);}}
    let dropped=Arc::new(AtomicUsize::new(0));
    let mut stream=Box::pin(transport_events(Guard(dropped.clone()),std::future::pending()));
    assert!(stream.next().await.is_some());
    assert_eq!(dropped.load(Ordering::SeqCst),0);
    assert!(tokio::time::timeout(std::time::Duration::from_millis(20),stream.next()).await.is_err());
    assert_eq!(dropped.load(Ordering::SeqCst),0);
    drop(stream);
    assert_eq!(dropped.load(Ordering::SeqCst),1);
    let mut stream=Box::pin(transport_events(Guard(dropped.clone()),async {}));
    assert!(stream.next().await.is_some());
    assert_eq!(dropped.load(Ordering::SeqCst),1);
    assert!(stream.next().await.is_some());
    assert_eq!(dropped.load(Ordering::SeqCst),2);
}

#[test]
fn stateless_presence_disconnect_is_immediately_offline_without_intermediate_state() {
    let mut transport=Transport::default();
    assert!(!transport.disconnected()); // Older runners retain the lease fallback.
    transport.connect(1);
    assert!(!transport.disconnected());
    assert!(transport.disconnect(1));
    assert!(transport.disconnected());
    assert_eq!(runner_connection(transport.disconnected(),std::time::Duration::ZERO),ConnectionState::Unreachable);
    transport.connect(2);
    assert!(!transport.disconnected());
    assert_eq!(runner_connection(transport.disconnected(),std::time::Duration::ZERO),ConnectionState::Online);
}

#[test]
fn stateless_old_stream_drop_cannot_disconnect_its_replacement() {
    let mut transport=Transport::default();
    transport.connect(1);
    transport.connect(2);
    assert!(!transport.disconnect(1));
    assert!(!transport.disconnected());
    assert!(transport.disconnect(2));
    assert!(!transport.disconnect(2));
    transport.connect(3);
    assert!(!transport.disconnect(2));
    assert!(!transport.disconnected());
}

#[test]
fn stateless_runner_fallback_is_binary_and_spans_three_heartbeats() {
    for seconds in 0..180 {
        assert_eq!(ConnectionState::from_age(std::time::Duration::from_secs(seconds)),ConnectionState::Online);
    }
    for seconds in [180,181,300,3600] {
        assert_eq!(ConnectionState::from_age(std::time::Duration::from_secs(seconds)),ConnectionState::Unreachable);
    }
    assert_eq!(HEARTBEAT_INTERVAL.as_secs(),60);
    assert_eq!(RUNNER_LEASE_MS,180_000);
    let hardware=include_str!("../../src/store/scheduler.rs");
    assert!(hardware.contains("presence_online IS FALSE THEN 0"));
    assert!(hardware.contains("ready && connected,merger && connected"));
    let transitions=include_str!("../../src/store/scheduler/runner_recovery.rs");
    assert!(transitions.contains("automatic_runner_contacts.presence_generation<excluded.presence_generation"));
    assert!(transitions.contains("AND NOT excluded.presence_online"));
}
