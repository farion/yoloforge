use super::*;

#[test]
fn installed_cache_gets_a_bounded_private_store_and_stable_separate_endpoint() {
    let tmp = tempfile::tempdir().unwrap();
    let binary = std::env::current_exe().unwrap();
    let first = configuration(tmp.path(), &binary).unwrap();
    let second = configuration(tmp.path(), &binary).unwrap();
    assert_eq!(first, second);
    let env = first.into_iter().collect::<BTreeMap<_, _>>();
    assert_eq!(env[&OsString::from("RUSTC_WRAPPER")], binary.as_os_str());
    assert_eq!(env[&OsString::from("SCCACHE_CACHE_SIZE")], "20G");
    assert_eq!(env[&OsString::from("CARGO_INCREMENTAL")], "0");
    assert_eq!(env[&OsString::from("SCCACHE_IGNORE_SERVER_IO_ERROR")], "1");
    assert!(tmp.path().join("sccache").is_dir());
    let port = env[&OsString::from("SCCACHE_SERVER_PORT")]
        .to_str()
        .unwrap()
        .parse::<u16>()
        .unwrap();
    assert_ne!(port, 0);
    assert_ne!(port, 4226);
}

#[test]
fn corrupt_endpoint_is_reported_instead_of_overwriting_existing_data() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("sccache-server-port"), "not a port").unwrap();
    assert!(configuration(tmp.path(), &std::env::current_exe().unwrap()).is_err());
    assert_eq!(
        fs::read_to_string(tmp.path().join("sccache-server-port")).unwrap(),
        "not a port"
    );
}

#[test]
fn absent_optional_tool_never_adds_a_wrapper_or_installs_anything() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(resolve(tmp.path(), None, None).unwrap().is_empty());
    assert!(
        resolve(tmp.path(), None, Some(tmp.path().as_os_str().into()))
            .unwrap()
            .is_empty()
    );
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
}

#[test]
fn explicit_compiler_wrapper_is_preserved_without_chaining_or_reconfiguration() {
    let tmp = tempfile::tempdir().unwrap();
    let wrapper = OsString::from("a user-selected wrapper");
    assert_eq!(
        resolve(tmp.path(), Some(wrapper.clone()), None).unwrap(),
        vec![(OsString::from("RUSTC_WRAPPER"), wrapper)]
    );
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
    assert_eq!(
        resolve(tmp.path(), Some(OsString::new()), None).unwrap(),
        vec![(OsString::from("RUSTC_WRAPPER"), OsString::new())]
    );
}

#[test]
fn installed_sccache_reuses_a_real_compilation_with_the_configured_limit() {
    use std::process::{Command, Stdio};
    let tmp = tempfile::tempdir().unwrap();
    let env = environment(tmp.path());
    if !env.iter().any(|(key, _)| key == "SCCACHE_DIR") {
        return; // sccache is deliberately not a test/runtime prerequisite.
    }
    let binary = &env
        .iter()
        .find(|(key, _)| key == "RUSTC_WRAPPER")
        .unwrap()
        .1;
    struct Server<'a> {
        binary: &'a OsString,
        env: &'a [(OsString, OsString)],
    }
    impl Drop for Server<'_> {
        fn drop(&mut self) {
            let _ = Command::new(self.binary)
                .arg("--stop-server")
                .envs(self.env.iter().map(|(key, value)| (key, value)))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    let _server = Server { binary, env: &env };
    let source = tmp.path().join("probe.rs");
    let out = tmp.path().join("out");
    fs::create_dir(&out).unwrap();
    fs::write(&source, "pub fn value() -> u32 { 42 }\n").unwrap();
    for _ in 0..2 {
        let output = Command::new(binary)
            .args([
                "rustc",
                "--crate-type=rlib",
                "--crate-name=cache_probe",
                "--emit=metadata",
            ])
            .arg(&source)
            .arg("--out-dir")
            .arg(&out)
            .envs(env.iter().map(|(key, value)| (key, value)))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        fs::remove_file(out.join("libcache_probe.rmeta")).unwrap();
    }
    let output = Command::new(binary)
        .args(["--show-stats", "--stats-format=json"])
        .envs(env.iter().map(|(key, value)| (key, value)))
        .output()
        .unwrap();
    assert!(output.status.success());
    let stats: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(stats["max_cache_size"].as_u64(), Some(20 * GIB));
    let hits: u64 = stats["stats"]["cache_hits"]["counts"]
        .as_object()
        .unwrap()
        .values()
        .map(|value| value.as_u64().unwrap())
        .sum();
    assert!(hits >= 1, "{stats}");
}
