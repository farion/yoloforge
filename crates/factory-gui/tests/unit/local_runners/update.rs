use super::*;

#[test]
fn deployment_restart_only_accepts_a_completed_restart() {
    assert!(restart_result(Outcome::Finished(None)).is_ok());
    assert!(restart_result(Outcome::Waiting("Runner drains".into())).is_err());
    let error = restart_result(Outcome::Failed {
        diagnostic: "control connection refused".into(),
        message: None,
    })
    .unwrap_err();
    assert_eq!(error.to_string(), "control connection refused");
    assert!(restart_result(Outcome::RetryRestore {
        server: "https://factory.example".into(),
    })
    .is_err());
}

#[test]
fn deployment_preserves_removed_runners_and_local_factory_runners() {
    let remote = LocalRunner {
        id: RunnerId::new(),
        server: "https://factory.example".into(),
        name: "Desktop".into(),
        removing: false,
        removed: false,
        restarting: None,
        startup: None,
        device: None,
        legacy: false,
        builtin: false,
    };
    let mut removed = remote.clone();
    removed.removed = true;
    let mut removing = remote.clone();
    removing.removing = true;
    let mut local = remote.clone();
    local.server = crate::persistence::LOCAL_FACTORY_URL.into();
    let selected: Vec<_> = update_runners(vec![removed, local, remote.clone(), removing]).collect();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].id, remote.id);
}
