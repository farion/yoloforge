//! Native OpenCode server with repo-bounded configuration discovery.
//! The pinned CLI also provides the Bun runtime; no user Node/Bun installation
//! or user package/config directory is used.
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{ffi::OsString, fs, io::Write, path::{Path, PathBuf}, time::Duration};

const FILES: &[(&str, &[u8])] = &[
    ("package.json", include_bytes!("../runtime/package.json")),
    ("bun.lock", include_bytes!("../runtime/bun.lock")),
    ("server.js", include_bytes!("../runtime/server.js")),
    ("model-startup.js", include_bytes!("../runtime/model-startup.js")),
    ("mcp-elicitation.js", include_bytes!("../runtime/mcp-elicitation.js")),
    ("continuity.js", include_bytes!("../runtime/continuity.js")),
    ("conversation-order.js", include_bytes!("../runtime/conversation-order.js")),
    ("plugin-runtime.js", include_bytes!("../runtime/plugin-runtime.js")),
    ("statistics-capture.js", include_bytes!("../runtime/statistics-capture.js")),
    ("statistics-runtime.js", include_bytes!("../runtime/statistics-runtime.js")),
    ("event-publication.js", include_bytes!("../runtime/event-publication.js")),
    ("scope.js", include_bytes!("../runtime/scope.js")),
    ("native-runtime.js", include_bytes!("../runtime/native-runtime.js")),
    ("native-models.js", include_bytes!("../runtime/native-models.js")),
    ("native-auth.js", include_bytes!("../runtime/native-auth.js")),
    ("native-scope.js", include_bytes!("../runtime/native-scope.js")),
    ("native-catalog.js", include_bytes!("../runtime/native-catalog.js")),
    ("bunfig.toml", include_bytes!("../runtime/bunfig.toml")),
    ("tsconfig.json", include_bytes!("../runtime/tsconfig.json")),
    // Override target for the Claude Agent SDK's bundled `claude`; OpenCode runs `claude` from PATH.
    ("no-claude-binary/package.json", include_bytes!("../runtime/no-claude-binary/package.json")),
];

#[derive(Clone, Copy)]
pub enum Scope {
    Central,
    Repository,
}

