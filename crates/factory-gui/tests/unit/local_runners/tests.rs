use super::*;

fn credential(runner: RunnerId) -> DeviceCredential {
    DeviceCredential { device: Device {
        id: DeviceId::new(), name: "Test runner".into(), role: DeviceRole::Runner,
        runner_id: Some(runner), created_unix_ms: 1, revoked: false,
    }, token: "validated-runner-credential-".repeat(2) }
}

#[test]
fn runner_token_can_be_reconciled_without_changing_identity_or_journal() {
    let root = tempfile::tempdir().unwrap();
    let id = RunnerId::new();
    let credential = credential(id);
    let path = root.path().join("runner.token");
    let journal = root.path().join("runner.sqlite3");
    fs::write(&journal, b"existing execution history").unwrap();
    write_runner_token(&path, "old-control-token-file-value-".repeat(2).as_str()).unwrap();
    validate_runner_credential(id, &credential).unwrap();
    assert_ne!(read_runner_token(&path).unwrap().as_deref(), Some(credential.token.as_str()));
    write_runner_token(&path, &credential.token).unwrap();
    assert_eq!(read_runner_token(&path).unwrap().as_deref(), Some(credential.token.as_str()));
    factory_platform::ensure_private(&path).unwrap();
    assert_eq!(fs::read(journal).unwrap(), b"existing execution history");
    assert_eq!(credential.device.runner_id, Some(id));
}

#[test]
fn credential_repair_rejects_revocation_foreign_identity_and_admin_access() {
    let id = RunnerId::new();
    let mut credential = credential(id);
    credential.device.revoked = true;
    assert!(validate_runner_credential(id, &credential).is_err());
    credential.device.revoked = false;
    credential.device.runner_id = Some(RunnerId::new());
    assert!(validate_runner_credential(id, &credential).is_err());
    credential.device.runner_id = Some(id);
    credential.device.role = DeviceRole::Admin;
    assert!(validate_runner_credential(id, &credential).is_err());
    credential.device.role = DeviceRole::Runner;
    credential.token = "damaged".into();
    assert!(validate_runner_credential(id, &credential).is_err());
}

#[test]
fn builtin_upgrade_migrates_generated_keys_without_changing_port_or_custom_configuration() {
    let root = tempfile::tempdir().unwrap();
    let managed = root.path().join("managed-opencode.json");
    for legacy in ["token", "factory.sqlite3.opencode/model.key"] {
        let source = root.path().join(legacy);
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, b"private fixture key").unwrap();
        let settings = serde_json::json!({
            "port":55598, "model_key_file":source,
            "binary":"custom-opencode.exe", "config":"custom-profile.jsonc"
        });
        atomic_json(&managed, &settings).unwrap();
        migrate_builtin_model_key(root.path(), &managed).unwrap();
        let updated: serde_json::Value = serde_json::from_slice(&fs::read(&managed).unwrap()).unwrap();
        assert_eq!(updated["model_key_file"], serde_json::json!(root.path().join("runner.token")));
        for key in ["port", "binary", "config"] { assert_eq!(updated[key], settings[key]); }
        let once = fs::read(&managed).unwrap();
        migrate_builtin_model_key(root.path(), &managed).unwrap();
        assert_eq!(fs::read(&managed).unwrap(), once);
    }
    let custom = serde_json::json!({"port":55598,"model_key_file":root.path().join("explicit-custom.key")});
    atomic_json(&managed, &custom).unwrap();
    let before = fs::read(&managed).unwrap();
    migrate_builtin_model_key(root.path(), &managed).unwrap();
    assert_eq!(fs::read(managed).unwrap(), before, "Do not replace an explicitly configured custom key");
}

