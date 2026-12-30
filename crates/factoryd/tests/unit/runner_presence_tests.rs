use super::*;

impl Transport {
    pub(crate) fn simulate_connection(&mut self,online:bool) {
        if online {self.connect(1);} else {assert!(self.disconnect(1));}
    }
}

#[tokio::test]
async fn stateless_presence_reconnect_keeps_fresh_runner_online_but_rejects_stale_or_departed_registrations() {
    let runner=RunnerId::new();
    let registration=RegistrationId::new();
    let mut transport=Transport::default();
    transport.connect(1);
    transport.disconnect(1);
    let mut registry=Registry::default();
    registry.entries.insert(runner,Entry {
        presence:transport,input:RegisterRunner {
            id:runner,instance_id:InstanceId::new(),name:"Laptop".into(),
            location:RunnerLocation::Local,version:"test".into(),
            opencode:OpenCodeStatus::NotConfigured,capabilities:vec![],
        },
        registration,seen:Instant::now(),departed:false,unix_ms:0,registered_unix_ms:0,
        issues:vec![],resources:None,claude_usage:None,ip:None,ping_ms:None,
        sync_activity:Default::default(),checkout_verification:Default::default(),
        sync_storage:Default::default(),
    });
    let registry=tokio::sync::RwLock::new(registry);
    let mut headers=HeaderMap::new();
    headers.insert(RUNNER_HEADER,registration.to_string().parse().unwrap());
    let guard=current_runner_registration(&registry,runner,&headers).await.unwrap_or_else(|_|panic!("Presence must reconnect while offline"));
    assert_eq!(guard.entries[&runner].connection(),ConnectionState::Online);
    drop(guard);
    {
        let mut registry=registry.write().await;
        let entry=registry.entries.get_mut(&runner).unwrap();
        entry.seen=Instant::now()-UNREACHABLE_AFTER;
        assert_eq!(entry.connection(),ConnectionState::Unreachable,"Missing life signs still expire normally");
        entry.seen=Instant::now();
        assert_eq!(entry.connection(),ConnectionState::Online,"A fresh heartbeat restores liveness even without SSE");
    }
    registry.write().await.entries.get_mut(&runner).unwrap().presence.connect(2);
    let guard=current_runner_registration(&registry,runner,&headers).await.unwrap_or_else(|_|panic!("Current connection"));
    assert_eq!(guard.entries[&runner].connection(),ConnectionState::Online);
    drop(guard);
    headers.insert(RUNNER_HEADER,RegistrationId::new().to_string().parse().unwrap());
    assert!(current_runner_registration(&registry,runner,&headers).await.is_err());
    headers.remove(RUNNER_HEADER);
    assert!(current_runner_registration(&registry,runner,&headers).await.is_err());
    headers.insert(RUNNER_HEADER,registration.to_string().parse().unwrap());
    registry.write().await.entries.get_mut(&runner).unwrap().departed=true;
    assert!(current_runner_registration(&registry,runner,&headers).await.is_err());
    let route=include_str!("../../src/runner_presence.rs");
    assert!(route.contains("current_runner_registration(&app.registry,runner,&headers)"));
    let work=include_str!("../../src/work_routes.rs").split("pub(super) async fn current_runner_registration").next().unwrap();
    let access=work.split("pub(super) async fn runner_access").nth(1).unwrap();
    assert!(access.contains("current_runner_registration(&app.registry,id,headers).await"));
    assert!(!access.contains("RegistrationExpired"),
        "Transport availability must not revoke a current authenticated registration");
    assert!(!access.contains(".connection()"),
        "The scheduler and runner readiness gate new work, not registration authentication");
}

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
fn stateless_replacement_is_visible_only_while_registration_is_retrying() {
    let mut transport=Transport::default();
    transport.connect(1);
    transport.disconnect(1);
    assert!(!transport.starting());
    transport.replacement_attempt();
    assert!(transport.starting());
    transport.replacement_attempt=Some(Instant::now()-std::time::Duration::from_secs(15));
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
    let mut transport=Transport::default();
    assert!(!transport.disconnected()); // Older runners retain the lease fallback.
    transport.connect(1);
    assert!(!transport.disconnected());
    assert!(transport.disconnect(1));
    assert!(transport.disconnected());
    // Transport state is diagnostic only. An explicit departure or expired
    // heartbeat lease, not an individual stream, determines availability.
    for (departed,age,expected) in [
        (false,std::time::Duration::ZERO,ConnectionState::Online),
        (false,HEARTBEAT_INTERVAL,ConnectionState::Online),
        (false,UNREACHABLE_AFTER,ConnectionState::Unreachable),
        (true,std::time::Duration::ZERO,ConnectionState::Unreachable),
    ] {
        assert_eq!(runner_connection(departed,age),expected);
    }
    transport.connect(2);
    assert!(!transport.disconnected());
    assert_eq!(runner_connection(false,std::time::Duration::ZERO),ConnectionState::Online);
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
    let observe=hardware.split("pub(crate) fn observe_runner_hardware").nth(1).unwrap();
    assert!(observe.contains("DO UPDATE SET seen_ms=excluded.seen_ms"));
    assert!(!observe.contains("presence_online"),"A fresh heartbeat must restore scheduler capacity without SSE");
    let entry=include_str!("../../src/lib.rs").split("fn connection(&self)").nth(1).unwrap()
        .split("fn view(").next().unwrap();
    assert!(!entry.contains("presence.disconnected()"));
    let transitions=include_str!("../../src/store/scheduler/runner_recovery.rs");
    assert!(transitions.contains("automatic_runner_contacts.presence_generation<excluded.presence_generation"));
    assert!(transitions.contains("AND NOT excluded.presence_online"));
    let transport=transitions.split("pub(crate) fn depart_runner").next().unwrap();
    assert!(transport.contains("ELSE automatic_runner_contacts.seen_ms END"));
    assert!(!transport.contains("DELETE FROM live_automatic_runners"));
    assert!(!transport.contains("DELETE FROM factory_merger_workers"));
    assert!(!transport.contains("\"runner.connection\""));
    let depart=transitions.split("pub(crate) fn depart_runner").nth(1).unwrap()
        .split("pub(crate) fn reconcile_project_runner").next().unwrap();
    assert!(depart.contains("SET seen_ms=0"));
    assert!(depart.contains("DELETE FROM live_automatic_runners"));
    assert!(depart.contains("DELETE FROM factory_merger_workers"));
}
