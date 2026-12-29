#[test]
fn factory_claude_consent_is_opt_in_and_only_passes_an_absolute_path() {
    use super::*;
    let root = tempfile::tempdir().unwrap();
    assert!(Settings::default().local_factory_claude_login.is_none());
    assert_eq!(factoryd_arguments(root.path(), None).len(), 4);
    assert_eq!(factoryd_arguments(root.path(), Some(Path::new("relative"))).len(), 4);
    let login = root.path().join(".claude");
    assert_eq!(factoryd_arguments(root.path(), Some(&login))[4..],
        ["--claude-agent-config-dir", login.to_str().unwrap()]);
}
use super::*;
mod bridge;
mod workspace;
#[cfg(windows)]
#[test]
#[ignore = "subprocess fixture for the Windows executable-lock regression"]
fn development_runtime_process_fixture() {
    let ready = std::env::var_os("YOLOFORGE_RUNTIME_TEST_READY").expect("fixture ready path");
    fs::write(ready, b"ready").unwrap();
    // This is only the test harness, not a GUI or Factory service.
    let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
}

#[cfg(windows)]
#[test]
fn development_runtime_running_process_leaves_build_output_replaceable() {
    struct Child(std::process::Child);
    impl Drop for Child {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("factory-runner.exe");
    fs::copy(std::env::current_exe().unwrap(), &source).unwrap();
    let cache = root.path().join("runtime");
    let runtime = development_companion(&source, "factory-runner", &cache).unwrap();
    let ready = root.path().join("ready");
    let mut child = Child(factory_platform::background_command(&runtime)
        .args(["--ignored", "--exact", "persistence::tests::development_runtime_process_fixture"])
        .env("YOLOFORGE_RUNTIME_TEST_READY", &ready)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn().unwrap());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !ready.exists() {
        assert!(child.0.try_wait().unwrap().is_none(), "fixture exited before readiness");
        assert!(std::time::Instant::now() < deadline, "fixture did not become ready");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // Confirm this is a real Windows image lock, not just an open file.
    assert_eq!(fs::remove_file(&runtime).unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
    assert_eq!(development_companion(&source, "factory-runner", &cache).unwrap(), runtime);
    // Cargo removes its previous executable before publishing the next build.
    fs::remove_file(&source).unwrap();
    fs::write(&source, b"next build").unwrap();
    let next = development_companion(&source, "factory-runner", &cache).unwrap();
    assert_ne!(runtime, next);
    assert_eq!(fs::read(next).unwrap(), b"next build");
    assert!(child.0.try_wait().unwrap().is_none());
}

#[test]
fn development_runtime_does_not_lock_or_overwrite_build_outputs() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join(format!("factory-runner{}", std::env::consts::EXE_SUFFIX));
    let cache = root.path().join("runtime");
    fs::write(&source, b"first build").unwrap();
    let first = development_companion(&source, "factory-runner", &cache).unwrap();
    assert_ne!(first, source);
    assert_eq!(fs::read(&first).unwrap(), b"first build");
    factory_platform::ensure_private(&first).unwrap();
    assert_eq!(development_companion(&source, "factory-runner", &cache).unwrap(), first);

    // Deny writes/deletes of the runtime copy, like a Windows image loader.
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1); // FILE_SHARE_READ
    }
    let running = options.open(&first).unwrap();
    assert_eq!(development_companion(&source, "factory-runner", &cache).unwrap(), first);
    fs::remove_file(&source).unwrap();
    fs::write(&source, b"second build").unwrap();
    let second = development_companion(&source, "factory-runner", &cache).unwrap();
    assert_ne!(second, first);
    assert_eq!(fs::read(&second).unwrap(), b"second build");
    assert_eq!(fs::read(&first).unwrap(), b"first build");
    drop(running);
}

#[test]
fn development_runtime_preserves_missing_optional_binary_fallback() {
    let root = tempfile::tempdir().unwrap();
    let missing = root.path().join("missing-opencode");
    let cache = root.path().join("runtime");
    assert_eq!(development_companion(&missing, "opencode", &cache).unwrap(), missing);
    assert!(!cache.exists());
    assert!(development_companion(root.path(), "factory-runner", &cache).is_err());
}

