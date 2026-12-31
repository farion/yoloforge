use super::*;

#[test]
fn native_modules_and_cli_share_the_pin() {
    let manifest: serde_json::Value = serde_json::from_slice(FILES[0].1).unwrap();
    for name in [
        "@opencode/core",
        "@opencode/plugin",
        "@opencode/server",
        "@opencode/util",
    ] {
        assert_eq!(manifest["dependencies"][name], crate::distribution::VERSION);
    }
    assert!(include_str!("../../../runtime/bun.lock")
        .contains(&format!("@opencode/core@{}", crate::distribution::VERSION)));
}

#[test]
fn claude_sdk_and_all_platform_stubs_are_embedded_and_locked() {
    let manifest: serde_json::Value = serde_json::from_slice(FILES[0].1).unwrap();
    let lock = include_str!("../../../runtime/bun.lock");
    assert_eq!(
        manifest["dependencies"]["@anthropic-ai/claude-agent-sdk"],
        "0.3.301"
    );
    assert!(lock.contains("@anthropic-ai/claude-agent-sdk@0.3.301"));
    let overrides = manifest["overrides"].as_object().unwrap();
    assert_eq!(overrides.len(), 8);
    for platform in [
        "darwin-arm64",
        "darwin-x64",
        "linux-arm64",
        "linux-arm64-musl",
        "linux-x64",
        "linux-x64-musl",
        "win32-arm64",
        "win32-x64",
    ] {
        let name = format!("@anthropic-ai/claude-agent-sdk-{platform}");
        assert_eq!(overrides[&name], "file:./no-claude-binary");
        assert!(lock.contains(&format!(
                "\"@anthropic-ai/claude-agent-sdk/{name}\": [\"no-claude-binary@file:no-claude-binary\"")));
    }
    assert!(FILES
        .iter()
        .any(|(name, _)| *name == "no-claude-binary/package.json"));
    for dockerfile in [
        include_str!("../../../../../deploy/Dockerfile"),
        include_str!("../../../../../deploy/Dockerfile.runner"),
    ] {
        assert!(dockerfile.contains("COPY crates/factory-opencode/runtime/no-claude-binary/package.json /usr/local/lib/yoloforge-opencode/no-claude-binary/"));
    }
}

#[test]
fn runtime_cache_is_scoped_to_its_owner_and_embedded_sources() {
    let root = Path::new("private");
    let directory = runtime_directory(root);
    assert_eq!(directory.parent(), Some(root));
    assert_eq!(runtime_directory(root), directory);
    assert_ne!(runtime_directory(Path::new("other")), directory);
    assert_eq!(
        directory.file_name().unwrap().to_string_lossy().len(),
        "isolated-server-".len() + 64
    );
    let mut old = FILES.to_vec();
    let statistics = old
        .iter_mut()
        .find(|(name, _)| *name == "statistics-runtime.js")
        .unwrap();
    statistics.1 = b"old integration: native.publishAll([ephemeral, statistics])";
    assert_ne!(
        runtime_directory_for(root, &old),
        directory,
        "The same pinned OpenCode version must not reuse a broken host integration"
    );
}

#[test]
fn both_container_recipes_package_exactly_the_embedded_runtime() {
    use std::collections::BTreeSet;
    let embedded = FILES
        .iter()
        .map(|(name, _)| name.to_string())
        .collect::<BTreeSet<_>>();
    let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("runtime");
    for dockerfile in [
        include_str!("../../../../../deploy/Dockerfile"),
        include_str!("../../../../../deploy/Dockerfile.runner"),
    ] {
        let mut packaged = BTreeSet::new();
        for line in dockerfile.lines().filter(|line| line.starts_with("COPY ")) {
            for source in line
                .split_whitespace()
                .filter_map(|word| word.strip_prefix("crates/factory-opencode/runtime/"))
            {
                if source == "*.js" {
                    packaged.extend(
                        fs::read_dir(&runtime)
                            .unwrap()
                            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                            .filter(|name| name.ends_with(".js")),
                    );
                } else {
                    packaged.insert(source.to_owned());
                }
            }
        }
        assert_eq!(
            packaged, embedded,
            "Container and native runtime must include the same corrected host modules"
        );
    }
}