#[test]
fn restart_keeps_identity_and_journal_and_requires_the_new_instance() {
    let id = RunnerId::new();
    let mut runner = fixture(id, "http://factory.invalid");
    let request = RequestId::new();
    runner.restarting = Some(request);
    let dir = tempfile::tempdir().unwrap();
    atomic_json(&dir.path().join("local-runners.json"), &vec![runner.clone()]).unwrap();
    let restored = read_catalog(dir.path()).unwrap();
    assert_eq!(restored[0].id, id);
    assert_eq!(restored[0].device, runner.device);
    assert_eq!(restored[0].server, runner.server);
    assert_eq!(restored[0].restarting, Some(request));
    assert!(!restored[0].removed);
    let expected = InstanceId::new();
    let mut endpoint=factory_platform::runner_control::Endpoint {
        port:1,secret:String::new(),pid:1,runner:id.to_string(),server:runner.server.clone(),
        journal:dir.path().join("runner.sqlite3"),instance_id:Some(InstanceId::new().to_string()),
    };
    assert!(!restart_confirmed(&endpoint,Some(expected)));
    endpoint.instance_id=None;
    assert!(!restart_confirmed(&endpoint,Some(expected)));
    assert!(restart_confirmed(&endpoint,None),"Existing processes can be adopted without a Factory request");
    endpoint.instance_id=Some(expected.to_string());
    assert!(restart_confirmed(&endpoint,Some(expected)));
}

#[test]
fn work_metadata_remains_available_for_removal_without_gating_restart() {
    let app = crate::tests::fixture();
    let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
    let id = snapshot.runners[0].id;
    snapshot.commands[0].state = CommandState::Pending;
    snapshot.streams[0].status = StreamState::Queued;
    snapshot.commands[0].agent_progress = None;
    assert!(busy(&snapshot, id), "Removal must still reject queued work");
    snapshot.commands[0].state = CommandState::Accepted;
    assert!(busy(&snapshot, id));
    snapshot.streams[0].status = StreamState::Running;
    assert!(busy(&snapshot, id));
}

#[test]
fn startup_failure_includes_bounded_log_content_not_just_the_path() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("factory-runner.log");
    fs::write(
        &path,
        format!("{}\nError: konkrete Startursache", "x".repeat(20_000)),
    )
    .unwrap();
    let diagnostic = startup_diagnostic(root.path(), "Test-Runner");
    assert!(diagnostic.contains("Test-Runner wurde beim Start beendet"));
    assert!(diagnostic.contains("Error: konkrete Startursache"));
    assert!(diagnostic.contains(&path.display().to_string()));
    assert!(diagnostic.len() < 17_000);
}

#[test]
fn registration_rejection_is_classified_as_server_incompatibility() {
    assert!(incompatible_registration(&anyhow::anyhow!(
        "Runner wurde beim Start beendet: Factory rejected the runner registration"
    )));
    assert!(!incompatible_registration(&anyhow::anyhow!(
        "Gespeicherter Runner-Zugang fehlt"
    )));
}

#[test]
fn local_factory_notice_uses_the_latest_failure_and_keeps_http_details_in_diagnostics() {
    let port = "Factory-OpenCode kann 127.0.0.1:55598 nicht öffnen\nCaused by: os error 10048";
    let access = "Factory-Modellzugang nicht verfügbar\nHTTP 401 Unauthorized http://127.0.0.1:17433/v1/model-gateway/catalog";
    let message = local_factory_runner_notice(&format!("Error: {port}\nError: {access}"));
    assert!(message.contains("Runner-Zugang wird abgelehnt"));
    assert!(!message.contains("401") && !message.contains("17433") && !message.contains("55598"));
    let message = local_factory_runner_notice(&format!("Error: {access}\nError: {port}"));
    assert!(message.contains("OpenCode-Port"));
    assert!(!message.contains("Zugang wird abgelehnt"));
}

#[test]
fn catalog_survives_restart_and_keeps_removal_intent_and_factory_scope() {
    let root = tempfile::tempdir().unwrap();
    let mut a = fixture(RunnerId::new(), "https://factory-a.example");
    let mut b = fixture(RunnerId::new(), "https://factory-b.example");
    a.removing = true;
    b.removed = true;
    let path = root.path().join("local-runners.json");
    atomic_json(&path, &vec![a.clone(), b.clone()]).unwrap();
    let restored = read_catalog(root.path()).unwrap();
    assert_eq!(restored[0].id, a.id);
    assert!(restored[0].removing);
    assert!(restored[0].visible(&a.server));
    assert!(!restored[0].visible(&b.server));
    assert!(!restored[1].visible(&b.server));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[test]
fn corrupt_catalog_is_not_silently_replaced() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("local-runners.json");
    fs::write(&path, "not a catalog").unwrap();
    assert!(read_catalog(root.path()).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "not a catalog");
}

// A process that another test starts holds a closed lock descriptor until its exec.
pub(super) fn released(free: impl Fn() -> bool) -> bool {
    (0..1000).any(|_| free() || {
        std::thread::sleep(std::time::Duration::from_millis(5));
        false
    })
}

