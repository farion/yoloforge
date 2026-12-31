use super::*;
use serde_json::json;

fn timed_release() -> Release {
    Release {
        id: RequestId::new(),
        project: ProjectId::new(),
        runner: RunnerId::new(),
        status: Status::Running,
        cancel_requested: false,
        started_unix_ms: 10_000,
        finished_unix_ms: None,
        script: String::new(),
        checkout_commit: None,
        checkout_dirty: None,
        tag: None,
        attributes: Values::new(),
    }
}

#[test]
fn release_duration_is_fixed_at_the_first_terminal_transition() {
    for status in [Status::Succeeded, Status::Failed, Status::Cancelled] {
        let mut run = timed_release();
        assert_eq!(run.duration_ms(), None);
        run.finish(Status::Running, 11_000);
        assert_eq!(run.finished_unix_ms, None);
        run.finish(status, 3_671_999);
        assert_eq!(run.duration_ms(), Some(3_661_999));
        assert_eq!(run.duration_text().as_deref(), Some("1 h 1 min 1 s"));
        run.finish(Status::Failed, 9_000_000);
        assert_eq!(run.status, status);
        assert_eq!(run.finished_unix_ms, Some(3_671_999));
        let encoded = serde_json::to_value(&run).unwrap();
        let restored: Release = serde_json::from_value(encoded).unwrap();
        assert_eq!(restored.duration_ms(), run.duration_ms());
    }
}

#[test]
fn release_duration_handles_legacy_data_and_clock_boundaries() {
    let mut run = timed_release();
    let legacy = serde_json::to_value(&run).unwrap();
    assert!(legacy.get("finished_unix_ms").is_none());
    let mut restored: Release = serde_json::from_value(legacy).unwrap();
    restored.status = Status::Succeeded;
    assert_eq!(restored.duration_ms(), None);
    run.finish(Status::Succeeded, 9_000);
    assert_eq!(run.duration_text().as_deref(), Some("0 s"));
    run.finished_unix_ms = Some(9_000);
    assert_eq!(run.duration_ms(), None);
    for (elapsed, expected) in [
        (999, "0 s"),
        (59_000, "59 s"),
        (60_000, "1 min 0 s"),
        (3_600_000, "1 h 0 min 0 s"),
        (90_061_000, "25 h 1 min 1 s"),
    ] {
        run.finished_unix_ms = Some(run.started_unix_ms + elapsed);
        assert_eq!(run.duration_text().as_deref(), Some(expected));
    }
}

#[test]
fn release_repair_requires_an_explicit_product_failure_receipt() {
    for finish in [
        None,
        Some(Status::Running),
        Some(Status::Succeeded),
        Some(Status::Failed),
        Some(Status::Cancelled),
    ] {
        for failure in [
            None,
            Some(FailureKind::Infrastructure),
            Some(FailureKind::Product),
        ] {
            assert_eq!(
                FailureKind::permits_repair(finish, failure),
                finish == Some(Status::Failed) && failure == Some(FailureKind::Product)
            );
        }
    }
    assert_eq!(FailureKind::from_receipt("product\n"), FailureKind::Product);
    for receipt in [
        "",
        "infrastructure",
        "timeout",
        "401 credentials",
        "product failed",
        "network error",
    ] {
        assert_eq!(
            FailureKind::from_receipt(receipt),
            FailureKind::Infrastructure
        );
    }
    let legacy: Update =
        serde_json::from_value(json!({"log":"tests failed","finish":"failed","checkout":null}))
            .unwrap();
    assert!(!FailureKind::permits_repair(legacy.finish, legacy.failure));
}

#[test]
fn release_update_receipts_are_optional_for_older_runners() {
    let legacy = json!({"log":"old output","checkout":null,"finish":null});
    let old: Update = serde_json::from_value(legacy.clone()).unwrap();
    assert_eq!(old.report_id, None);
    assert_eq!(serde_json::to_value(old).unwrap(), legacy);
    let receipt = RequestId::new();
    let update = Update {
        report_id: Some(receipt),
        ..Default::default()
    };
    let restored: Update = serde_json::from_value(serde_json::to_value(update).unwrap()).unwrap();
    assert_eq!(restored.report_id, Some(receipt));
}

#[test]
fn project_release_manifest_remains_readable_by_the_deployed_factory() {
    let raw = include_str!("../../../../../.factory/release.json");
    let value: Value = serde_json::from_str(raw).unwrap();
    assert!(
        value.as_object().unwrap().keys().all(|key| [
            "runner_selection",
            "attributes",
            "inputs",
            "github_publish"
        ]
        .contains(&key.as_str())),
        "The upgrade must be launchable by the deployed 0.2.111 Factory and Laptop Runner"
    );
    serde_json::from_str::<Manifest>(raw)
        .unwrap()
        .validate()
        .unwrap();
}

#[test]
fn validates_schema_and_keeps_false_and_zero_as_values() {
    let mut manifest: Manifest = serde_json::from_value(json!({"attributes":[
        {"key":"PUSH","label":"Push","kind":"checkbox","required":true},
        {"key":"COUNT","label":"Count","kind":"number","default":0},
        {"key":"DEST","label":"Destination","kind":"choice","options":["test","prod"]}
    ]}))
    .unwrap();
    assert!(manifest.validate().is_ok());
    assert!(manifest.values(Values::new()).is_err());
    let values = manifest
        .values(Values::from([("PUSH".into(), json!(false))]))
        .unwrap();
    assert_eq!(
        values,
        Values::from([("PUSH".into(), json!(false)), ("COUNT".into(), json!(0))])
    );
    assert!(manifest
        .values(Values::from([("PUSH".into(), json!("false"))]))
        .is_err());
    manifest.attributes[2].default = Some(json!("other"));
    assert!(manifest.validate().is_err());
}
