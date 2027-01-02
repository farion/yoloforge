#[test]
fn stateless_native_git_http_reuses_device_and_runner_identity_boundaries() {
    let runner = RunnerId::new();
    let project = ProjectId::new();
    let own = Principal {
        role: DeviceRole::Runner,
        runner_id: Some(runner),
        device_id: None,
    };
    for service in ["info/refs", "git-upload-pack", "git-receive-pack"] {
        let runner_path = format!("/v1/runners/{runner}/git/{project}/{service}");
        let desktop_path = format!("/v1/projects/{project}/git/{service}");
        assert!(own.allows(&runner_path));
        assert!(!own.allows(&desktop_path));
        let other = Principal {
            role: DeviceRole::Runner,
            runner_id: Some(RunnerId::new()),
            device_id: None,
        };
        assert!(!other.allows(&runner_path));
        let operator = Principal {
            role: DeviceRole::Operator,
            runner_id: None,
            device_id: None,
        };
        assert!(operator.allows(&desktop_path));
        assert!(!operator.allows(&runner_path));
    }
}

#[test]
fn stateless_runner_checkout_submission_and_remote_manual_admission_are_separately_scoped() {
    let runner = RunnerId::new();
    let project = ProjectId::new();
    let remote = format!("/v1/projects/{project}/runner-checkouts/{runner}/integrate");
    let upload = format!("/v1/runners/{runner}/sync/{project}/checkout/integrate");
    for role in [DeviceRole::Admin, DeviceRole::Operator, DeviceRole::Runner] {
        let principal = Principal {
            role,
            runner_id: Some(runner),
            device_id: None,
        };
        assert_eq!(principal.allows(&remote), role != DeviceRole::Runner);
        assert_eq!(principal.allows(&upload), role != DeviceRole::Operator);
    }
    let other = Principal {
        role: DeviceRole::Runner,
        runner_id: Some(RunnerId::new()),
        device_id: None,
    };
    assert!(!other.allows(&upload));
}
use super::*;

#[test]
fn stateless_intent_mcp_selection_keeps_existing_client_authorization() {
    let path = format!("/v1/tasks/{}/mcps", TicketId::new());
    for role in [DeviceRole::Admin, DeviceRole::Operator, DeviceRole::Runner] {
        let principal = Principal {
            role,
            runner_id: Some(RunnerId::new()),
            device_id: None,
        };
        assert_eq!(principal.allows(&path), role != DeviceRole::Runner);
    }
}

#[test]
fn stateless_release_result_access_is_scoped_to_the_original_runner() {
    let runner = RunnerId::new();
    let other = RunnerId::new();
    let principal = Principal {
        role: DeviceRole::Runner,
        runner_id: Some(runner),
        device_id: None,
    };
    for suffix in ["returns".to_owned(), format!("{}/return", RequestId::new())] {
        assert!(principal.allows(&format!("/v1/runners/{runner}/releases/{suffix}")));
        assert!(!principal.allows(&format!("/v1/runners/{other}/releases/{suffix}")));
    }
    assert!(!principal.allows("/v1/projects/other/integrations"));
}

#[test]
fn stateless_local_copy_removal_is_operator_management_not_runner_access() {
    let path = format!(
        "/v1/projects/{}/local-targets/{}",
        ProjectId::new(),
        RequestId::new()
    );
    for role in [DeviceRole::Admin, DeviceRole::Operator, DeviceRole::Runner] {
        let principal = Principal {
            role,
            runner_id: Some(RunnerId::new()),
            device_id: None,
        };
        assert_eq!(principal.allows(&path), role != DeviceRole::Runner);
    }
}

#[test]
fn stateless_provider_usage_is_a_client_read_not_a_runner_or_credential_export() {
    for role in [DeviceRole::Admin, DeviceRole::Operator, DeviceRole::Runner] {
        let principal = Principal {
            role,
            runner_id: Some(RunnerId::new()),
            device_id: None,
        };
        assert_eq!(
            principal.allows("/v1/models/usage"),
            role != DeviceRole::Runner
        );
    }
}

#[test]
fn stateless_runner_work_status_keeps_desktop_and_runner_permissions_separate() {
    let runner = RunnerId::new();
    let read = format!("/v1/desktop/runners/{runner}/work-status");
    let management = format!("/v1/runners/{runner}/restart");
    for role in [DeviceRole::Admin, DeviceRole::Operator, DeviceRole::Runner] {
        let principal = Principal {
            role,
            runner_id: Some(runner),
            device_id: None,
        };
        assert_eq!(principal.allows(&read), role != DeviceRole::Runner);
        if role == DeviceRole::Operator {
            assert!(
                !principal.allows(&management),
                "The new read must not grant runner management"
            );
        }
    }
}

#[test]
fn stateless_device_authentication_denies_revoked_or_unavailable_credentials() {
    let id = DeviceId::new();
    let mut principal = Principal {
        role: DeviceRole::Runner,
        runner_id: Some(RunnerId::new()),
        device_id: Some(id),
    };
    assert!(principal.active_with(|requested| {
        assert_eq!(requested, id);
        Ok(true)
    }));
    assert!(!principal.active_with(|_| Ok(false)));
    assert!(!principal.active_with(|_| Err(StoreError::Internal)));
    principal.device_id = None;
    assert!(principal.active_with(|_| panic!("No device lookup for server authentication")));
}
