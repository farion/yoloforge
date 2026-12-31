use super::*;

#[cfg(unix)]
#[test]
fn central_environment_repairs_legacy_directory_modes_without_touching_files_or_symlinks() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config/opencode");
    fs::create_dir_all(&config).unwrap();
    fs::set_permissions(&config, fs::Permissions::from_mode(0o755)).unwrap();
    let marker = config.join("existing");
    fs::write(&marker, "keep").unwrap();
    fs::set_permissions(&marker, fs::Permissions::from_mode(0o644)).unwrap();
    private_environment(root.path()).unwrap();
    assert_eq!(
        fs::metadata(&config).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(&marker).unwrap().permissions().mode() & 0o777,
        0o644
    );
    assert_eq!(fs::read_to_string(&marker).unwrap(), "keep");

    let other = tempfile::tempdir().unwrap();
    let external = tempfile::tempdir().unwrap();
    fs::set_permissions(external.path(), fs::Permissions::from_mode(0o755)).unwrap();
    symlink(external.path(), other.path().join("config")).unwrap();
    assert!(private_environment(other.path()).is_err());
    assert_eq!(
        fs::metadata(external.path()).unwrap().permissions().mode() & 0o777,
        0o755
    );
}

#[test]
fn native_provider_readiness_requires_the_registered_rpc() {
    assert!(native_auth_ready(
        &serde_json::json!({"output":{"ready":true}})
    ));
    for value in [
        serde_json::json!({"version":VERSION}),
        serde_json::json!({"type":"rpc.unavailable"}),
        serde_json::json!({"output":{"ready":false}}),
        serde_json::json!({}),
    ] {
        assert!(!native_auth_ready(&value));
    }
}

#[test]
fn central_command_isolates_configuration_without_inspecting_ancestors() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join(".opencode");
    let root = dir.path().join("data/factory.state.opencode");
    let workspace = root.join("workspace");
    fs::create_dir_all(config.join("plugins")).unwrap();
    // Even invalid ambient configuration must neither be read nor block
    // construction of the private command. Do not start a service here.
    fs::write(config.join("opencode.json"), "not JSON").unwrap();
    let ancestor_config = dir.path().join("opencode.jsonc");
    fs::write(&ancestor_config, "also not JSON").unwrap();
    fs::create_dir_all(&workspace).unwrap();
    let environment = private_environment(&root).unwrap();
    let private_config = root.join("config/opencode").canonicalize().unwrap();
    let private_root = root.canonicalize().unwrap();
    for (_, path) in &environment {
        assert!(path.starts_with(&private_root));
        assert!(path.is_dir());
    }
    let runtime = Runtime {
        _lock: File::create(dir.path().join("test.lock")).unwrap(),
        binary: dir.path().join("unused-opencode-binary"),
        server_script: None,
        workspace: workspace.clone(),
        environment,
        password: "test-password".into(),
        model_key: String::new(),
        port: 4096,
        child: None,
        claude_config_dir: None,
    };
    // Restarts and the version probe use this same command builder.
    for _ in 0..2 {
        let command = runtime.command();
        let command = command.as_std();
        let environment = command
            .get_envs()
            .collect::<std::collections::BTreeMap<_, _>>();
        let env = |key| {
            environment
                .get(std::ffi::OsStr::new(key))
                .copied()
                .flatten()
        };
        assert_eq!(env("OPENCODE_CONFIG_DIR"), Some(private_config.as_os_str()));
        assert_eq!(
            env("OPENCODE_CONFIG_PROJECT_DISABLE"),
            Some(std::ffi::OsStr::new("true"))
        );
        assert_eq!(
            env("OPENCODE_DISABLE_CLAUDE_CODE"),
            Some(std::ffi::OsStr::new("true"))
        );
        assert_eq!(env("OPENCODE_CONFIG"), None);
        assert_eq!(env("OPENCODE_CONFIG_CONTENT"), None);
        assert_eq!(env("HOME"), Some(private_root.join("home").as_os_str()));
        assert_eq!(env("USERPROFILE"), env("HOME"));
        assert_eq!(env("APPDATA"), env("XDG_CONFIG_HOME"));
        assert_eq!(env("LOCALAPPDATA"), env("XDG_DATA_HOME"));
        assert_eq!(command.get_current_dir(), Some(workspace.as_path()));
    }
    assert_eq!(
        fs::read_to_string(config.join("opencode.json")).unwrap(),
        "not JSON"
    );
    assert_eq!(
        fs::read_to_string(ancestor_config).unwrap(),
        "also not JSON"
    );
}

#[tokio::test]
#[ignore = "requires an explicit OpenCode 2.4.1 binary"]
async fn owns_and_restarts_only_its_opencode_and_keeps_its_state() {
    let binary = PathBuf::from(std::env::var_os("FACTORY_TEST_OPENCODE").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("test.state");
    let (mut runtime, _) = Runtime::start(&db, Some(&binary), None).await.unwrap();
    let key_path = dir.path().join("test.state.opencode/model.key");
    let first_key = fs::read(&key_path).unwrap();
    let url = runtime.url();
    let password = runtime.password.clone();
    assert!(Runtime::start(&db, Some(&binary), None).await.is_err());
    runtime.child.as_mut().unwrap().kill().await.unwrap();
    // Stop waiting once the supervised replacement accepts the same route.
    let verify = async {
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        loop {
            let result = client
                .get(format!("{url}/api/credential"))
                .basic_auth("opencode", Some(&password))
                .send()
                .await;
            if let Ok(response) = result.and_then(reqwest::Response::error_for_status) {
                let credentials: serde_json::Value = response.json().await.unwrap();
                assert_eq!(credentials["data"], serde_json::json!([]));
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::select! {
        result = tokio::time::timeout(Duration::from_secs(12), verify) => result.unwrap(),
        _ = runtime.supervise() => panic!("supervisor exited"),
    };
    runtime.shutdown().await;
    drop(runtime);
    let (mut restarted, _) = Runtime::start(&db, Some(&binary), None).await.unwrap();
    assert_eq!(fs::read(&key_path).unwrap(), first_key);
    factory_platform::ensure_private(&key_path).unwrap();
    restarted.shutdown().await;
}
