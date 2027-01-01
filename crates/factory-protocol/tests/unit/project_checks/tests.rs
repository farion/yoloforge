use super::*;
#[test]
fn validation_start_admission_is_optional_and_cannot_fabricate_a_result() {
    let legacy = serde_json::json!({"offset":0,"log":"","exit_code":null,"script_error":false});
    let update: Update = serde_json::from_value(legacy.clone()).unwrap();
    assert!(!update.preparing && !update.script_started && update.lease_token.is_none());
    assert_eq!(serde_json::to_value(update).unwrap(), legacy);
    for preparing in [true, false] {
        let update = Update {
            preparing,
            script_started: !preparing,
            lease_token: Some(RequestId::new()),
            ..Default::default()
        };
        assert_eq!(update.state(), Ok("running"));
        for exit in [0, 1, 2, -1] {
            assert!(Update {
                exit_code: Some(exit),
                ..update.clone()
            }
            .state()
            .is_err());
        }
        assert!(Update {
            interrupted: true,
            ..update.clone()
        }
        .state()
        .is_err());
        assert!(Update {
            log: "output".into(),
            ..update.clone()
        }
        .state()
        .is_err());
    }
}
#[test]
fn validation_interruptions_never_fabricate_a_script_exit_status() {
    let interrupted = Update {
        interrupted: true,
        ..Default::default()
    };
    assert_eq!(interrupted.state(), Ok("interrupted"));
    for code in [0, 1, 2, -1] {
        assert!(Update {
            exit_code: Some(code),
            ..interrupted.clone()
        }
        .state()
        .is_err());
    }
    assert!(Update {
        script_error: true,
        ..interrupted.clone()
    }
    .state()
    .is_err());
    assert_eq!(Update::default().state(), Ok("running"));
    assert_eq!(
        Update {
            exit_code: Some(0),
            ..Default::default()
        }
        .state(),
        Ok("succeeded")
    );
    assert_eq!(
        Update {
            exit_code: Some(1),
            ..Default::default()
        }
        .state(),
        Ok("failed")
    );
    assert_eq!(
        Update {
            exit_code: Some(2),
            script_error: true,
            ..Default::default()
        }
        .state(),
        Ok("script_error")
    );
    let old = serde_json::json!({"offset":0,"log":"","exit_code":null,"script_error":false});
    assert!(!serde_json::from_value::<Update>(old).unwrap().interrupted);
    assert!(serde_json::to_value(Update::default())
        .unwrap()
        .get("interrupted")
        .is_none());
}
#[test]
fn engineer_owns_only_release_handoffs_without_an_integration() {
    use HandoffReason::*;
    let mut event = Handoff {
        sequence: 1,
        at_ms: 10,
        reason: EngineerRelease,
        release: Some(RequestId::new()),
        integration: None,
    };
    assert!(event.belongs_to_engineer());
    for reason in [
        ReleaseFailed,
        ScriptChanges,
        ScriptConflict,
        ValidationRetry,
        ProductRepair,
    ] {
        event.reason = reason;
        assert!(!event.belongs_to_engineer(), "{reason:?}");
    }
    event.reason = EngineerRelease;
    event.integration = Some(1);
    assert!(!event.belongs_to_engineer());
    event.integration = None;
    event.release = None;
    assert!(!event.belongs_to_engineer());
}

#[test]
fn chat_release_requests_require_an_explicit_typed_control_line() {
    assert!(release_request("Please create a release").is_none());
    assert!(release_request("`FACTORY_RELEASE_REQUEST:{}`").is_none());
    assert!(release_request("FACTORY_RELEASE_REQUEST:[]").is_none());
    let value = release_request("Ready\nFACTORY_RELEASE_REQUEST:{\"PUSH\":false}").unwrap();
    assert_eq!(value["PUSH"], false);
}