/// Explicit Factory-owned configuration, independent of repository discovery.
/// Must match locationConfigFile in runtime/scope.js.
pub fn location_config_file(config_directory: &Path, workspace: &Path) -> Result<PathBuf> {
    let workspace=workspace.canonicalize()?;
    let directory=workspace.to_str().context("OpenCode workspace is not UTF-8")?;
    let directory=if cfg!(windows) {
        let directory=directory.strip_prefix(r"\\?\UNC\").map(|s|format!("//{s}"))
            .unwrap_or_else(||directory.strip_prefix(r"\\?\").unwrap_or(directory).to_owned());
        let mut directory=directory.replace('\\',"/");
        if directory.as_bytes().get(1)==Some(&b':') {directory[..1].make_ascii_lowercase();}
        directory
    } else {directory.to_owned()};
    Ok(config_directory.join("locations").join(format!("{:x}.json",Sha256::digest(directory.as_bytes()))))
}

#[test]
fn factory_location_configuration_is_private_canonical_and_workspace_specific() {
    let temp=tempfile::tempdir().unwrap();
    let config=temp.path().join("private/config");
    let workspace=temp.path().join("factory-engineer/project/repository");
    let other=temp.path().join("factory-engineer/other/repository");
    fs::create_dir_all(&workspace).unwrap();
    fs::create_dir_all(&other).unwrap();
    let file=location_config_file(&config,&workspace).unwrap();
    assert_eq!(file.parent().unwrap(),config.join("locations"));
    assert_eq!(file,location_config_file(&config,&workspace.join(".")).unwrap());
    assert_ne!(file,location_config_file(&config,&other).unwrap());
    assert!(!workspace.join("opencode.json").exists());
    assert!(!workspace.parent().unwrap().join("opencode.json").exists());
}

pub fn server_command(
    mut command: tokio::process::Command, script: &Path, scope: Scope, port: u16,
) -> tokio::process::Command {
    command.env("BUN_BE_BUN", "1")
        .args(server_arguments(script, scope, port));
    command
}

pub fn server_arguments(script: &Path, scope: Scope, port: u16) -> Vec<OsString> {
    let directory = script.parent().expect("isolated server has a runtime directory");
    let mut arguments = runtime_options(directory);
    arguments.extend([
        script.as_os_str().to_owned(),
        match scope { Scope::Central => "central", Scope::Repository => "repo" }.into(),
        port.to_string().into(),
    ]);
    arguments
}

fn runtime_options(directory: &Path) -> Vec<OsString> {
    vec![
        "--no-env-file".into(), "--no-install".into(),
        path_option("--config=", &directory.join("bunfig.toml")),
        path_option("--tsconfig-override=", &directory.join("tsconfig.json")),
    ]
}

fn path_option(option: &str, path: &Path) -> OsString {
    let mut argument = OsString::from(option);
    argument.push(path);
    argument
}

fn runtime_directory(root: &Path) -> PathBuf {
    runtime_directory_for(root, FILES)
}

fn runtime_directory_for(root: &Path, files: &[(&str, &[u8])]) -> PathBuf {
    let mut digest = Sha256::new();
    for (name, bytes) in files {
        digest.update(name.as_bytes());
        digest.update(bytes);
    }
    root.join(format!("isolated-server-{:x}", digest.finalize()))
}

fn preinstalled(directory: &Path) -> Result<PathBuf> {
    ensure!(directory.is_absolute(), "OpenCode runtime directory must be absolute");
    let directory = directory.canonicalize()?;
    for (name, bytes) in FILES {
        let file = directory.join(name);
        ensure!(fs::symlink_metadata(&file)?.file_type().is_file() && fs::read(&file)? == *bytes,
            "Preinstalled OpenCode runtime does not match this Factory build: {name}");
    }
    ensure!(directory.join("node_modules/@opencode/server").is_dir(),
        "Preinstalled OpenCode server modules are missing");
    Ok(directory.join("server.js"))
}

/// Installs integrity-locked native modules once, without lifecycle scripts.
/// A failed or interrupted installation is retried on the next managed start.
pub async fn prepare(root: &Path, binary: &Path) -> Result<PathBuf> {
    if let Some(directory) = std::env::var_os("FACTORY_OPENCODE_RUNTIME_DIR") {
        return preinstalled(Path::new(&directory));
    }
    prepare_private(root, binary).await
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("Missing OpenCode runtime directory")?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    factory_platform::private_file(file.path())?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

async fn prepare_private(root: &Path, binary: &Path) -> Result<PathBuf> {
    let directory = runtime_directory(root);
    factory_platform::private_dir(&directory)?;
    let directory = directory.canonicalize()?;
    for (name, bytes) in FILES {
        let path = directory.join(name);
        if let Some(parent) = path.parent().filter(|parent| *parent != directory) {
            factory_platform::private_dir(parent)?;
        }
        if !fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.file_type().is_file())
            || fs::read(&path).ok().as_deref() != Some(*bytes) {
            write_private(&path, bytes)?;
        }
    }
    let ready = directory.join("ready");
    if !ready.is_file() || factory_platform::ensure_private(&ready).is_err()
        || !directory.join("node_modules/@opencode/server").is_dir() {
        let home = directory.join("home");
        factory_platform::private_dir(&home)?;
        let cache = root.join("module-cache");
        factory_platform::private_dir(&cache)?;
        let command = || {
            let mut command = tokio::process::Command::from(factory_platform::background_command(binary));
            command.env_clear()
            .env("BUN_BE_BUN", "1")
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env("BUN_INSTALL_CACHE_DIR", &cache)
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .envs(["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY",
                "http_proxy", "https_proxy", "all_proxy", "no_proxy",
                "SSL_CERT_FILE", "SSL_CERT_DIR", "NODE_EXTRA_CA_CERTS"].into_iter()
                .filter_map(|key| std::env::var_os(key).map(|value| (key, value))))
            .current_dir(&directory)
            .kill_on_drop(true);
            #[cfg(windows)]
            for key in ["SystemRoot", "WINDIR", "COMSPEC", "PATHEXT", "TEMP", "TMP"] {
                if let Some(value) = std::env::var_os(key) {
                    command.env(key, value);
                }
            }
            command
        };
        eprintln!("Installiere isolierte OpenCode-Servermodule …");
        let output = tokio::time::timeout(Duration::from_secs(180),
            command().arg("--no-env-file")
                .arg(path_option("--config=", &directory.join("bunfig.toml")))
                .args(["install", "--frozen-lockfile", "--ignore-scripts"]).output()).await
            .context("Installation der isolierten OpenCode-Servermodule hat das Zeitlimit überschritten")?
            .context("OpenCode-Bun-Runtime konnte nicht gestartet werden")?;
        ensure!(output.status.success(),
            "Installation der isolierten OpenCode-Servermodule fehlgeschlagen: {}",
            String::from_utf8_lossy(&output.stderr));
        ensure!(directory.join("node_modules/@opencode/server").is_dir(),
            "OpenCode server modules are missing after installation");
        let output = tokio::time::timeout(Duration::from_secs(20),
            command().args(runtime_options(&directory)).args(["server.js", "--check"]).output()).await
            .context("OpenCode server module check timed out")??;
        ensure!(output.status.success()
            && String::from_utf8_lossy(&output.stdout).contains("Native OpenCode modules loaded; no server or database started."),
            "OpenCode server modules could not load: {}",
            String::from_utf8_lossy(&output.stderr));
        write_private(&ready, b"ready")?;
    }
    Ok(directory.join("server.js"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_modules_and_cli_share_the_pin() {
        let manifest: serde_json::Value = serde_json::from_slice(FILES[0].1).unwrap();
        for name in ["@opencode/core", "@opencode/plugin", "@opencode/server", "@opencode/util"] {
            assert_eq!(manifest["dependencies"][name], crate::distribution::VERSION);
        }
        assert!(include_str!("../runtime/scope.js").contains(
            &format!("version: \"{}\"", crate::distribution::VERSION)));
        assert!(include_str!("../runtime/bun.lock").contains(
            &format!("@opencode/core@{}", crate::distribution::VERSION)));
    }

    #[test]
    fn claude_sdk_and_all_platform_stubs_are_embedded_and_locked() {
        let manifest: serde_json::Value = serde_json::from_slice(FILES[0].1).unwrap();
        let lock = include_str!("../runtime/bun.lock");
        assert_eq!(manifest["dependencies"]["@anthropic-ai/claude-agent-sdk"], "0.3.301");
        assert!(lock.contains("@anthropic-ai/claude-agent-sdk@0.3.301"));
        let overrides = manifest["overrides"].as_object().unwrap();
        assert_eq!(overrides.len(), 8);
        for platform in ["darwin-arm64", "darwin-x64", "linux-arm64", "linux-arm64-musl",
            "linux-x64", "linux-x64-musl", "win32-arm64", "win32-x64"] {
            let name = format!("@anthropic-ai/claude-agent-sdk-{platform}");
            assert_eq!(overrides[&name], "file:./no-claude-binary");
            assert!(lock.contains(&format!(
                "\"@anthropic-ai/claude-agent-sdk/{name}\": [\"no-claude-binary@file:no-claude-binary\"")));
        }
        assert!(FILES.iter().any(|(name, _)| *name == "no-claude-binary/package.json"));
        for dockerfile in [include_str!("../../../deploy/Dockerfile"),
            include_str!("../../../deploy/Dockerfile.runner")] {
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
        assert_eq!(directory.file_name().unwrap().to_string_lossy().len(),
            "isolated-server-".len() + 64);
        let mut old = FILES.to_vec();
        let statistics = old.iter_mut().find(|(name, _)| *name == "statistics-runtime.js").unwrap();
        statistics.1 = b"old integration: native.publishAll([ephemeral, statistics])";
        assert_ne!(runtime_directory_for(root, &old), directory,
            "The same pinned OpenCode version must not reuse a broken host integration");
    }

    #[test]
    fn both_container_recipes_package_exactly_the_embedded_runtime() {
        use std::collections::BTreeSet;
        let embedded = FILES.iter().map(|(name, _)| name.to_string()).collect::<BTreeSet<_>>();
        let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("runtime");
        for dockerfile in [include_str!("../../../deploy/Dockerfile"),
            include_str!("../../../deploy/Dockerfile.runner")] {
            let mut packaged = BTreeSet::new();
            for line in dockerfile.lines().filter(|line| line.starts_with("COPY ")) {
                for source in line.split_whitespace().filter_map(|word|
                    word.strip_prefix("crates/factory-opencode/runtime/")) {
                    if source == "*.js" {
                        packaged.extend(fs::read_dir(&runtime).unwrap().map(|entry|
                            entry.unwrap().file_name().to_string_lossy().into_owned())
                            .filter(|name| name.ends_with(".js")));
                    } else {
                        packaged.insert(source.to_owned());
                    }
                }
            }
            assert_eq!(packaged, embedded,
                "Container and native runtime must include the same corrected host modules");
        }
    }

    #[test]
    fn both_scopes_launch_the_isolated_entrypoint_and_keep_the_private_environment() {
        let script = Path::new("private/server.js");
        for (scope, mode) in [(Scope::Central, "central"), (Scope::Repository, "repo")] {
            let mut base = tokio::process::Command::new("unused-binary");
            base.env_clear().env("OPENCODE_CONFIG_DIR", "private/config/opencode")
                .current_dir("private/workspace");
            let command = server_command(base, script, scope, 4098);
            let command = command.as_std();
            let args = command.get_args().map(OsString::from).collect::<Vec<_>>();
            assert_eq!(args, server_arguments(script, scope, 4098));
            assert_eq!(args[0], "--no-env-file");
            assert_eq!(args[1], "--no-install");
            assert_eq!(args[2], path_option("--config=", &Path::new("private").join("bunfig.toml")));
            assert_eq!(args[3], path_option("--tsconfig-override=", &Path::new("private").join("tsconfig.json")));
            assert_eq!(args[4].as_os_str(), script.as_os_str());
            assert_eq!(args[5], mode);
            assert_eq!(args[6], "4098");
            assert!(command.get_envs().any(|(key, value)|
                key == "BUN_BE_BUN" && value == Some(std::ffi::OsStr::new("1"))));
            assert!(command.get_envs().any(|(key, value)|
                key == "OPENCODE_CONFIG_DIR" && value == Some(std::ffi::OsStr::new("private/config/opencode"))));
            assert_eq!(command.get_current_dir(), Some(Path::new("private/workspace")));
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
        fs::write(directory.path().join("scope.js"), include_bytes!("../runtime/scope.js")).unwrap();
        fs::write(directory.path().join("statistics-runtime.js"), b"old faulty integration").unwrap();
        assert!(preinstalled(directory.path()).is_err(),
            "A matching package pin alone cannot admit old statistics code");
        assert!(preinstalled(Path::new("relative")).is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn private_install_uses_frozen_dependencies_and_reuses_the_ready_cache() {
        let directory = tempfile::tempdir().unwrap();
        let binary = directory.path().join("bun-fixture");
        fs::write(&binary, r#"#!/bin/sh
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
"#).unwrap();
        factory_platform::set_private_executable(&binary).unwrap();
        let script = prepare_private(directory.path(), &binary).await.unwrap();
        let root = script.parent().unwrap();
        for (name, bytes) in FILES {
            assert_eq!(fs::read(root.join(name)).unwrap(), *bytes,
                "Managed preparation must install the exact corrected module: {name}");
        }
        assert_eq!(fs::read(root.join("no-claude-binary/package.json")).unwrap(),
            include_bytes!("../runtime/no-claude-binary/package.json"));
        factory_platform::ensure_private(&root.join("no-claude-binary")).unwrap();
        assert_eq!(fs::read_to_string(root.join("steps")).unwrap(), "install\ncheck\n");
        assert_eq!(prepare_private(directory.path(), &binary).await.unwrap(), script);
        assert_eq!(fs::read_to_string(root.join("steps")).unwrap(), "install\ncheck\n");
        factory_platform::ensure_private(&root.join("ready")).unwrap();
    }
}
