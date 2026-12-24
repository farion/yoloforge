use super::*;
#[derive(Clone)]
pub(super) struct Principal {
    pub role: DeviceRole,
    pub runner_id: Option<RunnerId>,
    pub device_id: Option<DeviceId>,
}
impl Principal {
    pub fn allows(&self, path: &str) -> bool {
        match self.role {
            DeviceRole::Admin => true,
            DeviceRole::Operator => {
                !path.starts_with("/v1/devices") && !path.starts_with("/v1/runners")
            }
            DeviceRole::Runner => {
                path == "/v1/runners/register"
                    || self
                        .runner_id
                        .is_some_and(|id| path.starts_with(&format!("/v1/runners/{id}/")))
            }
        }
    }
    pub fn active(&self, store: &Store) -> bool {
        self.device_id.is_none_or(|id| {
            store
                .devices()
                .is_ok_and(|devices| devices.iter().any(|d| d.id == id && !d.revoked))
        })
    }
}

#[cfg(test)]
mod scoped_read_tests {
    #[test]
    fn stateless_native_git_http_reuses_device_and_runner_identity_boundaries() {
        let runner=RunnerId::new();let project=ProjectId::new();
        let own=Principal {role:DeviceRole::Runner,runner_id:Some(runner),device_id:None};
        for service in ["info/refs","git-upload-pack","git-receive-pack"] {
            let runner_path=format!("/v1/runners/{runner}/git/{project}/{service}");
            let desktop_path=format!("/v1/projects/{project}/git/{service}");
            assert!(own.allows(&runner_path));
            assert!(!own.allows(&desktop_path));
            let other=Principal {role:DeviceRole::Runner,runner_id:Some(RunnerId::new()),device_id:None};
            assert!(!other.allows(&runner_path));
            let operator=Principal {role:DeviceRole::Operator,runner_id:None,device_id:None};
            assert!(operator.allows(&desktop_path));
            assert!(!operator.allows(&runner_path));
        }
    }

    #[test]
    fn stateless_runner_checkout_submission_and_remote_manual_admission_are_separately_scoped() {
        let runner=RunnerId::new();let project=ProjectId::new();
        let remote=format!("/v1/projects/{project}/runner-checkouts/{runner}/integrate");
        let upload=format!("/v1/runners/{runner}/sync/{project}/checkout/integrate");
        for role in [DeviceRole::Admin,DeviceRole::Operator,DeviceRole::Runner] {
            let principal=Principal {role,runner_id:Some(runner),device_id:None};
            assert_eq!(principal.allows(&remote),role!=DeviceRole::Runner);
            assert_eq!(principal.allows(&upload),role!=DeviceRole::Operator);
        }
        let other=Principal {role:DeviceRole::Runner,runner_id:Some(RunnerId::new()),device_id:None};
        assert!(!other.allows(&upload));
    }
    use super::*;

    #[test]
    fn stateless_release_result_access_is_scoped_to_the_original_runner() {
        let runner=RunnerId::new();
        let other=RunnerId::new();
        let principal=Principal {role:DeviceRole::Runner,runner_id:Some(runner),device_id:None};
        for suffix in ["returns".to_owned(),format!("{}/return",RequestId::new())] {
            assert!(principal.allows(&format!("/v1/runners/{runner}/releases/{suffix}")));
            assert!(!principal.allows(&format!("/v1/runners/{other}/releases/{suffix}")));
        }
        assert!(!principal.allows("/v1/projects/other/integrations"));
    }

    #[test]
    fn stateless_local_copy_removal_is_operator_management_not_runner_access() {
        let path=format!("/v1/projects/{}/local-targets/{}",ProjectId::new(),RequestId::new());
        for role in [DeviceRole::Admin,DeviceRole::Operator,DeviceRole::Runner] {
            let principal=Principal {role,runner_id:Some(RunnerId::new()),device_id:None};
            assert_eq!(principal.allows(&path),role!=DeviceRole::Runner);
        }
    }

    #[test]
    fn stateless_provider_usage_is_a_client_read_not_a_runner_or_credential_export() {
        for role in [DeviceRole::Admin,DeviceRole::Operator,DeviceRole::Runner] {
            let principal=Principal {role,runner_id:Some(RunnerId::new()),device_id:None};
            assert_eq!(principal.allows("/v1/models/usage"),role!=DeviceRole::Runner);
        }
    }

    #[test]
    fn stateless_runner_work_status_keeps_desktop_and_runner_permissions_separate() {
        let runner=RunnerId::new();
        let read=format!("/v1/desktop/runners/{runner}/work-status");
        let management=format!("/v1/runners/{runner}/restart");
        for role in [DeviceRole::Admin,DeviceRole::Operator,DeviceRole::Runner] {
            let principal=Principal {role,runner_id:Some(runner),device_id:None};
            assert_eq!(principal.allows(&read),role!=DeviceRole::Runner);
            if role==DeviceRole::Operator {
                assert!(!principal.allows(&management),"The new read must not grant runner management");
            }
        }
    }
}
pub(super) async fn health(State(app): State<App>) -> Response {
    let store = app.store.clone();
    let queued = std::time::Instant::now();
    match tokio::task::spawn_blocking(move || {
        let queue_ms = queued.elapsed().as_millis();
        if queue_ms >= 500 {
            eprintln!("factory_db_timing operation=health blocking_queue_ms={queue_ms}");
        }
        store.health_probe()
    }).await {
        Ok(Ok(_)) => (
            StatusCode::OK,
            Json(serde_json::json!({"status":"ready","version":env!("CARGO_PKG_VERSION")})),
        )
            .into_response(),
        _ => error(
            StatusCode::SERVICE_UNAVAILABLE,
            ErrorCode::Internal,
            "Database not ready",
        ),
    }
}
pub(super) async fn issue_device(
    State(app): State<App>,
    body: Result<Json<CreateDevice>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid device request",
        );
    };
    let mut response = db_call(RequestId::new(), move || app.store.create_device(body)).await;
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response
}
pub(super) async fn list_devices(State(app): State<App>) -> Response {
    db_call(RequestId::new(), move || app.store.devices()).await
}
pub(super) async fn revoke(State(app): State<App>, Path(id): Path<DeviceId>) -> Response {
    db_call(RequestId::new(), move || app.store.revoke_device(id)).await
}
