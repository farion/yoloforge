use super::*;

impl Transport {
    pub(crate) fn simulate_connection(&mut self, online: bool) {
        if online {
            self.connect(1);
        } else {
            assert!(self.disconnect(1));
        }
    }
}

#[tokio::test]
async fn stateless_presence_reconnect_keeps_fresh_runner_online_but_rejects_stale_or_departed_registrations(
) {
    let (mut registry, input, registration) = crate::runner_registry_tests::fixture();
    let runner = input.id;
    let transport = &mut registry.entries.get_mut(&runner).unwrap().presence;
    transport.connect(1);
    transport.disconnect(1);
    let registry = tokio::sync::RwLock::new(registry);
    let mut headers = HeaderMap::new();
    headers.insert(RUNNER_HEADER, registration.to_string().parse().unwrap());
    let guard = current_runner_registration(&registry, runner, &headers)
        .await
        .unwrap_or_else(|_| panic!("Presence must reconnect while offline"));
    assert_eq!(guard.entries[&runner].connection(), ConnectionState::Online);
    drop(guard);
    {
        let registry_lock = &registry;
        let mut registry = registry.write().await;
        let entry = registry.entries.get_mut(&runner).unwrap();
        entry.seen = Instant::now() - UNREACHABLE_AFTER;
        assert_eq!(
            entry.connection(),
            ConnectionState::Unreachable,
            "Missing life signs still expire normally"
        );
        drop(registry);
        let guard = current_runner_registration(&registry_lock, runner, &headers)
            .await
            .unwrap_or_else(|_| panic!("Lease expiry must not revoke registration"));
        drop(guard);
        let mut registry = registry_lock.try_write().unwrap();
        let entry = registry.entries.get_mut(&runner).unwrap();
        entry.seen = Instant::now();
        assert_eq!(
            entry.connection(),
            ConnectionState::Online,
            "A fresh heartbeat restores liveness even without SSE"
        );
    }
    registry
        .write()
        .await
        .entries
        .get_mut(&runner)
        .unwrap()
        .presence
        .connect(2);
    let guard = current_runner_registration(&registry, runner, &headers)
        .await
        .unwrap_or_else(|_| panic!("Current connection"));
    assert_eq!(guard.entries[&runner].connection(), ConnectionState::Online);
    drop(guard);
    headers.insert(
        RUNNER_HEADER,
        RegistrationId::new().to_string().parse().unwrap(),
    );
    assert!(current_runner_registration(&registry, runner, &headers)
        .await
        .is_err());
    headers.remove(RUNNER_HEADER);
    assert!(current_runner_registration(&registry, runner, &headers)
        .await
        .is_err());
    headers.insert(RUNNER_HEADER, registration.to_string().parse().unwrap());
    registry
        .write()
        .await
        .entries
        .get_mut(&runner)
        .unwrap()
        .departed = true;
    assert!(current_runner_registration(&registry, runner, &headers)
        .await
        .is_err());
}

#[tokio::test]
async fn stateless_presence_body_keeps_its_lease_until_closed_or_dropped() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    struct Guard(Arc<AtomicUsize>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let dropped = Arc::new(AtomicUsize::new(0));
    let mut stream = Box::pin(transport_events(
        Guard(dropped.clone()),
        std::future::pending(),
    ));
    assert!(stream.next().await.is_some());
    assert_eq!(dropped.load(Ordering::SeqCst), 0);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(20), stream.next())
            .await
            .is_err()
    );
    assert_eq!(dropped.load(Ordering::SeqCst), 0);
    drop(stream);
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    let mut stream = Box::pin(transport_events(Guard(dropped.clone()), async {}));
    assert!(stream.next().await.is_some());
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    assert!(stream.next().await.is_some());
    assert_eq!(dropped.load(Ordering::SeqCst), 2);
}

#[test]
fn stateless_replacement_is_visible_only_while_registration_is_retrying() {
    let mut transport = Transport::default();
    transport.connect(1);
    transport.disconnect(1);
    assert!(!transport.starting());
    transport.replacement_attempt();
    assert!(transport.starting());
    transport.replacement_attempt = Some(Instant::now() - std::time::Duration::from_secs(15));
    assert!(!transport.starting());
    assert!(transport.startup_error().is_some());
    transport.replacement_attempt();
    transport.connect(2);
    assert!(!transport.starting());
    transport.disconnect(2);
    assert!(transport.startup_error().is_none());
}

#[test]
fn stateless_presence_disconnect_does_not_override_heartbeat_liveness() {
    let mut transport = Transport::default();
    assert!(!transport.disconnected()); // Older runners retain the lease fallback.
    transport.connect(1);
    assert!(!transport.disconnected());
    assert!(transport.disconnect(1));
    assert!(transport.disconnected());
    // Transport state is diagnostic only. An explicit departure or expired
    // heartbeat lease, not an individual stream, determines availability.
    for (departed, age, expected) in [
        (false, std::time::Duration::ZERO, ConnectionState::Online),
        (false, HEARTBEAT_INTERVAL, ConnectionState::Online),
        (false, UNREACHABLE_AFTER, ConnectionState::Unreachable),
        (
            true,
            std::time::Duration::ZERO,
            ConnectionState::Unreachable,
        ),
    ] {
        assert_eq!(runner_connection(departed, age), expected);
    }
    transport.connect(2);
    assert!(!transport.disconnected());
    assert_eq!(
        runner_connection(false, std::time::Duration::ZERO),
        ConnectionState::Online
    );
}

#[test]
fn stateless_old_stream_drop_cannot_disconnect_its_replacement() {
    let mut transport = Transport::default();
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
        assert_eq!(
            ConnectionState::from_age(std::time::Duration::from_secs(seconds)),
            ConnectionState::Online
        );
    }
    for seconds in [180, 181, 300, 3600] {
        assert_eq!(
            ConnectionState::from_age(std::time::Duration::from_secs(seconds)),
            ConnectionState::Unreachable
        );
    }
    assert_eq!(HEARTBEAT_INTERVAL.as_secs(), 60);
    assert_eq!(RUNNER_LEASE_MS, 180_000);
    let (mut registry, input, _) = crate::runner_registry_tests::fixture();
    let entry = registry.entries.get_mut(&input.id).unwrap();
    entry.presence.simulate_connection(true);
    entry.presence.simulate_connection(false);
    assert_eq!(
        entry.view(input.id, None).connection,
        ConnectionState::Online
    );
    entry.departed = true;
    assert_eq!(
        entry.view(input.id, None).connection,
        ConnectionState::Unreachable
    );
}