#[test]
fn both_scopes_launch_the_isolated_entrypoint_and_keep_the_private_environment() {
    let script = Path::new("private/server.js");
    for (scope, mode) in [(Scope::Central, "central"), (Scope::Repository, "repo")] {
        let mut base = tokio::process::Command::new("unused-binary");
        base.env_clear()
            .env("OPENCODE_CONFIG_DIR", "private/config/opencode")
            .current_dir("private/workspace");
        let command = server_command(base, script, scope, 4098);
        let command = command.as_std();
        let args = command.get_args().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(args, server_arguments(script, scope, 4098));
        assert_eq!(args[0], "--no-env-file");
        assert_eq!(args[1], "--no-install");
        assert_eq!(
            args[2],
            path_option("--config=", &Path::new("private").join("bunfig.toml"))
        );
        assert_eq!(
            args[3],
            path_option(
                "--tsconfig-override=",
                &Path::new("private").join("tsconfig.json")
            )
        );
        assert_eq!(args[4].as_os_str(), script.as_os_str());
        assert_eq!(args[5], mode);
        assert_eq!(args[6], "4098");
        assert!(command
            .get_envs()
            .any(|(key, value)| key == "BUN_BE_BUN" && value == Some(std::ffi::OsStr::new("1"))));
        assert!(command
            .get_envs()
            .any(|(key, value)| key == "OPENCODE_CONFIG_DIR"
                && value == Some(std::ffi::OsStr::new("private/config/opencode"))));
        assert_eq!(
            command.get_current_dir(),
            Some(Path::new("private/workspace"))
        );
    }
}

#[test]
fn preinstalled_modules_require_matching_sources_and_lockfile() {
    let directory = tempfile::tempdir().unwrap();
    for (name, bytes) in FILES {
        let path = directory.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    assert!(preinstalled(directory.path()).is_err());
    fs::create_dir_all(directory.path().join("node_modules/@opencode/server")).unwrap();
    let expected = directory.path().canonicalize().unwrap().join("server.js");
    assert_eq!(preinstalled(directory.path()).unwrap(), expected);
    fs::write(directory.path().join("scope.js"), b"foreign source").unwrap();
    assert!(preinstalled(directory.path()).is_err());
    fs::write(
        directory.path().join("scope.js"),
        include_bytes!("../../../runtime/scope.js"),
    )
    .unwrap();
    fs::write(
        directory.path().join("statistics-runtime.js"),
        b"old faulty integration",
    )
    .unwrap();
    assert!(
        preinstalled(directory.path()).is_err(),
        "A matching package pin alone cannot admit old statistics code"
    );
    assert!(preinstalled(Path::new("relative")).is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn private_install_uses_frozen_dependencies_and_reuses_the_ready_cache() {
    let directory = tempfile::tempdir().unwrap();
    let binary = directory.path().join("bun-fixture");
    fs::write(
        &binary,
        r#"#!/bin/sh
set -eu
test "$BUN_BE_BUN" = 1
test "$HOME" = "$PWD/home"
test "$1" = --no-env-file
if test "$2" = --no-install; then
    test "$3" = "--config=$PWD/bunfig.toml"
    test "$4" = "--tsconfig-override=$PWD/tsconfig.json"
    shift 4
else
    test "$2" = "--config=$PWD/bunfig.toml"
    shift 2
fi
case "$1" in
  install)
    test "$#" = 3
    test "$2" = --frozen-lockfile
    test "$3" = --ignore-scripts
    mkdir -p node_modules/@opencode/server
    echo install >> steps
    ;;
  server.js)
    test "$#" = 2
    test "$2" = --check
    echo check >> steps
    echo 'Native OpenCode modules loaded; no server or database started.'
    ;;
  *) exit 2 ;;
esac
"#,
    )
    .unwrap();
    factory_platform::set_private_executable(&binary).unwrap();
    let script = prepare_private(directory.path(), &binary).await.unwrap();
    let root = script.parent().unwrap();
    for (name, bytes) in FILES {
        assert_eq!(
            fs::read(root.join(name)).unwrap(),
            *bytes,
            "Managed preparation must install the exact corrected module: {name}"
        );
    }
    assert_eq!(
        fs::read(root.join("no-claude-binary/package.json")).unwrap(),
        include_bytes!("../../../runtime/no-claude-binary/package.json")
    );
    factory_platform::ensure_private(&root.join("no-claude-binary")).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("steps")).unwrap(),
        "install\ncheck\n"
    );
    assert_eq!(
        prepare_private(directory.path(), &binary).await.unwrap(),
        script
    );
    assert_eq!(
        fs::read_to_string(root.join("steps")).unwrap(),
        "install\ncheck\n"
    );
    factory_platform::ensure_private(&root.join("ready")).unwrap();
}