#[test]
fn simultaneous_guis_cannot_manage_the_same_processes_twice() {
    let root = tempfile::tempdir().unwrap();
    let first = lock(root.path()).unwrap();
    let error = lock(root.path()).unwrap_err();
    assert!(matches!(action_outcome(Err(error), "https://factory.example", true, true),
        Outcome::RetryRestore { server } if server == "https://factory.example"));
    drop(first);
    assert!(released(|| lock(root.path()).is_ok()));
    assert!(!lock(&root.path().join("missing")).unwrap_err().is::<CatalogBusy>());
}

#[test]
fn runner_confirmation_distinguishes_factory_retries_from_real_failures() {
    fn response(code: u16) -> anyhow::Error {
        ClientError::Http { status: code.try_into().unwrap(), code: None, current_revision: None, detail: None }.into()
    }

    for error in [ClientError::Transport.into(), ClientError::RequestTimeout.into(),
        ClientError::DesktopSnapshotTimeout.into(), response(429), response(503)] {
        assert!(factory_temporarily_unavailable(&error));
        assert!(builtin_start_error(error).is_none());
    }
    for error in [response(401), response(403), ClientError::InvalidResponse.into()] {
        assert!(!factory_temporarily_unavailable(&error));
        assert!(builtin_start_error(error).is_some());
    }
    let pending = || ConfirmationPending("Waiting for OpenCode".into()).into();
    assert!(builtin_start_error(pending()).is_none());
    assert!(matches!(action_outcome(Err(pending()), "https://factory.example", false, true),
        Outcome::Waiting(message) if message == "Waiting for OpenCode"));
}

#[test]
fn process_adoption_requires_exact_id_server_and_journal_arguments() {
    let runner = fixture(RunnerId::new(), "https://factory.example");
    let journal = Path::new("/private/runner.sqlite3");
    let args: Vec<String> = [
        "factory-runner",
        "--server",
        &runner.server,
        "--id",
        &runner.id.to_string(),
        "--journal",
        "/private/runner.sqlite3",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert!(arguments_match(&args, &runner, journal));
    assert!(!arguments_match(
        &args,
        &runner,
        Path::new("/other/runner.sqlite3")
    ));
    let other = fixture(RunnerId::new(), &runner.server);
    assert!(!arguments_match(&args, &other, journal));
    let mut other_factory = runner.clone();
    other_factory.server = "https://other.example".into();
    assert!(!arguments_match(&args, &other_factory, journal));
    // Merely mentioning the values in unrelated arguments does not establish ownership.
    assert!(!arguments_match(&[args.join(" ")], &runner, journal));
}

#[test]
#[cfg(target_os = "linux")]
fn process_identity_parser_handles_parentheses_and_rejects_foreign_processes() {
    let fields = (3..=22)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    let stat = format!("123 (name with ) parentheses) {fields}");
    assert_eq!(start_ticks(&stat).unwrap(), "22");
    assert!(start_ticks("123 (bad) S").is_err());
    let identity = process(std::process::id()).unwrap();
    let runner = fixture(RunnerId::new(), "https://factory.example");
    assert!(!owns_process(
        &identity,
        &runner,
        Path::new("/private/runner.sqlite3")
    ));
    let mut recycled = identity;
    recycled.started = "0".into();
    assert!(!owns_process(
        &recycled,
        &runner,
        Path::new("/private/runner.sqlite3")
    ));
}

#[test]
fn unfinished_commands_and_paused_or_uncertain_work_block_removal() {
    let app = crate::tests::fixture();
    let mut snapshot = app.snapshot.unwrap().as_ref().clone();
    let id = snapshot.runners[0].id;
    assert!(busy(&snapshot, id));
    assert!(!busy(&snapshot, RunnerId::new()));
    snapshot.commands[0].state = CommandState::Succeeded;
    for state in [
        StreamState::Running,
        StreamState::WaitingInput,
        StreamState::Paused,
        StreamState::Blocked,
        StreamState::Review,
        StreamState::Failed,
    ] {
        snapshot.streams[0].status = state;
        assert!(busy(&snapshot, id), "{state:?}");
    }
    snapshot.streams[0].status = StreamState::Completed;
    assert!(!busy(&snapshot, id));
    snapshot.commands[0].state = CommandState::Pending;
    assert!(busy(&snapshot, id));
}
