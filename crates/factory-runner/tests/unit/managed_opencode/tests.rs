#[cfg(unix)]
#[tokio::test]
async fn version_probe_is_bounded_and_preserves_the_pinned_version_contract() {
    fn shell(script: &str) -> tokio::process::Command {
        let mut command = tokio::process::Command::from(factory_platform::background_command("sh"));
        command.args(["-c", script]);
        command
    }
    let started = std::time::Instant::now();
    let error = super::probe_version(shell("exec sleep 60"), std::time::Duration::from_millis(20))
        .await
        .unwrap_err();
    assert!(error
        .to_string()
        .contains("OpenCode version probe timed out after 20 ms"));
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    super::probe_version(
        shell(&format!("printf 'opencode v{}\\n'", super::VERSION)),
        std::time::Duration::from_secs(2),
    )
    .await
    .unwrap();
    for script in ["printf 'opencode v0.0.0\\n'", "exit 2"] {
        let error = super::probe_version(shell(script), std::time::Duration::from_secs(2))
            .await
            .unwrap_err();
        assert!(error
            .to_string()
            .contains("Managed OpenCode requires version"));
    }
}
#[test]
fn occupied_opencode_port_reports_the_address() {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let error = super::check_loopback_port(port).unwrap_err().to_string();
    assert!(error.contains(&format!("127.0.0.1:{port}")), "{error}");
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn runner_removal_stops_only_the_adopted_process_with_matching_start_time() {
    use std::os::unix::process::ExitStatusExt;
    let mut child = tokio::process::Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let _input = child.stdin.take().unwrap();
    let path = PathBuf::from(format!("/proc/{}/stat", child.id().unwrap()));
    let identity = process_start_identity(&fs::read_to_string(&path).unwrap())
        .unwrap()
        .to_owned();
    assert!(stop_adopted(&path, "wrong-start-time").is_err());
    assert!(child.try_wait().unwrap().is_none());
    drop(ManagedChild {
        child: None,
        adopted: Some((path, identity)),
    });
    let result = tokio::time::timeout(Duration::from_secs(2), child.wait())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.signal(), Some(libc::SIGTERM));
}