#[test]
fn embedded_image_runtime_preserves_windows_filenames_and_repairs_dlls() {
    let root = tempfile::tempdir().unwrap();
    let runtime: &[(&str, &[u8])] = &[
        ("vips.exe", b"vips"), ("vipsheader.exe", b"header"), ("libvips-42.dll", b"runtime")
    ];
    let cache = root.path().join("image-runtime");
    let dir = unpack_runtime(runtime, &cache).unwrap();
    for (name, data) in runtime {
        assert_eq!(fs::read(dir.join(name)).unwrap(), *data);
    }
    let dll = dir.join("libvips-42.dll");
    fs::write(&dll, b"damaged").unwrap();
    assert_eq!(unpack_runtime(runtime, &cache).unwrap(), dir);
    assert_eq!(fs::read(dll).unwrap(), b"runtime");
}

#[test]
fn embedded_runtime_extracts_privately_and_repairs_damaged_cache() {
    let root = tempfile::tempdir().unwrap();
    let runtime: &[(&str, &[u8])] = &[("factoryd", b"factory fixture"), ("opencode", b"open fixture")];
    let cache = root.path().join("runtime");
    let directory = unpack_runtime(runtime, &cache).unwrap();
    let server = directory.join(format!("factoryd{}", std::env::consts::EXE_SUFFIX));
    factory_platform::ensure_private(&server).unwrap();
    assert_eq!(fs::read(&server).unwrap(), b"factory fixture");
    fs::write(&server, b"bad runtime!!!!").unwrap();
    assert_eq!(unpack_runtime(runtime, &cache).unwrap(), directory);
    assert_eq!(fs::read(&server).unwrap(), b"factory fixture");
}
#[test]
fn desktop_identity_survives_restart_and_simultaneous_first_starts() {
    let root = tempfile::tempdir().unwrap();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
    let threads: Vec<_> = (0..8).map(|_| {
        let directory = root.path().to_path_buf();
        let barrier = barrier.clone();
        std::thread::spawn(move || {
            barrier.wait();
            desktop_client_id_in(&directory).unwrap()
        })
    }).collect();
    let ids: Vec<_> = threads.into_iter().map(|thread| thread.join().unwrap()).collect();
    assert!(ids.iter().all(|id| *id == ids[0]));
    assert_eq!(desktop_client_id_in(root.path()).unwrap(), ids[0]);
    let path = root.path().join("desktop-client-id");
    assert_eq!(fs::read_to_string(&path).unwrap(), ids[0].to_string());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let other = tempfile::tempdir().unwrap();
    assert_ne!(desktop_client_id_in(other.path()).unwrap(), ids[0]);
}

#[test]
fn corrupt_desktop_identity_is_not_replaced_with_another_desktop() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("desktop-client-id");
    fs::write(&path, "invalid identity").unwrap();
    assert!(desktop_client_id_in(root.path()).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "invalid identity");
}

#[test]
fn saved_connection_tokens_are_private_replaceable_and_server_scoped() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("yoloforge");
    let server = "https://factory.example";
    let path = save_connection_token_in(&directory, server, "first-secret").unwrap();
    let settings = Settings {
        server: server.into(),
        credential_file: Some(path.clone()),
        ..Default::default()
    };
    let json = serde_json::to_string(&settings).unwrap();
    assert!(!json.contains("first-secret"));
    let restored: Settings = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.server, server);
    assert_eq!(fs::read_to_string(restored.credential_file.unwrap()).unwrap(), "first-secret");
    assert_eq!(save_connection_token_in(&directory, server, "new-secret").unwrap(), path);
    let other = save_connection_token_in(&directory, "https://other.example", "other-secret").unwrap();
    assert_ne!(path, other);
    assert_eq!(fs::read_to_string(&path).unwrap(), "new-secret");
    assert_eq!(fs::read_to_string(&other).unwrap(), "other-secret");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&directory).unwrap().permissions().mode() & 0o777, 0o700);
        for file in [&path, &other] {
            assert_eq!(fs::metadata(file).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }
    assert_eq!(fs::read_dir(directory).unwrap().count(), 2);
}

#[test]
fn private_export_never_overwrites() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("file");
    write_new(&path, b"original").unwrap();
    assert!(write_new(&path, b"overwrite").is_err());
    assert_eq!(fs::read(&path).unwrap(), b"original");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
