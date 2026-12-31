#[test]
fn checkout_deadline_is_optional_for_old_clients_and_round_trips_for_new_clients() {
    let legacy = serde_json::json!({"name":"Desktop","path":"/checkout","commit":null,"phase":"local_changes"});
    let mut report: super::TargetReport = serde_json::from_value(legacy.clone()).unwrap();
    assert_eq!(report.auto_submit_at_ms, None);
    assert_eq!(serde_json::to_value(&report).unwrap(), legacy);
    report.auto_submit_at_ms = Some(301000);
    let encoded = serde_json::to_value(&report).unwrap();
    let decoded: super::TargetReport = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(decoded.auto_submit_at_ms, Some(301000));
    let mut target = encoded;
    target["desktop"] = serde_json::json!(factory_core::RequestId::new());
    target["seen_ms"] = serde_json::json!(1000);
    let decoded: super::LocalTarget = serde_json::from_value(target).unwrap();
    assert_eq!(decoded.auto_submit_at_ms, Some(301000));
}

use super::*;

#[test]
fn sync_card_metadata_is_optional_for_older_factories() {
    let view: StatusView = serde_json::from_value(serde_json::json!({
        "boot_id": factory_core::BootId::new(), "state": null, "runners": []
    }))
    .unwrap();
    let page: TargetPage = serde_json::from_value(serde_json::json!({
        "entries": [{"desktop": RequestId::new(), "name": "Client", "path": "/checkout",
            "phase": "waiting", "seen_ms": 1}]
    }))
    .unwrap();
    assert!(view.comparison.is_none());
    assert!(view.copies.is_none());
    assert!(view.delays.is_empty());
    assert!(serde_json::to_value(&view).unwrap().get("delays").is_none());
    assert!(page.comparison.is_none());
    assert!(page.entries[0].operating_system.is_none());
    assert!(page.entries[0].connected.is_none());
    assert!(page.entries[0].error.is_none());
}

#[test]
fn sync_delays_round_trip_concrete_causes_and_optional_retry_and_owner() {
    let command = CommandId::new();
    let mut view: StatusView = serde_json::from_value(serde_json::json!({
        "boot_id": factory_core::BootId::new(), "state": null, "runners": []
    }))
    .unwrap();
    view.delays = vec![
        SyncDelay {
            source: "desktop/device-a".into(),
            integration: 42,
            command: Some(command),
            blocker: "Factory-Git-Aktion fetch: Verbindung zurückgesetzt.".into(),
            retry_at_ms: Some(12_000),
        },
        SyncDelay {
            source: "personal/device-b".into(),
            integration: 43,
            command: None,
            blocker: "Das Projekt ist pausiert.".into(),
            retry_at_ms: None,
        },
    ];
    let encoded = serde_json::to_value(&view).unwrap();
    let decoded: StatusView = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded.delays, view.delays);
}

#[test]
fn sync_transport_presence_round_trips_independently_of_git_report_time() {
    let view: StatusView = serde_json::from_value(serde_json::json!({
        "boot_id":factory_core::BootId::new(),"state":null,"runners":[],
        "copies":{"entries":[{"desktop":RequestId::new(),"name":"Desktop","path":"/checkout",
            "phase":"current","seen_ms":1,"connected":true}],"next":null}
    }))
    .unwrap();
    let encoded = serde_json::to_value(&view).unwrap();
    let copy = &encoded["copies"]["entries"][0];
    assert_eq!(copy["seen_ms"], 1);
    assert_eq!(copy["connected"], true);
}

#[test]
fn maximum_target_page_stays_below_uncompressed_desktop_limit() {
    let page = TargetPage {
        entries: (0..TARGET_PAGE_SIZE)
            .map(|_| LocalTarget {
                error: None,
                connected: None,
                auto_submit_at_ms: None,
                desktop: RequestId::new(),
                name: "\\".repeat(240),
                path: "\\".repeat(4096),
                commit: Some("a".repeat(64)),
                phase: TargetPhase::LocalChanges,
                seen_ms: u64::MAX,
                operating_system: None,
            })
            .collect(),
        next: Some(RequestId::new().to_string()),
        comparison: None,
    };
    assert!(serde_json::to_vec(&page).unwrap().len() < crate::desktop_reads::RESPONSE_LIMIT);
}

#[test]
fn sync_activity_is_optional_bounded_metadata_not_a_history() {
    let empty = serde_json::to_value(State::default()).unwrap();
    assert!(empty.get("integration").is_none());
    assert!(empty.get("local_targets").is_none());
    let state = State {
        integration: IntegrationActivity {
            waiting: 100_000,
            working: true,
            blocked: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let bytes = serde_json::to_vec(&state).unwrap();
    assert!(bytes.len() < 1000);
    assert_eq!(serde_json::from_slice::<State>(&bytes).unwrap(), state);
    let legacy: PersonalSubmission =
        serde_json::from_value(serde_json::json!({"oid":"a".repeat(40),"runner":RunnerId::new()}))
            .unwrap();
    assert!(legacy.runner.is_some() && legacy.desktop.is_none());
}

#[test]
fn local_target_activity_separates_local_changes_from_failures() {
    let legacy: LocalTargetActivity = serde_json::from_value(serde_json::json!({
        "waiting": 1, "working": false, "blocked": true,
    }))
    .unwrap();
    assert!(legacy.blocked && !legacy.local_changes);
    // Even a dirty copy at the same commit needs attention.
    let state = State {
        local_targets: LocalTargetActivity {
            local_changes: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let encoded = serde_json::to_value(&state).unwrap();
    assert_eq!(encoded["local_targets"]["local_changes"], true);
    assert_eq!(serde_json::from_value::<State>(encoded).unwrap(), state);
}

#[test]
fn existing_sync_payloads_remain_readable_without_error_fields() {
    let state: State = serde_json::from_value(serde_json::json!({
        "head": null, "conflict": [], "revision": 0, "bootstrap_ms": 0,
        "observed": {}, "replace": {},
    }))
    .unwrap();
    assert!(state.blocked.is_empty());
    let input: Input = serde_json::from_value(serde_json::json!({
        "registration": RegistrationId::new(), "source": "cache", "oid": "a".repeat(40),
    }))
    .unwrap();
    assert!(input.error.is_none());
    assert!(serde_json::to_value(state)
        .unwrap()
        .get("blocked")
        .is_none());
    assert!(serde_json::to_value(input).unwrap().get("error").is_none());
}

#[test]
fn checkout_blockers_round_trip_with_the_project_revision() {
    let state = State {
        head: Some("a".repeat(40)),
        revision: 12,
        blocked: [(
            "runner".into(),
            "Commit local changes; retry is automatic".into(),
        )]
        .into(),
        ..Default::default()
    };
    assert_eq!(
        serde_json::from_value::<State>(serde_json::to_value(&state).unwrap()).unwrap(),
        state
    );
}