use super::*;
#[tokio::test]
async fn claude_agent_link_connects_once_and_reports_a_missing_login() {
    use axum::{
        http::StatusCode,
        routing::{get, post},
        Json, Router,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    // (already connected, connection status, connect answer) -> (linked, connect calls)
    let cases = [
        (false, None, StatusCode::NO_CONTENT, true, 1),
        (true, None, StatusCode::NO_CONTENT, true, 0),
        (false, Some("needs_auth"), StatusCode::NO_CONTENT, false, 1),
        // The first of 30 rounds only sees the 404.
        (false, None, StatusCode::INTERNAL_SERVER_ERROR, false, 29),
    ];
    for (already, status, answer, linked, calls) in cases {
        let lists = Arc::new(AtomicUsize::new(0));
        let connects = Arc::new(AtomicUsize::new(0));
        let (l, c, c2) = (lists.clone(), connects.clone(), connects.clone());
        let app = Router::new()
            .route("/api/integration", get(move || async move {
                // A fresh OpenCode answers 404 until the integration has loaded.
                if l.fetch_add(1, Ordering::SeqCst) == 0 { return Err(StatusCode::NOT_FOUND); }
                let connection = match status {
                    Some(status) => serde_json::json!({"id":"c","status":{"status":status,"message":"Claude Code is not logged in."}}),
                    None => serde_json::json!({"id":"c"}),
                };
                let connected = already || (answer.is_success() && c2.load(Ordering::SeqCst) > 0);
                let connections = if connected { serde_json::json!([connection]) } else { serde_json::json!([]) };
                Ok(Json(serde_json::json!({"data":[{"id":"claude-agent","connections":connections}]})))
            }))
            .route("/api/integration/claude-agent/connect/external", post(move || async move {
                c.fetch_add(1, Ordering::SeqCst);
                answer
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let registration = tempfile::NamedTempFile::new().unwrap();
        fs::write(
            registration.path(),
            serde_json::json!({"url": url, "password": "p"}).to_string(),
        )
        .unwrap();
        let client =
            factory_opencode::OpenCodeClient::from_registration(registration.path()).unwrap();
        assert_eq!(
            link_claude_agent(client, "/work".into(), Duration::from_millis(1)).await,
            linked
        );
        assert_eq!(
            connects.load(Ordering::SeqCst),
            calls,
            "already={already} status={status:?} answer={answer}"
        );
    }
}

#[test]
fn rustup_uses_runner_toolchains_without_changing_the_private_home() {
    let parent_home = PathBuf::from("runner home");
    let inherited = rustup_env(|key| match key {
        "HOME" | "USERPROFILE" => Some(parent_home.clone().into_os_string()),
        "RUSTUP_HOME" | "RUSTUP_TOOLCHAIN" => None,
        _ => panic!("Unexpected ambient environment lookup: {key}"),
    });
    let mut command = std::process::Command::new("unused");
    command
        .env_clear()
        .env("HOME", "private home")
        .env("USERPROFILE", "private home")
        .envs(inherited);
    let env: std::collections::BTreeMap<_, _> = command
        .get_envs()
        .map(|(key, value)| (key.to_os_string(), value.unwrap().to_os_string()))
        .collect();
    assert_eq!(
        env[std::ffi::OsStr::new("RUSTUP_HOME")],
        parent_home.join(".rustup").into_os_string()
    );
    assert_eq!(env[std::ffi::OsStr::new("HOME")], "private home");
    assert_eq!(env[std::ffi::OsStr::new("USERPROFILE")], "private home");
    assert_eq!(
        env.len(),
        3,
        "Do not forward Cargo credentials or other runner settings"
    );
}

#[test]
fn rustup_preserves_explicit_operator_configuration_and_handles_missing_homes() {
    let env = rustup_env(|key| match key {
        "RUSTUP_HOME" => Some("custom toolchains".into()),
        "RUSTUP_TOOLCHAIN" => Some("1.98.0".into()),
        _ => panic!("Explicit RUSTUP_HOME must not consult the user's home: {key}"),
    });
    assert_eq!(
        env,
        vec![
            ("RUSTUP_HOME".into(), "custom toolchains".into()),
            ("RUSTUP_TOOLCHAIN".into(), "1.98.0".into()),
        ]
    );
    assert!(rustup_env(|_| None).is_empty());
    assert!(rustup_env(|_| Some("".into())).is_empty());
}

#[test]
fn operator_build_budgets_reach_native_tools_without_credentials() {
    let env = build_budget_env(|key| {
        Some(
            match key {
                "CARGO_BUILD_JOBS" => "1",
                "GRADLE_OPTS" => "-Dorg.gradle.jvmargs=-Xmx512m -Dorg.gradle.workers.max=1",
                _ => panic!("Unexpected ambient environment lookup: {key}"),
            }
            .into(),
        )
    });
    assert_eq!(
        env,
        vec![
            ("CARGO_BUILD_JOBS".into(), "1".into()),
            (
                "GRADLE_OPTS".into(),
                "-Dorg.gradle.jvmargs=-Xmx512m -Dorg.gradle.workers.max=1".into()
            ),
        ]
    );
    assert!(build_budget_env(|_| None).is_empty());
}

#[test]
fn toolchain_directories_survive_without_inheriting_credentials() {
    let env = workspace_policy::toolchain_env(|key| match key {
        "FACTORY_TOKEN"
        | "CARGO_HOME"
        | "HOME"
        | "JAVA_HOME"
        | "ANDROID_HOME"
        | "LIB"
        | "ProgramData"
        | "OPENCODE_CONFIG_DIR"
        | "OPENCODE_CONFIG"
        | "OPENCODE_CONFIG_CONTENT"
        | "USERPROFILE"
        | "XDG_CONFIG_HOME"
        | "APPDATA"
        | "LOCALAPPDATA" => Some(key.into()),
        _ => None,
    });
    assert_eq!(
        env,
        ["JAVA_HOME", "ANDROID_HOME", "LIB", "ProgramData"]
            .map(|k| (k, std::ffi::OsString::from(k)))
    );
}

#[test]
#[cfg(windows)]
fn tool_profiles_keep_private_drive_and_unc_directories() {
    for (canonical, expected) in [
        (r"\\?\C:\runner\home", r"C:\runner\home"),
        (
            r"\\?\UNC\host\share\runner\home",
            r"\\host\share\runner\home",
        ),
    ] {
        assert_eq!(
            workspace_policy::profile_path(Path::new(canonical)).unwrap(),
            Path::new(expected)
        );
    }
}

#[test]
fn short_workspace_keeps_existing_checkouts_and_separates_shared_journals() {
    let tmp = tempfile::tempdir().unwrap();
    let runner = factory_core::RunnerId::new();
    let other = factory_core::RunnerId::new();
    let project = factory_core::ProjectId::new();
    let parent = tmp.path().join(runner.to_string());
    let journal = parent.join("runner.sqlite3");
    let short = default_workspace(&journal, runner).unwrap();
    assert_eq!(short, parent.join("w"));
    let old = parent.join(format!("workspaces-{runner}"));
    fs::create_dir_all(&old).unwrap();
    assert_eq!(default_workspace(&journal, runner).unwrap(), old);
    let shared = tmp.path().join("journal");
    assert_ne!(
        default_workspace(&shared, runner).unwrap(),
        default_workspace(&shared, other).unwrap()
    );
    let cache = configuration::build_cache_path(&old, runner, project).unwrap();
    assert_eq!(
        cache,
        configuration::build_cache_path(&short, runner, project).unwrap()
    );
    assert!(cache.strip_prefix(&parent).unwrap().as_os_str().len() < 48);
    assert_ne!(
        cache,
        configuration::build_cache_path(&old, runner, factory_core::ProjectId::new()).unwrap()
    );
    assert_ne!(
        cache,
        configuration::build_cache_path(&old, other, project).unwrap()
    );
}

#[test]
fn runner_builds_disable_debug_symbols_and_incremental_state() {
    let mut command = std::process::Command::new("unused");
    command.env_clear().envs(cargo_build_env(None));
    let env: std::collections::BTreeMap<_, _> = command
        .get_envs()
        .map(|(key, value)| (key.to_str().unwrap(), value.unwrap().to_str().unwrap()))
        .collect();
    for profile in ["DEV", "TEST"] {
        assert_eq!(env[format!("CARGO_PROFILE_{profile}_DEBUG").as_str()], "0");
        assert_eq!(
            env[format!("CARGO_PROFILE_{profile}_INCREMENTAL").as_str()],
            "false"
        );
    }
    assert!(!env.contains_key("CARGO_TARGET_DIR"));
}

#[test]
fn runner_forwards_the_shared_cargo_target_without_other_ambient_settings() {
    let target = std::ffi::OsString::from("/shared/build files");
    let env = cargo_build_env(Some(target.clone()));
    assert_eq!(env.len(), 5);
    assert_eq!(env.last().unwrap(), &("CARGO_TARGET_DIR".into(), target));
}

#[test]
fn repo_options_are_preserved_but_model_sources_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("opencode.jsonc");
    fs::write(
        &file,
        r#"{"instructions":["https://example.test/foo"], /* keep */ "share": "disabled",}"#,
    )
    .unwrap();
    validate_workspace(dir.path()).unwrap();
    for (json, diagnostic) in [
        (r#"{"providers":{}}"#, "opencode.jsonc: providers"),
        (
            r#"{"agents":{"build":{"model":"openai/test"}}}"#,
            "opencode.jsonc: agents.build.model",
        ),
        (
            r#"{"commands":{"review":{"\u006dodel":"openai/test"}}}"#,
            "opencode.jsonc: commands.review.model",
        ),
        (r#"{"plugins":["unsafe"]}"#, "opencode.jsonc: Repo-Plugins"),
    ] {
        fs::write(&file, json).unwrap();
        assert!(validate_workspace(dir.path())
            .unwrap_err()
            .to_string()
            .starts_with(diagnostic));
    }
    fs::remove_file(file).unwrap();
    fs::create_dir_all(dir.path().join(".opencode/agents")).unwrap();
    let agent = dir.path().join(".opencode/agents/reviewer.md");
    fs::write(
        &agent,
        "---\n{\"model\": \"openai/test\"}\n---\nReview only.\n",
    )
    .unwrap();
    assert!(validate_workspace(dir.path())
        .unwrap_err()
        .to_string()
        .contains("reviewer.md: Modell"));
}

#[test]
fn configured_repo_skill_profiles_reject_extra_sources_but_legacy_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("opencode.jsonc");
    for json in [
        r#"{"skills":["https://example.test/skills"]}"#,
        r#"{"mcp":{"servers":{"local":{"type":"local","command":["ignored"]}}}}"#,
    ] {
        fs::write(&file, json).unwrap();
        validate_workspace(dir.path()).unwrap();
        assert!(validate_workspace_with_profile(dir.path(), true)
            .unwrap_err()
            .to_string()
            .contains("externe Skill-Quellen"));
    }
}

#[test]
fn personal_configuration_outside_the_repo_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let install = dir.path().join(".opencode");
    fs::create_dir_all(install.join("bin")).unwrap();
    fs::create_dir_all(install.join("node_modules")).unwrap();
    fs::write(
        install.join("package.json"),
        r#"{"dependencies":{"opencode-ai":"latest"}}"#,
    )
    .unwrap();
    fs::write(install.join("package-lock.json"), "{}").unwrap();
    fs::write(install.join(".gitignore"), "*").unwrap();
    let workspace = dir.path().join("factory/runtime/workspace");
    fs::create_dir_all(&workspace).unwrap();
    validate_workspace(&workspace).unwrap();
    assert_eq!(
        fs::read_to_string(install.join("package-lock.json")).unwrap(),
        "{}"
    );
    for name in [
        "agents", "commands", "skills", "plugins", "plugin", "unknown",
    ] {
        let external = install.join(name);
        fs::create_dir(&external).unwrap();
        validate_workspace(&workspace).unwrap();
        fs::remove_dir(external).unwrap();
    }
    for name in ["opencode.json", "opencode.jsonc"] {
        let external = install.join(name);
        fs::write(&external, "{}").unwrap();
        validate_workspace(&workspace).unwrap();
        fs::remove_file(external).unwrap();
    }
}

#[test]
fn ignores_ancestor_configuration_but_rejects_repo_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().join("repo");
    fs::create_dir(&workspace).unwrap();
    let foreign = dir.path().join("opencode.json");
    fs::write(&foreign, "{}").unwrap();
    validate_workspace(&workspace).unwrap();
    fs::remove_file(&foreign).unwrap();
    let link = workspace.join(".opencode");
    let result = crate::test_symlink_file(&foreign, &link);
    #[cfg(windows)]
    let result = result.or_else(|error| {
        if error.raw_os_error() != Some(1314) {
            return Err(error);
        }
        // Without SeCreateSymbolicLinkPrivilege use an NTFS directory junction.
        // Keep the link dangling, as in the symlink case above.
        fs::create_dir(&foreign)?;
        let output = std::process::Command::new("cmd.exe")
            .current_dir(dir.path())
            .args([
                "/d",
                "/c",
                "mklink",
                "/J",
                r"repo\.opencode",
                "opencode.json",
            ])
            .output()?;
        assert!(output.status.success(), "{output:?}");
        fs::remove_dir(&foreign)
    });
    result.unwrap();
    assert!(fs::symlink_metadata(&link)
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(validate_workspace(&workspace).is_err());
}

#[tokio::test]
#[ignore = "requires an explicit OpenCode 2.4.1 binary, not the user's running service"]
async fn private_runtime_fetches_the_factory_catalog_and_uses_separate_state() {
    let binary =
        std::env::var("FACTORY_TEST_OPENCODE").expect("Pass the absolute OpenCode 2.4.1 binary");
    let root = tempfile::tempdir().unwrap();
    let settings = root.path().join("settings.json");
    let registration = root.path().join("runtime/registration.json");
    let factory = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let factory_url = format!("http://{}", factory.local_addr().unwrap());
    let key = "runner-only-model-key-for-isolated-test";
    let key_file = root.path().join("model.key");
    replace_private(&key_file, key.as_bytes()).unwrap();
    use factory_protocol::models::KeyModelProvider;
    let providers = KeyModelProvider::ALL.map(|p| (p, p.new_access_id()));
    let mut catalog =
        vec![serde_json::json!({"id":"factory-test","name":"Factory Test","models":["sample"]})];
    catalog.push(
        serde_json::json!({"id":factory_protocol::models::OPENCODE_FREE_ACCESS,
        "name":"OpenCode Free","models":["big-pickle"]}),
    );
    catalog.extend(providers.iter().map(
        |(provider, id)| serde_json::json!({"id":id,"name":provider.label(),"models":["sample"]}),
    ));
    let copilot = format!(
        "{}{}",
        factory_protocol::models::COPILOT_ACCESS_PREFIX,
        factory_core::RequestId::new()
    );
    catalog.push(serde_json::json!({"id":copilot,"name":"GitHub Copilot",
        "models":["sample-chat","sample-responses","sample-messages"],
        "transports":{"sample-chat":"chat","sample-responses":"responses","sample-messages":"messages"}}));
    let route = axum::Router::new().route(
        "/v1/model-gateway/catalog",
        axum::routing::get(move |headers: axum::http::HeaderMap| {
            let catalog = catalog.clone();
            async move {
                assert_eq!(headers["authorization"], format!("Bearer {key}"));
                axum::Json(catalog)
            }
        }),
    );
    let mock = tokio::spawn(async move {
        axum::serve(factory, route).await.unwrap();
    });
    let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = socket.local_addr().unwrap().port();
    drop(socket);
    fs::write(
        &settings,
        serde_json::to_vec(&serde_json::json!({
            "binary":binary,"port":port,"model_key_file":key_file
        }))
        .unwrap(),
    )
    .unwrap();
    let mut child = start(&settings, &registration, &factory_url, true, false, false)
        .await
        .unwrap();
    let descriptor: Value = serde_json::from_slice(&fs::read(&registration).unwrap()).unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    for resource in ["config", "credential"] {
        let result: Value = client
            .get(format!("http://127.0.0.1:{port}/api/{resource}"))
            .basic_auth("opencode", descriptor["password"].as_str())
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        if resource == "config" {
            let entries = result.as_array().unwrap();
            assert!(entries.iter().any(|entry| {
                let info = &entry["info"];
                info["providers"]["opencode"].is_null()
                    && info["policies"].as_array().is_some_and(|rules| {
                        rules.contains(&serde_json::json!({"action":"provider.use","resource":"opencode","effect":"allow"}))
                            && rules.contains(&serde_json::json!({"action":"integration.use","resource":"opencode#*","effect":"deny"}))
                    })
            }));
            assert!(result
                .as_array()
                .unwrap()
                .iter()
                .any(
                    |entry| entry["info"]["providers"]["factory-test"]["models"]["sample"]
                        .is_object()
                ));
            for (provider, id) in &providers {
                assert!(
                    entries.iter().any(|entry| {
                        let access = &entry["info"]["providers"][id];
                        access["package"] == provider.runtime_package()
                            && access["models"]["sample"]["capabilities"]["tools"] == true
                    }),
                    "{provider:?} missing from runner config"
                );
            }
            for (model, transport) in [
                (
                    "sample-chat",
                    factory_protocol::models::ModelTransport::Chat,
                ),
                (
                    "sample-responses",
                    factory_protocol::models::ModelTransport::Responses,
                ),
                (
                    "sample-messages",
                    factory_protocol::models::ModelTransport::Messages,
                ),
            ] {
                assert!(entries.iter().any(|entry| {
                    entry["info"]["providers"][&copilot]["models"][model]["package"]
                        == transport.runtime_package()
                }));
            }
        } else {
            assert_eq!(result["data"], serde_json::json!([]));
        }
    }
    // Exercise the real 204 session.update contract without a model call,
    // using only this test's private runtime and disposable session.
    let native = factory_opencode::OpenCodeClient::from_registration(&registration).unwrap();
    let legacy = factory_opencode::session_permissions(false, Some(&[]), &[], &[], true).unwrap();
    let session = "ses_factory_permissions_probe";
    native
        .create_session(
            session,
            root.path().to_str().unwrap(),
            &factory_core::CommandId::new().to_string(),
            "factory-test",
            "sample",
            Some(legacy.clone()),
            false,
        )
        .await
        .unwrap();
    let mut handoff = legacy;
    handoff.as_array_mut().unwrap().push(serde_json::json!({
        "action":factory_core::FACTORY_HANDOFF_ACTION, "resource":"*", "effect":"ask",
    }));
    for expected in [
        handoff.clone(),
        handoff,
        factory_opencode::discussion_permissions(),
    ] {
        native
            .set_session_permissions(session, &expected)
            .await
            .unwrap();
        let observed = native.session(session).await.unwrap().unwrap();
        assert_eq!(observed["permissions"], expected);
    }
    native.delete_session(session).await.unwrap();
    child.child.as_mut().unwrap().kill().await.unwrap();
    mock.abort();
}
#[test]
fn factory_orientation_is_embedded_for_both_runner_modes_without_replacing_chat_policy() {
    let context = serde_json::to_string(factory_core::prompts::FACTORY_CONTEXT_SYSTEM).unwrap();
    for no_intents in [false, true] {
        let source = super::configuration::direct_intent_plugin(no_intents);
        assert!(source.contains(&format!("const FACTORY_CONTEXT_SYSTEM = {context}\n")));
        assert!(source.contains("await registerFactoryContext(ctx, FACTORY_CONTEXT_SYSTEM)"));
        assert!(source.contains("FACTORY_DIRECT_SYSTEM"));
        assert_eq!(source.matches("You work within YoloForge.").count(), 1);
    }
}
